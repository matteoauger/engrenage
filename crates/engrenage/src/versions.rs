//! Version discovery + server-tarball download orchestration.
//!
//! Sits between the routes and the stores: the `downloader` crate does
//! the HTTP work, `db::game_versions` persists the download lifecycle.
//! A finished download hands the tarball to `install` for extraction
//! into the runner folder; housekeeping deletes both sides together.
//! No SQL here.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use anyhow::Result;
use downloader::{Downloader, GameVersion};

use crate::config::Config;
use crate::db::{game_versions, installations};
use crate::install;
use crate::state::AppState;

/// Progress rows are persisted at most once per this many bytes.
const PROGRESS_CHUNK: u64 = 1_000_000;

/// Whether a download-progress update should be persisted: the first
/// byte, or a whole chunk since the last persisted watermark. The
/// watermark must not advance on skipped chunks, or `bytes - previous`
/// would only ever see the current chunk's size.
fn should_report_progress(previous: u64, bytes: u64) -> bool {
    let is_first = previous == 0 && bytes > 0;
    is_first || bytes - previous >= PROGRESS_CHUNK
}

/// Build the downloader from config. One instance is shared via `AppState`;
/// an invalid `cdn_base_url` fails fast here so bad configuration can never
/// boot.
pub fn build_downloader(config: &Config) -> anyhow::Result<Downloader> {
    Downloader::new(
        config.downloader.feed_url.clone(),
        config.downloader.cdn_base_url.clone(),
        config.downloads_dir(),
    )
}

/// Whether the tarball for `version` is already on disk.
pub fn tarball_present(config: &Config, version: &GameVersion) -> bool {
    config
        .downloads_dir()
        .join(version.server_filename())
        .exists()
}

/// Fetch the version feed and upsert every known version into SQLite.
/// Returns the number of versions known afterwards.
///
/// Feed failures are fatal for the refresh; the loop logs them and retries
/// on the next tick.
pub async fn refresh(state: &AppState) -> Result<usize> {
    let versions = state.downloader.refresh_versions().await?;

    for version in &versions {
        game_versions::upsert_version(
            &state.db,
            version.name(),
            version.channel().as_str().to_owned(),
            "feed".to_owned(),
        )
        .await?;
    }

    tracing::info!(count = versions.len(), "version feed refreshed");
    Ok(versions.len())
}

/// Why a download could not be started; mapped to HTTP status by the
/// routes.
#[derive(Debug, thiserror::Error)]
pub enum StartDownloadError {
    #[error("invalid version '{0}'")]
    InvalidVersion(String),
    #[error("download already queued or running")]
    AlreadyRunning,
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
}

/// Why a downloaded tarball could not be deleted; mapped to HTTP by the
/// routes.
#[derive(Debug, thiserror::Error)]
pub enum DeleteTarballError {
    #[error("invalid version '{0}'")]
    InvalidVersion(String),
    #[error("no download for this version")]
    NotFound,
    #[error("download already queued or running")]
    InFlight,
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
}

/// Remove a downloaded tarball *together with* its runner folder and
/// both lifecycle rows, so the version reads as neither downloaded nor
/// installed. The caller (route) is responsible for refusing the
/// assigned version.
pub async fn delete_tarball(
    state: &AppState,
    version_name: &str,
) -> Result<(), DeleteTarballError> {
    let version = GameVersion::parse(version_name)
        .ok_or_else(|| DeleteTarballError::InvalidVersion(version_name.to_owned()))?;

    let row = game_versions::find_download(&state.db, version.name())
        .await?
        .ok_or(DeleteTarballError::NotFound)?;

    if row.state == "queued" || row.state == "running" {
        return Err(DeleteTarballError::InFlight);
    }

    // Refuse while an extraction of this version is in flight too: it
    // would recreate the runner folder after the cascade removed it.
    if let Some(install_row) = installations::find_installation(&state.db, version.name()).await?
        && (install_row.state == "queued" || install_row.state == "running")
    {
        return Err(DeleteTarballError::InFlight);
    }

    let tarball = state.config.downloads_dir().join(version.server_filename());
    // A vanished file is not an error: the row is what needs cleaning up.
    if let Err(err) = tokio::fs::remove_file(&tarball).await
        && err.kind() != std::io::ErrorKind::NotFound
    {
        return Err(anyhow::Error::from(err).into());
    }
    game_versions::delete_download(&state.db, version.name()).await?;

    // Cascade to the runner side. Both halves tolerate absence: the row
    // and the folder are deleted state, not sources of truth.
    installations::delete_installation(&state.db, version.name()).await?;
    let folder = state.config.runner_folder(&version);
    if let Err(err) = tokio::fs::remove_dir_all(&folder).await
        && err.kind() != std::io::ErrorKind::NotFound
    {
        return Err(anyhow::Error::from(err).into());
    }

    tracing::info!(version = %version.name(), "downloaded tarball and runner folder deleted");
    Ok(())
}

