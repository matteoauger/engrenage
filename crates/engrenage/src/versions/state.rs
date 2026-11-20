//! Persistence façade for the versions domain: every db interaction the
//! version listing, the download lifecycle and the assignment checks make
//! goes through here (mirrors `install::state` and `auth::state`). The
//! orchestration in `super` and the routes never touch the `db` crate.
//! No SQL in this crate — the repositories in the db crate own it.

use std::collections::HashMap;

use downloader::GameVersion;

use crate::db::game_versions::{self, DownloadRow, GameVersionRow};
use crate::db::installations::{self, InstallationRow};
use crate::install;
use crate::state::AppState;

/// One entry of the version listing: the version row, its download and
/// installation lifecycle rows, and the on-disk presence of both
/// artifacts (tarball + runner folder), resolved from the config.
pub struct VersionEntry {
    pub version: GameVersionRow,
    /// Present once a download was ever requested for this version.
    pub download: Option<DownloadRow>,
    /// Present once an installation (extraction) was ever requested.
    pub install: Option<InstallationRow>,
    /// Whether the tarball file is on disk right now.
    pub tarball_present: bool,
    /// Whether the runner folder is on disk right now.
    pub folder_present: bool,
}

/// The full version listing, one entry per known version, newest first
/// (semver order; unparseable names — impossible via the upsert paths —
/// sink to the end rather than breaking the listing).
pub async fn list(state: &AppState) -> Result<Vec<VersionEntry>, db::DbError> {
    let rows = game_versions::list_versions(&state.db).await?;
    let downloads = game_versions::list_downloads(&state.db).await?;
    let installation_rows = installations::list_installations(&state.db).await?;

    // Join by version name in linear time instead of scanning per row.
    let downloads_by_version: HashMap<String, DownloadRow> = downloads
        .into_iter()
        .map(|row| (row.version.clone(), row))
        .collect();
    let installs_by_version: HashMap<String, InstallationRow> = installation_rows
        .into_iter()
        .map(|row| (row.version.clone(), row))
        .collect();

    let mut rows: Vec<(Option<GameVersion>, GameVersionRow)> = rows
        .into_iter()
        .map(|row| (GameVersion::parse(&row.name), row))
        .collect();
    rows.sort_by(|(a, _), (b, _)| b.cmp(a));

    let config = state.config.get();
    Ok(rows
        .into_iter()
        .map(|(parsed, row)| {
            let download = downloads_by_version.get(&row.name);
            let install_row = installs_by_version.get(&row.name);
            let (tarball_present, folder_present) = match &parsed {
                Some(version) => (
                    super::tarball_present(&config, version),
                    install::installed_present(&config, version),
                ),
                None => (false, false),
            };
            VersionEntry {
                version: row,
                download: download.cloned(),
                install: install_row.cloned(),
                tarball_present,
                folder_present,
            }
        })
        .collect())
}

/// Upsert every feed version (`source = "feed"`); `discovered_at` is kept
/// from the first discovery. One transaction for the whole batch.
pub async fn record_feed_versions(
    state: &AppState,
    versions: &[GameVersion],
) -> Result<(), db::DbError> {
    let rows = versions
        .iter()
        .map(|version| {
            (
                version.name(),
                version.channel().as_str().to_owned(),
                "feed".to_owned(),
            )
        })
        .collect();
    game_versions::upsert_versions(&state.db, rows).await
}

/// Insert a manually requested version if absent (`source = "manual"`):
/// manual requests never overwrite the source of a known version.
pub async fn record_manual_version(
    state: &AppState,
    version: &GameVersion,
) -> Result<(), db::DbError> {
    game_versions::insert_version_if_absent(
        &state.db,
        version.name(),
        version.channel().as_str().to_owned(),
        "manual".to_owned(),
    )
    .await
}

/// One known version row, `None` when the name is unknown.
pub async fn find_version(
    state: &AppState,
    name: &str,
) -> Result<Option<GameVersionRow>, db::DbError> {
    game_versions::find_version(&state.db, name.to_owned()).await
}

/// Atomically claim the download slot for `version`. Returns `true` when
/// the caller owns it; `false` when a download is already queued/running
/// (see `db::game_versions::acquire_download`).
pub async fn acquire_download(
    state: &AppState,
    version_name: &str,
    reacquire: bool,
) -> Result<bool, db::DbError> {
    game_versions::acquire_download(&state.db, version_name.to_owned(), reacquire).await
}

pub async fn mark_download_running(
    state: &AppState,
    version_name: &str,
) -> Result<(), db::DbError> {
    game_versions::mark_running(&state.db, version_name.to_owned()).await
}

/// Record download progress. Throttled by the caller; failures are logged,
/// never fatal (progress is an observation, like audit).
pub async fn record_download_progress(state: &AppState, version: String, bytes: i64) {
    game_versions::set_progress(&state.db, version, bytes).await
}

pub async fn mark_download_done(
    state: &AppState,
    version_name: &str,
    bytes: i64,
    sha256: String,
) -> Result<(), db::DbError> {
    game_versions::mark_done(&state.db, version_name.to_owned(), bytes, sha256).await
}

pub async fn mark_download_failed(
    state: &AppState,
    version_name: &str,
    error: String,
) -> Result<(), db::DbError> {
    game_versions::mark_failed(&state.db, version_name.to_owned(), error).await
}

/// One download lifecycle row, `None` when no download was ever requested
/// for the version.
pub async fn find_download(
    state: &AppState,
    version_name: &str,
) -> Result<Option<DownloadRow>, db::DbError> {
    game_versions::find_download(&state.db, version_name.to_owned()).await
}

/// Remove a download's lifecycle row entirely: the version reads as "not
/// downloaded" again afterwards. Used by tarball cleanup.
pub async fn delete_download_row(state: &AppState, version_name: &str) -> Result<(), db::DbError> {
    game_versions::delete_download(&state.db, version_name.to_owned()).await
}

/// Startup recovery: queued/running download rows can only be leftovers
/// from a previous process (downloads live in background tasks) — mark
/// them failed so the slot becomes claimable again.
pub async fn reset_stale_downloads(state: &AppState) -> Result<u64, db::DbError> {
    game_versions::reset_stale(&state.db).await
}
