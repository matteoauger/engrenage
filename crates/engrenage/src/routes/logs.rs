//! Authenticated API for searchable Vintage Story server logs.

use axum::{
    Json,
    extract::{Query, State},
};
use serde::Deserialize;

use gameserver::{LogSearch, LogsError};

use crate::{error::AppError, state::AppState};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogQueryParams {
    pub query: Option<String>,
    pub level: Option<String>,
    pub source: Option<String>,
    pub from: Option<String>,
    pub to: Option<String>,
    pub before_timestamp: Option<String>,
    pub before_id: Option<i64>,
    pub snapshot_id: Option<i64>,
    pub limit: Option<usize>,
}

/// `GET /api/logs/files` — discovered files and their indexed/disk sizes.
pub async fn files(State(state): State<AppState>) -> Result<Json<gameserver::LogFiles>, AppError> {
    state
        .services
        .server
        .server_log_files()
        .await
        .map(Json)
        .map_err(map_logs_error)
}

/// `GET /api/logs/entries` — filtered, cursor-paginated log entries.
pub async fn entries(
    State(state): State<AppState>,
    Query(params): Query<LogQueryParams>,
) -> Result<Json<gameserver::LogPage>, AppError> {
    let search = LogSearch {
        query: params.query,
        level: params.level,
        source: params.source,
        from: params.from,
        to: params.to,
        before_timestamp: params.before_timestamp,
        before_id: params.before_id,
        snapshot_id: params.snapshot_id,
        limit: params.limit,
    };
    state
        .services
        .server
        .search_server_logs(search)
        .await
        .map(Json)
        .map_err(map_logs_error)
}

fn map_logs_error(error: LogsError) -> AppError {
    match error {
        LogsError::InvalidQuery(message) => {
            AppError::BadRequest(crate::error::ErrorCode::BadRequest, message)
        }
        error => AppError::Internal(anyhow::anyhow!(error)),
    }
}
