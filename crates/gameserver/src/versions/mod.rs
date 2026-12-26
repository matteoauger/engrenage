//! Version discovery + server-tarball download orchestration.
//!
//! Sits between the routes and the stores: the `downloader` crate does
//! the HTTP work, `state` owns every db interaction (the `db` crate
//! persists the download lifecycle) and `install` extracts the tarball
//! into the runner folder. A finished download hands the tarball to
//! `install` for extraction; housekeeping deletes both sides together.
//! No SQL here.

pub mod error;
pub mod state;

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use downloader::GameVersion;

use crate::install;
use crate::jobs::{JobKind, StartJobError};
use crate::state::GameServer;

use self::error::{DeleteTarballError, RefreshError};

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

/// Whether the tarball for `version` is already on disk.
pub fn tarball_present(config: &config::Config, version: &GameVersion) -> bool {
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
pub async fn refresh(state: &GameServer) -> Result<usize, RefreshError> {
    let versions = state
        .services
        .downloader
        .refresh_versions()
        .await
        .map_err(RefreshError::Downloader)?;

    state::record_feed_versions(state, &versions).await?;

    tracing::info!(count = versions.len(), "version feed refreshed");
    Ok(versions.len())
}

/// Remove a downloaded tarball *together with* its runner folder and
/// both lifecycle rows, so the version reads as neither downloaded nor
/// installed. Assignment and active-server guards are part of this service's
/// deletion policy.
pub async fn delete_tarball(
    state: &GameServer,
    mods: &crate::mods::ModManager,
    version_name: &str,
) -> Result<(), DeleteTarballError> {
    let version = GameVersion::parse(version_name)
        .ok_or_else(|| DeleteTarballError::InvalidVersion(version_name.to_owned()))?;
    let name = version.name();

    let _coordination = state.lock_version_state().await;

    let assigned = crate::lifecycle::server_state::assigned_version(state).await?;
    if assigned.as_deref() == Some(name.as_str()) {
        if state.services.server.is_busy() {
            return Err(DeleteTarballError::ServerRunning(name));
        }
        return Err(DeleteTarballError::VersionInUse(name));
    }

    let download = state::find_download(state, &name).await?;
    if download
        .as_ref()
        .is_some_and(|row| row.state.is_in_flight())
    {
        return Err(DeleteTarballError::InFlight);
    }

    // Refuse while an extraction of this version is in flight too: it
    // would recreate the runner folder after the cascade removed it.
    let installation = install::state::find_installation(state, &name).await?;
    if let Some(install_row) = installation.as_ref()
        && install_row.state.is_in_flight()
    {
        return Err(DeleteTarballError::InFlight);
    }

    let config = state.config.get();
    let tarball = config.downloads_dir().join(version.server_filename());
    let folder = config.runner_folder(&name);
    let staging = config.staged_mods_dir(&name);
    let tarball_exists = tokio::fs::try_exists(&tarball).await?;
    let folder_exists = tokio::fs::try_exists(&folder).await?;
    let staging_exists = [
        staging,
        config.staging_dir().join(format!(".{name}.candidate")),
        config.staging_dir().join(format!(".{name}.backup")),
        config.staging_dir().join(format!(".{name}.journal")),
    ]
    .into_iter()
    .try_fold(false, |found, path| match std::fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(found),
        Err(error) => Err(error),
    })?;
    if download.is_none()
        && installation.is_none()
        && !tarball_exists
        && !folder_exists
        && !staging_exists
    {
        return Err(DeleteTarballError::NotFound);
    }

    // Remove filesystem artifacts before lifecycle rows. If an I/O failure
    // occurs, the rows remain as evidence that a later delete can retry.
    if let Err(err) = tokio::fs::remove_file(&tarball).await
        && err.kind() != std::io::ErrorKind::NotFound
    {
        return Err(err.into());
    }
    if let Err(err) = tokio::fs::remove_dir_all(&folder).await
        && err.kind() != std::io::ErrorKind::NotFound
    {
        return Err(err.into());
    }
    mods.remove_version_storage(&name).await?;

    // Rows are removed only after both filesystem operations succeed.
    // Repository deletes tolerate a row already removed by an earlier
    // partial attempt.
    state::delete_download_row(state, &name).await?;
    install::state::delete_installation(state, &name).await?;

    tracing::info!(version = %name, "downloaded tarball and runner folder deleted");
    Ok(())
}

