//! Runner-folder extraction orchestration: turns a downloaded server
//! tarball into `runners/<version>/` for the (future) server lifecycle.
//!
//! Mirrors `versions` (claim a lifecycle slot in the DB, run the work as
//! a background task, record the outcome) but depends only on `config`
//! and `db` — the download flow triggers [`start_install`] after a
//! tarball lands; assigning a version never extracts anything, it only
//! switches (the assign gate is the runner folder itself).

use anyhow::Result;
use downloader::GameVersion;

use crate::config::Config;
use crate::db::installations;
use crate::state::AppState;

/// Whether `version` is extracted into its runner folder right now.
pub fn installed_present(config: &Config, version: &GameVersion) -> bool {
    config.runner_folder(version).is_dir()
}

/// Why an installation could not be started; mapped to HTTP status by
/// the routes.
#[derive(Debug, thiserror::Error)]
pub enum StartInstallError {
    #[error("invalid version '{0}'")]
    InvalidVersion(String),
    #[error("installation already queued or running")]
    AlreadyRunning,
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
}

/// Claim the installation slot for a version and start the background
/// extraction. Idempotent: a version whose runner folder is on disk
/// reads as installed without running again (the row is reconciled to
/// `done`), and the freshly downloaded tarball is consumed right away —
/// the folder is the product, the archive is never double-stored.
pub async fn start_install(state: &AppState, version_name: &str) -> Result<(), StartInstallError> {
    let version = GameVersion::parse(version_name)
        .ok_or_else(|| StartInstallError::InvalidVersion(version_name.to_owned()))?;

    if installed_present(&state.config, &version) {
        installations::mark_done_without_run(&state.db, version.name()).await?;
        consume_tarball(&state.config, &version).await;
        return Ok(());
    }

    // A `done` row whose folder vanished from disk is re-extractable.
    let reacquire = match installations::find_installation(&state.db, version.name()).await? {
        Some(row) => row.state == "done",
        None => false,
    };
    if !installations::acquire_install(&state.db, version.name(), reacquire).await? {
        return Err(StartInstallError::AlreadyRunning);
    }

    let task_state = state.clone();
    let task_version = version.clone();
    let task_name = version.name();
    tokio::spawn(async move {
        run_install(task_state, task_version, task_name).await;
    });

    Ok(())
}

/// The background half of an installation: mark running, extract
/// atomically into the runner folder, record the outcome, then consume
/// the tarball either way — the folder is the product; a failed
/// extraction leaves only the failed row (repair = re-download).
async fn run_install(state: AppState, version: GameVersion, name: String) {
    if let Err(err) = installations::mark_running(&state.db, name.clone()).await {
        tracing::warn!(error = ?err, version = %name, "could not mark installation running");
    }

    let tarball = state.config.downloads_dir().join(version.server_filename());
    let dest = state.config.runner_folder(&version);

    match downloader::extract_tar_gz(&tarball, &dest).await {
        Ok(extracted) => {
            if let Err(err) =
                installations::mark_done(&state.db, name.clone(), extracted.bytes as i64).await
            {
                tracing::warn!(error = ?err, version = %name, "could not mark installation done");
            }
            tracing::info!(
                version = %name,
                entries = extracted.entries,
                bytes = extracted.bytes,
                "tarball extracted"
            );
        }
        Err(err) => {
            let message = format!("{err:#}");
            if let Err(mark_err) =
                installations::mark_failed(&state.db, name.clone(), message.clone()).await
            {
                tracing::warn!(error = ?mark_err, version = %name, "could not mark installation failed");
            }
            tracing::warn!(version = %name, error = %message, "extraction failed");
        }
    }

    consume_tarball(&state.config, &version).await;
}

/// Remove a version's downloaded tarball after its extraction reached a
/// terminal state (success, failure, or the already-installed
/// short-circuit). A vanished file is not an error.
async fn consume_tarball(config: &Config, version: &GameVersion) {
    let tarball = config.downloads_dir().join(version.server_filename());
    if let Err(err) = tokio::fs::remove_file(&tarball).await
        && err.kind() != std::io::ErrorKind::NotFound
    {
        tracing::warn!(
            version = %version.name(),
            error = %err,
            "could not consume downloaded tarball"
        );
        return;
    }
    tracing::info!(version = %version.name(), "downloaded tarball consumed");
}

/// Startup recovery: installations can only be leftovers from a previous
/// process, so mark their rows failed (re-claimable) and sweep the temp
/// directories of interrupted extractions.
pub async fn recover_interrupted(state: &AppState) -> Result<u64> {
    let reset = installations::reset_stale(&state.db).await?;
    if reset > 0 {
        tracing::warn!(count = reset, "marked interrupted installations as failed");
    }
    sweep_temp_dirs(&state.config).await?;
    Ok(reset)
}

/// Remove leftover extraction temp dirs (`runners/.tmp-…`) from a
/// previous process. They hold partial extractions whose rename never
/// happened; re-downloading the version is the way to re-create them.
async fn sweep_temp_dirs(config: &Config) -> Result<()> {
    let dir = config.runners_dir();
    if !dir.is_dir() {
        return Ok(());
    }

    let mut entries = tokio::fs::read_dir(&dir).await?;
    while let Some(entry) = entries.next_entry().await? {
        if entry.file_type().await?.is_dir()
            && entry.file_name().to_string_lossy().starts_with(".tmp-")
        {
            if let Err(err) = tokio::fs::remove_dir_all(entry.path()).await {
                tracing::warn!(
                    path = %entry.path().display(),
                    error = %err,
                    "could not remove leftover extraction temp dir"
                );
            } else {
                tracing::info!(
                    path = %entry.path().display(),
                    "removed leftover extraction temp dir"
                );
            }
        }
    }
    Ok(())
}
