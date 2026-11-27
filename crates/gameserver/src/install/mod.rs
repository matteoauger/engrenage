//! Runner-folder extraction orchestration: turns a downloaded server
//! tarball into `runners/<version>/` for the server lifecycle.
//!
//! Mirrors `versions` (claim a lifecycle slot in the DB, run the work as
//! a background task, record the outcome) but depends only on `config`
//! and its own `state` façade — the download flow triggers
//! [`start_install`] after a tarball lands; assigning a version never
//! extracts anything, it only switches (the assign gate is the runner
//! folder itself).

pub mod error;
pub mod state;

use downloader::GameVersion;

use config::Config;

use crate::state::GameServer;

use crate::jobs::{JobKind, StartJobError};

use self::error::RecoveryError;

/// Whether `version` is extracted into its runner folder right now.
pub fn installed_present(config: &Config, version: &GameVersion) -> bool {
    config.runner_folder(&version.name()).is_dir()
}

/// Claim the installation slot for a version and start the background
/// extraction. Idempotent: a version whose runner folder is on disk
/// reads as installed without running again (the row is reconciled to
/// `done`), and the freshly downloaded tarball is consumed right away —
/// the folder is the product, the archive is never double-stored.
pub async fn start_install(state: &GameServer, version_name: &str) -> Result<(), StartJobError> {
    let _coordination = state.lock_version_state().await;
    start_install_under_gate(state, version_name).await
}

/// Start extraction while the caller holds the shared version-state gate.
/// The download worker uses this to make the download-done → install-claim
/// handoff indivisible with respect to deletion.
pub(crate) async fn start_install_under_gate(
    state: &GameServer,
    version_name: &str,
) -> Result<(), StartJobError> {
    let version = GameVersion::parse(version_name)
        .ok_or_else(|| StartJobError::InvalidVersion(version_name.to_owned()))?;
    let config = state.config.get();

    if installed_present(&config, &version) {
        state::mark_done_without_run(state, &version.name()).await?;
        consume_tarball(&config, &version).await;
        return Ok(());
    }

    // A `done` row whose folder vanished from disk is re-extractable.
    let reacquire = match state::find_installation(state, &version.name()).await? {
        Some(row) => row.state == db::installations::InstallState::Done,
        None => false,
    };
    if !state::acquire_install(state, &version.name(), reacquire).await? {
        return Err(StartJobError::AlreadyRunning(JobKind::Install));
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
async fn run_install(state: GameServer, version: GameVersion, name: String) {
    if let Err(err) = state::mark_running(&state, &name).await {
        tracing::warn!(error = ?err, version = %name, "could not mark installation running");
    }

    let config = state.config.get();
    let tarball = config.downloads_dir().join(version.server_filename());
    let dest = config.runner_folder(&version.name());
    let extraction = downloader::extract_tar_gz(&tarball, &dest).await;
    let _coordination = state.lock_version_state().await;
    match extraction {
        Ok(extracted) => {
            if let Err(err) = state::mark_done(&state, &name, extracted.bytes as i64).await {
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
            if let Err(mark_err) = state::mark_failed(&state, &name, message.clone()).await {
                tracing::warn!(error = ?mark_err, version = %name, "could not mark installation failed");
            }
            tracing::warn!(version = %name, error = %message, "extraction failed");
        }
    }

    consume_tarball(&state.config.get(), &version).await;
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
pub async fn recover_interrupted(state: &GameServer) -> Result<u64, RecoveryError> {
    let reset = state::reset_stale(state).await?;
    if reset > 0 {
        tracing::warn!(count = reset, "marked interrupted installations as failed");
    }
    sweep_temp_dirs(&state.config.get()).await?;
    Ok(reset)
}

/// Remove leftover extraction temp dirs (`runners/.tmp-…`) from a
/// previous process. They hold partial extractions whose rename never
/// happened; re-downloading the version is the way to re-create them.
async fn sweep_temp_dirs(config: &Config) -> Result<(), RecoveryError> {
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
