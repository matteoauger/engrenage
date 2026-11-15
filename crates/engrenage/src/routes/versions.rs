//! `/api/versions` endpoints: version listing, feed refresh, download
//! lifecycle. Handlers only extract input and shape responses; logic and
//! SQL live in `versions` and `db::game_versions`.

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::Serialize;
use serde_json::json;

use crate::db::game_versions::{self, DownloadRow, GameVersionRow};
use crate::error::{AppError, ErrorCode};
use crate::state::AppState;
use crate::versions::{self, StartDownloadError};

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

impl DownloadInfo {
    fn from_row(state: &AppState, row: DownloadRow) -> Self {
        let file_present = downloader::GameVersion::parse(&row.version)
            .map(|version| versions::tarball_present(&state.config, &version))
            .unwrap_or(false);
        Self {
            state: row.state,
            bytes: row.bytes,
            sha256: row.sha256,
            error: row.error,
            started_at: row.started_at,
            finished_at: row.finished_at,
            file_present,
        }
    }
}

pub async fn list(State(state): State<AppState>) -> Result<Json<serde_json::Value>, AppError> {
    let rows = game_versions::list_versions(&state.db).await?;
    let downloads = game_versions::list_downloads(&state.db).await?;

    // Newest first, semver order; unparseable names (impossible via the
    // upsert paths) sink to the end rather than breaking the listing.
    let mut rows: Vec<(Option<downloader::GameVersion>, GameVersionRow)> = rows
        .into_iter()
        .map(|row| (downloader::GameVersion::parse(&row.name), row))
        .collect();
    rows.sort_by(|(a, _), (b, _)| b.cmp(a));

    let items: Vec<VersionInfo> = rows
        .into_iter()
        .map(|(_, row)| VersionInfo {
            download: downloads
                .iter()
                .find(|download| download.version == row.name)
                .map(|download| DownloadInfo::from_row(&state, download.clone())),
            name: row.name,
            channel: row.channel,
            source: row.source,
            discovered_at: row.discovered_at,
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
/// the response; 409 when a download is already queued/running (or done
/// and still on disk — retrying those needs the file removed first).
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
    let row = game_versions::find_download(&state.db, version)
        .await?
        .ok_or_else(|| AppError::NotFound("no download for this version".to_owned()))?;

    Ok(Json(DownloadInfo::from_row(&state, row)))
}
