//! Persistence façade for the install domain: every db interaction the
//! extraction lifecycle makes goes through here (mirrors
//! `versions::state`), plus the housekeeping cascades `versions` drives.
//! The orchestration in `super` and the routes never touch the `db`
//! crate. No SQL in this crate — the repositories in the db crate own it.

use db::DbError;

use crate::state::GameServer;

use db::installations::{self, InstallationRow};

/// Atomically claim the installation slot for `version`. Returns `true`
/// when the caller owns it; `false` when an install is already
/// queued/running (see `db::installations::acquire_install`).
pub async fn acquire_install(
    state: &GameServer,
    version_name: &str,
    reacquire: bool,
) -> Result<bool, DbError> {
    installations::acquire_install(&state.db, version_name.to_owned(), reacquire).await
}

/// Record that a claimed installation now has its runner folder on disk
/// (`done`, idempotent re-assignment path) without running again.
pub async fn mark_done_without_run(state: &GameServer, version_name: &str) -> Result<(), DbError> {
    installations::mark_done_without_run(&state.db, version_name.to_owned()).await
}

pub async fn mark_running(state: &GameServer, version_name: &str) -> Result<(), DbError> {
    installations::mark_running(&state.db, version_name.to_owned()).await
}

pub async fn mark_done(state: &GameServer, version_name: &str, bytes: i64) -> Result<(), DbError> {
    installations::mark_done(&state.db, version_name.to_owned(), bytes).await
}

pub async fn mark_failed(
    state: &GameServer,
    version_name: &str,
    error: String,
) -> Result<(), DbError> {
    installations::mark_failed(&state.db, version_name.to_owned(), error).await
}

/// One installation lifecycle row, `None` when the version was never
/// extracted.
pub async fn find_installation(
    state: &GameServer,
    version_name: &str,
) -> Result<Option<InstallationRow>, DbError> {
    installations::find_installation(&state.db, version_name.to_owned()).await
}

/// Remove an installation's lifecycle row entirely. Used by tarball
/// housekeeping, which cascades to the runner folder.
pub async fn delete_installation(state: &GameServer, version_name: &str) -> Result<(), DbError> {
    installations::delete_installation(&state.db, version_name.to_owned()).await
}

/// Startup recovery: queued/running rows can only be leftovers from a
/// previous process (extractions live in background tasks) — mark them
/// failed so the slot becomes claimable again.
pub async fn reset_stale(state: &GameServer) -> Result<u64, DbError> {
    installations::reset_stale(&state.db).await
}
