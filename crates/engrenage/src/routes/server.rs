//! `/api/server` endpoints: the assigned game version and the server
//! process lifecycle (start / stop / restart / status). Handlers only
//! extract input, delegate to `lifecycle` and shape responses; the audit
//! trail is written here because only the handler knows the acting user.

use axum::{
    Extension, Json,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::auth::session::SessionContext;
use crate::error::{AppError, ErrorCode};
use crate::lifecycle::error::{AssignError, ManagerError};
use crate::lifecycle::server_state;
use crate::state::AppState;
use db::audit;
use gameserver::process::ServerStatus;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssignInput {
    pub version: String,
}

/// The lifecycle state, serialized lowercase to match the client contract.
#[derive(Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ServerState {
    Stopped,
    Starting,
    Running,
    Stopping,
    Failed,
    Unknown,
}

impl From<&ServerStatus> for ServerState {
    fn from(status: &ServerStatus) -> Self {
        match status {
            ServerStatus::Stopped => ServerState::Stopped,
            ServerStatus::Starting => ServerState::Starting,
            ServerStatus::Running { .. } => ServerState::Running,
            ServerStatus::Stopping => ServerState::Stopping,
            ServerStatus::Failed { .. } => ServerState::Failed,
            ServerStatus::Unknown => ServerState::Unknown,
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerStatusResponse {
    state: ServerState,
    assigned_version: Option<String>,
    pid: Option<u32>,
    uptime_ms: Option<u64>,
    detail: Option<String>,
}

impl ServerStatusResponse {
    fn build(state: &AppState, assigned_version: Option<String>) -> Result<Self, ManagerError> {
        let status = state.services.server.status()?;
        let (pid, uptime_ms, detail) = match &status {
            ServerStatus::Running { pid, uptime } => (
                Some(*pid),
                uptime.map(|uptime| uptime.as_millis() as u64),
                None,
            ),
            ServerStatus::Failed { message } => (None, None, Some(message.clone())),
            _ => (None, None, None),
        };
        Ok(Self {
            state: ServerState::from(&status),
            assigned_version,
            pid,
            uptime_ms,
            detail,
        })
    }
}

fn manager_error(err: ManagerError) -> AppError {
    match err {
        ManagerError::NotConfigured => AppError::Conflict(
            ErrorCode::ServerNotConfigured,
            "no server version is assigned".to_owned(),
        ),
        ManagerError::NotInstalled(name) => AppError::Conflict(
            ErrorCode::VersionNotInstalled,
            format!("version '{name}' is not extracted"),
        ),
        ManagerError::Running => AppError::Conflict(
            ErrorCode::ServerRunning,
            "the server is running or starting".to_owned(),
        ),
        ManagerError::NotRunning => AppError::Conflict(
            ErrorCode::ServerNotRunning,
            "the server is not running".to_owned(),
        ),
        ManagerError::Internal(err) => AppError::Internal(err),
    }
}

/// `GET /api/server/status` - lifecycle state, assignment, pid and uptime.
pub async fn status(State(state): State<AppState>) -> Result<Json<ServerStatusResponse>, AppError> {
    let assigned_version = server_state::assigned_version(&state).await?;
    let response = ServerStatusResponse::build(&state, assigned_version).map_err(manager_error)?;
    Ok(Json(response))
}

/// `POST /api/server/start` - start the assigned version (non-blocking: the
/// caller observes `starting`/`running` via subsequent status reads).
pub async fn start(
    State(state): State<AppState>,
    Extension(ctx): Extension<SessionContext>,
) -> Result<Json<ServerStatusResponse>, AppError> {
    state
        .services
        .server
        .clone()
        .start(&state)
        .await
        .map_err(manager_error)?;

    audit::record(&state.db, "server_start", &ctx.username, None).await;
    let assigned_version = server_state::assigned_version(&state).await?;
    let response = ServerStatusResponse::build(&state, assigned_version).map_err(manager_error)?;
    Ok(Json(response))
}

/// `POST /api/server/stop` - graceful stop, bounded by the stop policy.
pub async fn stop(
    State(state): State<AppState>,
    Extension(ctx): Extension<SessionContext>,
) -> Result<Json<ServerStatusResponse>, AppError> {
    state
        .services
        .server
        .clone()
        .stop()
        .await
        .map_err(manager_error)?;

    audit::record(&state.db, "server_stop", &ctx.username, None).await;
    let assigned_version = server_state::assigned_version(&state).await?;
    let response = ServerStatusResponse::build(&state, assigned_version).map_err(manager_error)?;
    Ok(Json(response))
}

/// `POST /api/server/restart` - stop then start the currently assigned
/// version, atomically.
pub async fn restart(
    State(state): State<AppState>,
    Extension(ctx): Extension<SessionContext>,
) -> Result<Json<ServerStatusResponse>, AppError> {
    state
        .services
        .server
        .clone()
        .restart(&state)
        .await
        .map_err(manager_error)?;

    audit::record(&state.db, "server_restart", &ctx.username, None).await;
    let assigned_version = server_state::assigned_version(&state).await?;
    let response = ServerStatusResponse::build(&state, assigned_version).map_err(manager_error)?;
    Ok(Json(response))
}

/// `GET /api/server/version` - the currently assigned version or `null`.
pub async fn get_assigned_version(
    State(state): State<AppState>,
) -> Result<Json<serde_json::Value>, AppError> {
    let version = server_state::assigned_version(&state).await?;
    Ok(Json(json!({ "version": version })))
}

/// `PUT /api/server/version` - assign a version. 400 for an invalid name,
/// 404 for an unknown version, 409 when its runner folder is not on disk
/// (extraction happens when the tarball is downloaded), 409 while the
/// server is running or starting.
pub async fn assign_version(
    State(state): State<AppState>,
    Extension(ctx): Extension<SessionContext>,
    Json(input): Json<AssignInput>,
) -> Result<Response, AppError> {
    let name = server_state::assign_version(&state, &input.version)
        .await
        .map_err(|err| match err {
            AssignError::Invalid(name) => AppError::BadRequest(
                ErrorCode::InvalidVersion,
                format!("invalid version '{name}'"),
            ),
            AssignError::Unknown(name) => AppError::NotFound(format!("unknown version '{name}'")),
            AssignError::NotInstalled(name) => AppError::Conflict(
                ErrorCode::VersionNotInstalled,
                format!("version '{name}' is not extracted"),
            ),
            AssignError::Running => AppError::Conflict(
                ErrorCode::ServerRunning,
                "stop the server before changing versions".to_owned(),
            ),
            AssignError::Internal(err) => AppError::Internal(err),
        })?;

    audit::record(
        &state.db,
        "version_assign",
        &ctx.username,
        Some(name.clone()),
    )
    .await;
    Ok((StatusCode::OK, Json(json!({ "version": name }))).into_response())
}
