//! Persistence façade for the versions domain: every db interaction the
//! version listing, the download lifecycle and the assignment checks make
//! goes through here. Repositories in `db` own SQL; this module maps
//! persistence rows into gameserver-facing status types.

use std::collections::HashMap;

use downloader::GameVersion;

use crate::install;
use crate::state::GameServer;

use db::game_versions::{self, DownloadRow, GameVersionRow};
use db::installations::{self, InstallationRow};

/// Version metadata exposed by server-domain services.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VersionSummary {
    pub name: String,
    pub channel: String,
    pub source: String,
    pub discovered_at: i64,
}

/// A download lifecycle state independent of its SQLite representation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DownloadState {
    Queued,
    Running,
    Done,
    Failed,
}

impl DownloadState {
    /// Stable state label used by adapters.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Running => "running",
            Self::Done => "done",
            Self::Failed => "failed",
        }
    }

    /// Whether the download currently owns its acquisition slot.
    pub fn is_in_flight(self) -> bool {
        matches!(self, Self::Queued | Self::Running)
    }
}

/// Download progress and terminal state exposed by server-domain services.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadStatus {
    pub state: DownloadState,
    pub bytes: Option<i64>,
    pub sha256: Option<String>,
    pub error: Option<String>,
    pub started_at: Option<i64>,
    pub finished_at: Option<i64>,
}

impl From<&DownloadRow> for DownloadStatus {
    fn from(row: &DownloadRow) -> Self {
        let state = match row.state {
            db::game_versions::DownloadState::Queued => DownloadState::Queued,
            db::game_versions::DownloadState::Running => DownloadState::Running,
            db::game_versions::DownloadState::Done => DownloadState::Done,
            db::game_versions::DownloadState::Failed => DownloadState::Failed,
        };
        Self {
            state,
            bytes: row.bytes,
            sha256: row.sha256.clone(),
            error: row.error.clone(),
            started_at: row.started_at,
            finished_at: row.finished_at,
        }
    }
}

/// An installation lifecycle state independent of its SQLite representation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallState {
    Queued,
    Running,
    Done,
    Failed,
}

impl InstallState {
    /// Stable state label used by adapters.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Running => "running",
            Self::Done => "done",
            Self::Failed => "failed",
        }
    }
}

/// Installation progress and terminal state exposed by server services.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallStatus {
    pub state: InstallState,
    pub error: Option<String>,
    pub started_at: Option<i64>,
    pub finished_at: Option<i64>,
    pub bytes: Option<i64>,
}

impl From<&InstallationRow> for InstallStatus {
    fn from(row: &InstallationRow) -> Self {
        let state = match row.state {
            db::installations::InstallState::Queued => InstallState::Queued,
            db::installations::InstallState::Running => InstallState::Running,
            db::installations::InstallState::Done => InstallState::Done,
            db::installations::InstallState::Failed => InstallState::Failed,
        };
        Self {
            state,
            error: row.error.clone(),
            started_at: row.started_at,
            finished_at: row.finished_at,
            bytes: row.bytes,
        }
    }
}

/// One version listing entry, with acquisition states and on-disk presence.
pub struct VersionEntry {
    pub version: VersionSummary,
    /// Present once a download was ever requested for this version.
    pub download: Option<DownloadStatus>,
    /// Present once an installation (extraction) was ever requested.
    pub install: Option<InstallStatus>,
    /// Whether the tarball file is on disk right now.
    pub tarball_present: bool,
    /// Whether the runner folder is on disk right now.
    pub folder_present: bool,
}

/// The full version listing, one entry per known version, newest first
/// (semver order; unparseable names — impossible via the upsert paths —
/// sink to the end rather than breaking the listing).
pub async fn list(state: &GameServer) -> Result<Vec<VersionEntry>, db::DbError> {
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
                version: VersionSummary {
                    name: row.name,
                    channel: row.channel,
                    source: row.source,
                    discovered_at: row.discovered_at,
                },
                download: download.map(DownloadStatus::from),
                install: install_row.map(InstallStatus::from),
                tarball_present,
                folder_present,
            }
        })
        .collect())
}

/// Upsert every feed version (`source = "feed"`); `discovered_at` is kept
/// from the first discovery. One transaction for the whole batch.
pub async fn record_feed_versions(
    state: &GameServer,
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
    state: &GameServer,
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
    state: &GameServer,
    name: &str,
) -> Result<Option<GameVersionRow>, db::DbError> {
    game_versions::find_version(&state.db, name.to_owned()).await
}

/// Atomically claim the download slot for `version`. Returns `true` when
/// the caller owns it; `false` when a download is already queued/running
/// (see `db::game_versions::acquire_download`).
pub async fn acquire_download(
    state: &GameServer,
    version_name: &str,
    reacquire: bool,
) -> Result<bool, db::DbError> {
    game_versions::acquire_download(&state.db, version_name.to_owned(), reacquire).await
}

pub async fn mark_download_running(
    state: &GameServer,
    version_name: &str,
) -> Result<(), db::DbError> {
    game_versions::mark_running(&state.db, version_name.to_owned()).await
}

/// Record download progress. Throttled by the caller; failures are logged,
/// never fatal (progress is an observation, like audit).
pub async fn record_download_progress(state: &GameServer, version: String, bytes: i64) {
    game_versions::set_progress(&state.db, version, bytes).await
}

pub async fn mark_download_done(
    state: &GameServer,
    version_name: &str,
    bytes: i64,
    sha256: String,
) -> Result<(), db::DbError> {
    game_versions::mark_done(&state.db, version_name.to_owned(), bytes, sha256).await
}

pub async fn mark_download_failed(
    state: &GameServer,
    version_name: &str,
    error: String,
) -> Result<(), db::DbError> {
    game_versions::mark_failed(&state.db, version_name.to_owned(), error).await
}

/// One download lifecycle row, `None` when no download was ever requested
/// for the version.
pub async fn find_download(
    state: &GameServer,
    version_name: &str,
) -> Result<Option<DownloadStatus>, db::DbError> {
    game_versions::find_download(&state.db, version_name.to_owned())
        .await
        .map(|row| row.as_ref().map(DownloadStatus::from))
}

/// Remove a download's lifecycle row entirely: the version reads as "not
/// downloaded" again afterwards. Used by tarball cleanup.
pub async fn delete_download_row(
    state: &GameServer,
    version_name: &str,
) -> Result<(), db::DbError> {
    game_versions::delete_download(&state.db, version_name.to_owned()).await
}

/// Startup recovery: queued/running download rows can only be leftovers
/// from a previous process (downloads live in background tasks) — mark
/// them failed so the slot becomes claimable again.
pub async fn reset_stale_downloads(state: &GameServer) -> Result<u64, db::DbError> {
    game_versions::reset_stale(&state.db).await
}