/// Claim the download slot for a version and start the background task.
pub async fn start_download(
    state: &AppState,
    version_name: &str,
) -> Result<(), StartDownloadError> {
    let version = GameVersion::parse(version_name)
        .ok_or_else(|| StartDownloadError::InvalidVersion(version_name.to_owned()))?;

    // The FK on `downloads` needs the version row; manual requests keep
    // their own source and never overwrite a known version's source.
    game_versions::insert_version_if_absent(
        &state.db,
        version.name(),
        version.channel().as_str().to_owned(),
        "manual".to_owned(),
    )
    .await?;

    // Re-download is always allowed (the Download button doubles as the
    // retry path for failed downloads/extractions): a `done` row is
    // re-claimable whether its tarball is on disk or not. Only a download
    // already queued/running for this version conflicts.
    if !game_versions::acquire_download(&state.db, version.name(), true).await? {
        return Err(StartDownloadError::AlreadyRunning);
    }

    let task_state = state.clone();
    let task_version = version.clone();
    let task_name = version.name();
    tokio::spawn(async move {
        run_download(task_state, task_version, task_name).await;
    });

    Ok(())
}

/// The background half of a download: mark running, stream with throttled
/// progress updates, record the outcome. Runs as its own task.
async fn run_download(state: AppState, version: GameVersion, name: String) {
    if let Err(err) = game_versions::mark_running(&state.db, name.clone()).await {
        tracing::warn!(error = ?err, version = %name, "could not mark download running");
    }

    let db = state.db.clone();
    let last_reported = Arc::new(AtomicU64::new(0));
    let progress = {
        let db = db.clone();
        let name = name.clone();
        let last_reported = Arc::clone(&last_reported);
        move |bytes: u64, _total: Option<u64>| {
            // Throttled through `should_report_progress` to keep the
            // SQLite write volume reasonable for a ~50MB tarball.
            let previous = last_reported.load(Ordering::Relaxed);
            if !should_report_progress(previous, bytes) {
                return;
            }
            last_reported.store(bytes, Ordering::Relaxed);
            let db = db.clone();
            let name = name.clone();
            tokio::spawn(async move {
                game_versions::set_progress(&db, name, bytes as i64).await;
            });
        }
    };

    match state.downloader.download(&version, progress).await {
        Ok(record) => {
            if let Err(err) = game_versions::mark_done(
                &state.db,
                name.clone(),
                record.bytes as i64,
                record.sha256,
            )
            .await
            {
                tracing::warn!(error = ?err, version = %name, "could not mark download done");
            }
            tracing::info!(version = %name, bytes = record.bytes, "download finished");

            // Extraction is part of acquisition: the freshly landed
            // tarball goes straight into its runner folder. A failure to
            // *start* the job is logged but does not fail the download —
            // the install lifecycle reports progress independently.
            if let Err(err) = install::start_install(&state, &name).await {
                match err {
                    install::StartInstallError::AlreadyRunning => {
                        tracing::debug!(version = %name, "installation already in flight");
                    }
                    err => {
                        tracing::error!(version = %name, error = ?err, "could not start extraction after download");
                    }
                }
            }
        }
        Err(err) => {
            let message = format!("{err:#}");
            if let Err(mark_err) =
                game_versions::mark_failed(&state.db, name.clone(), message.clone()).await
            {
                tracing::warn!(error = ?mark_err, version = %name, "could not mark download failed");
            }
            tracing::warn!(version = %name, error = %message, "download failed");
        }
    }
}

/// Startup recovery: downloads can only be leftovers from a previous
/// process, so mark them failed (and therefore re-claimable).
pub async fn recover_interrupted(state: &AppState) -> Result<u64> {
    let reset = game_versions::reset_stale(&state.db).await?;
    if reset > 0 {
        tracing::warn!(count = reset, "marked interrupted downloads as failed");
    }
    Ok(reset)
}

/// Periodic feed refresh loop; `refresh_interval_secs == 0` disables the
/// ticker (the startup refresh still runs).
pub fn spawn_refresh_loop(state: AppState) {
    let interval = state.config.downloader.refresh_interval_secs;
    tokio::spawn(async move {
        let _ = refresh(&state).await.inspect_err(|err| {
            tracing::warn!(error = ?err, "initial version feed refresh failed");
        });

        if interval == 0 {
            return;
        }
        let mut ticker = tokio::time::interval(std::time::Duration::from_secs(interval));
        // The first tick fires immediately; the startup refresh above
        // already covered it.
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        ticker.tick().await;
        loop {
            ticker.tick().await;
            let _ = refresh(&state).await.inspect_err(|err| {
                tracing::warn!(error = ?err, "version feed refresh failed");
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_first_byte_reports() {
        assert!(should_report_progress(0, 1));
        // Zero bytes is not progress.
        assert!(!should_report_progress(0, 0));
    }

    #[test]
    fn progress_sub_chunk_updates_are_skipped() {
        // A watermark at a reported boundary: a delta below the chunk
        // size stays skipped.
        assert!(!should_report_progress(
            PROGRESS_CHUNK,
            PROGRESS_CHUNK + 400_000
        ));
    }

    #[test]
    fn progress_chunk_boundary_reports() {
        assert!(should_report_progress(1_000, 1_000 + PROGRESS_CHUNK));
    }

    #[test]
    fn progress_watermark_does_not_advance_on_skips() {
        // Watermark at a previously reported boundary: anything below a
        // full chunk later stays skipped, no matter how many skipped
        // chunks came before.
        let watermark = PROGRESS_CHUNK;
        assert!(!should_report_progress(
            watermark,
            watermark + PROGRESS_CHUNK - 1
        ));
        assert!(should_report_progress(
            watermark,
            watermark + PROGRESS_CHUNK
        ));
    }
}
