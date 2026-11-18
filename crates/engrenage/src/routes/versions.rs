//! `/api/versions` endpoints: version listing, feed refresh, download
//! lifecycle. Handlers only extract input and shape responses; logic and
//! persistence live in `versions` (whose `state` module owns every db
//! interaction). The audit trail is written here because only the handler
//! knows the acting user.

use axum::{
    Extension, Json,
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::Serialize;
use serde_json::json;

use db::audit;

use crate::auth::session::SessionContext;
use crate::error::{AppError, ErrorCode};
use crate::lifecycle::server_state;
use crate::state::AppState;
use crate::versions;
use crate::versions::error::{DeleteTarballError, StartDownloadError};
use crate::versions::state::{self, VersionEntry};

/// One entry of `GET /api/versions`.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionInfo {
    pub name: String,
    pub channel: String,
    pub source: String,
    pub discovered_at: i64,
    /// Present once a download has been requested for this version.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub download: Option<DownloadInfo>,
    /// Present once an installation (tarball extraction) has been
    /// requested for this version.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub install: Option<InstallInfo>,
}

/// Download lifecycle details, embedded in `VersionInfo` and returned
/// standalone by the status endpoint.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadInfo {
    pub state: String,
    pub bytes: Option<i64>,
    pub sha256: Option<String>,
    pub error: Option<String>,
    pub started_at: Option<i64>,
    pub finished_at: Option<i64>,
    /// Whether the tarball file is on disk right now (a `done` download
    /// can have its file deleted out-of-band).
    pub file_present: bool,
}

/// Installation lifecycle details, embedded in `VersionInfo` (no
/// standalone endpoint: the list is polled while jobs are in flight).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallInfo {
    pub state: String,
    pub error: Option<String>,
    pub started_at: Option<i64>,
    pub finished_at: Option<i64>,
    /// Size of the extracted runner folder, recorded at extraction time.
    pub bytes: Option<i64>,
    /// Whether the runner folder is on disk right now.
    pub folder_present: bool,
}

pub async fn list(State(state): State<AppState>) -> Result<Json<serde_json::Value>, AppError> {
    let entries = state::list(&state).await?;

    let items: Vec<VersionInfo> = entries
        .into_iter()
        .map(|entry| {
            let VersionEntry {
                version,
                download,
                install,
                tarball_present,
                folder_present,
            } = entry;
            VersionInfo {
                name: version.name,
                channel: version.channel,
                source: version.source,
                discovered_at: version.discovered_at,
                download: download.map(|row| DownloadInfo {
                    state: row.state,
                    bytes: row.bytes,
                    sha256: row.sha256,
                    error: row.error,
                    started_at: row.started_at,
                    finished_at: row.finished_at,
                    file_present: tarball_present,
                }),
                install: install.map(|row| InstallInfo {
                    state: row.state,
                    error: row.error,
                    started_at: row.started_at,
                    finished_at: row.finished_at,
                    bytes: row.bytes,
                    folder_present,
                }),
            }
        })
        .collect();

    Ok(Json(json!({ "versions": items })))
}

/// Force a feed refresh out-of-band (the loop refreshes on startup and
/// every six hours by default).
pub async fn refresh(State(state): State<AppState>) -> Result<Json<serde_json::Value>, AppError> {
    let count = versions::refresh(&state).await?;
    Ok(Json(json!({ "count": count })))
}

/// Start a background download. 202 because the download continues after
/// the response; 409 when a download is already queued/running for the
/// version. Downloading an already-downloaded version is allowed: it is
/// the retry path for failed downloads/extractions.
pub async fn start_download(
    State(state): State<AppState>,
    Path(version): Path<String>,
) -> Result<Response, AppError> {
    match versions::start_download(&state, &version).await {
        Ok(()) => Ok((StatusCode::ACCEPTED, Json(json!({ "state": "queued" }))).into_response()),
        Err(StartDownloadError::InvalidVersion(name)) => Err(AppError::BadRequest(
            ErrorCode::InvalidVersion,
            format!("invalid version '{name}'"),
        )),
        Err(StartDownloadError::AlreadyRunning) => Err(AppError::Conflict(
            ErrorCode::DownloadAlreadyRunning,
            "download already queued or running".to_owned(),
        )),
        Err(StartDownloadError::Internal(err)) => Err(AppError::Internal(err)),
    }
}

/// Poll a download's status. 404 when no download was ever requested for
/// the version.
pub async fn download_status(
    State(state): State<AppState>,
    Path(version): Path<String>,
) -> Result<Json<DownloadInfo>, AppError> {
    let row = state::find_download(&state, &version)
        .await?
        .ok_or_else(|| AppError::NotFound("no download for this version".to_owned()))?;

    let file_present = downloader::GameVersion::parse(&version)
        .map(|parsed| versions::tarball_present(&state.config, &parsed))
        .unwrap_or(false);

    Ok(Json(DownloadInfo {
        state: row.state,
        bytes: row.bytes,
        sha256: row.sha256,
        error: row.error,
        started_at: row.started_at,
        finished_at: row.finished_at,
        file_present,
    }))
}

/// Housekeeping: remove a downloaded tarball together with its runner
/// folder and lifecycle rows, so the version reads as neither
/// downloaded nor installed. 409 when the version is the assigned one
/// (in use) or has a download/installation in flight.
pub async fn delete_download(
    State(state): State<AppState>,
    Extension(ctx): Extension<SessionContext>,
    Path(version): Path<String>,
) -> Result<StatusCode, AppError> {
    // The assignment gate lives here (not in `versions`) because
    // `server_state` already imports `versions` — the reverse dependency
    // would be a cycle.
    //
    // This gate plus `assign_version`'s runner-folder check is a
    // non-atomic check-then-act on both sides: a concurrent
    // `PUT /api/server/version` for this same version can pass its own
    // folder check and write the assignment between our
    // `assigned_version` read here and `delete_tarball` removing the
    // files, leaving an assigned version without a runner folder.
    // Accepted for a single-admin tool (the realistic concurrency is two
    // browser tabs): reassigning or re-downloading recovers, and
    // `assigned_version` tolerates the resulting stored state rather
    // than failing on it.
    let assigned = server_state::assigned_version(&state).await?;
    if assigned.as_deref() == Some(version.as_str()) {
        // Deleting the assigned version is doubly refused while the server
        // is running: the error names the action to take first.
        if state.services.server.is_busy() {
            return Err(AppError::Conflict(
                ErrorCode::ServerRunning,
                format!("stop the server before deleting version '{version}'"),
            ));
        }
        return Err(AppError::Conflict(
            ErrorCode::VersionInUse,
            format!("version '{version}' is the assigned server version"),
        ));
    }

    match versions::delete_tarball(&state, &version).await {
        Ok(()) => {
            audit::record(
                &state.db,
                "version_delete",
                &ctx.username,
                Some(version.clone()),
            )
            .await;
            Ok(StatusCode::NO_CONTENT)
        }
        Err(DeleteTarballError::InvalidVersion(name)) => Err(AppError::BadRequest(
            ErrorCode::InvalidVersion,
            format!("invalid version '{name}'"),
        )),
        Err(DeleteTarballError::NotFound) => Err(AppError::NotFound(
            "no download for this version".to_owned(),
        )),
        Err(DeleteTarballError::InFlight) => Err(AppError::Conflict(
            ErrorCode::DownloadAlreadyRunning,
            "download already queued or running".to_owned(),
        )),
        Err(DeleteTarballError::Internal(err)) => Err(AppError::Internal(err)),
    }
}