/// Claim the download slot for a version and start the background task.
pub async fn start_download(state: &GameServer, version_name: &str) -> Result<(), StartJobError> {
    let version = GameVersion::parse(version_name)
        .ok_or_else(|| StartJobError::InvalidVersion(version_name.to_owned()))?;

    let _coordination = state.lock_version_state().await;

    // The FK on `downloads` needs the version row; manual requests keep
    // their own source and never overwrite a known version's source.
    state::record_manual_version(state, &version).await?;

    // Re-download is always allowed (the Download button doubles as the
    // retry path for failed downloads/extractions): a `done` row is
    // re-claimable whether its tarball is on disk or not. Only a download
    // already queued/running for this version conflicts.
    if !state::acquire_download(state, &version.name(), true).await? {
        return Err(StartJobError::AlreadyRunning(JobKind::Download));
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
async fn run_download(state: GameServer, version: GameVersion, name: String) {
    if let Err(err) = state::mark_download_running(&state, &name).await {
        tracing::warn!(error = ?err, version = %name, "could not mark download running");
    }

    // Progress persistence is serialized through one writer task: the
    // engine's callback is synchronous, so each throttled update is sent
    // to the channel and the single consumer records updates in send
    // order — stored progress can never regress, and no write can land
    // after the terminal `done` marking (the writer is joined first).
    let (progress_tx, mut progress_rx) = tokio::sync::mpsc::unbounded_channel::<i64>();
    let writer = {
        let task_state = state.clone();
        let task_name = name.clone();
        tokio::spawn(async move {
            while let Some(bytes) = progress_rx.recv().await {
                state::record_download_progress(&task_state, task_name.clone(), bytes).await;
            }
        })
    };

    let last_reported = Arc::new(AtomicU64::new(0));
    let progress = {
        let task_tx = progress_tx.clone();
        let last_reported = Arc::clone(&last_reported);
        move |bytes: u64, _total: Option<u64>| {
            // Throttled through `should_report_progress` to keep the
            // SQLite write volume reasonable for a ~50MB tarball.
            let previous = last_reported.load(Ordering::Relaxed);
            if !should_report_progress(previous, bytes) {
                return;
            }
            last_reported.store(bytes, Ordering::Relaxed);
            // The writer lives as long as this task; a send only fails
            // after it was closed below.
            let _ = task_tx.send(bytes as i64);
        }
    };

    match state.services.downloader.download(&version, progress).await {
        Ok(record) => {
            // Drain outstanding progress writes (in order) before the
            // terminal row update.
            drop(progress_tx);
            if let Err(join_err) = writer.await {
                tracing::warn!(version = %name, "progress writer task failed: {join_err}");
            }

            // Keep deletion out of the short terminal transition and the
            // automatic extraction claim: it otherwise could remove the
            // completed archive between these two lifecycle rows.
            let _coordination = state.lock_version_state().await;
            if let Err(err) =
                state::mark_download_done(&state, &name, record.bytes as i64, record.sha256).await
            {
                tracing::warn!(error = ?err, version = %name, "could not mark download done");
            }
            tracing::info!(version = %name, bytes = record.bytes, "download finished");

            // Extraction is part of acquisition: the freshly landed
            // tarball goes straight into its runner folder. A failure to
            // *start* the job is logged but does not fail the download —
            // the install lifecycle reports progress independently.
            if let Err(err) = install::start_install_under_gate(&state, &name).await {
                match err {
                    StartJobError::AlreadyRunning(JobKind::Install) => {
                        tracing::debug!(version = %name, "installation already in flight");
                    }
                    err => {
                        tracing::error!(version = %name, error = ?err, "could not start extraction after download");
                    }
                }
            }
        }
        Err(err) => {
            // Also drain before recording the failure, so a late write
            // cannot resurrect a stale progress value.
            drop(progress_tx);
            if let Err(join_err) = writer.await {
                tracing::warn!(version = %name, "progress writer task failed: {join_err}");
            }

            let _coordination = state.lock_version_state().await;
            let message = format!("{err:#}");
            if let Err(mark_err) = state::mark_download_failed(&state, &name, message.clone()).await
            {
                tracing::warn!(error = ?mark_err, version = %name, "could not mark download failed");
            }
            tracing::warn!(version = %name, error = %message, "download failed");
        }
    }
}

/// Startup recovery: downloads can only be leftovers from a previous
/// process, so mark them failed (and therefore re-claimable).
pub async fn recover_interrupted(state: &GameServer) -> Result<u64, db::DbError> {
    let reset = state::reset_stale_downloads(state).await?;
    if reset > 0 {
        tracing::warn!(count = reset, "marked interrupted downloads as failed");
    }
    Ok(reset)
}

/// Periodic feed refresh loop; `refresh_interval_secs == 0` disables the
/// ticker (the startup refresh still runs).
pub fn spawn_refresh_loop(state: GameServer) {
    let interval = state.downloader_settings.refresh_interval_secs;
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
