//! `/api/server` endpoints: the assigned game version and the server
//! process lifecycle (start / stop / restart). Status is served over the
//! `/api/server/ws/status` WebSocket stream — there is no HTTP status
//! route. Handlers only extract input, delegate to `lifecycle` and shape
//! responses; the audit trail is written here because only the handler
//! knows the acting user.

use axum::{
    Extension, Json,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::auth::session::SessionContext;
use crate::error::AppError;
use crate::lifecycle::error::ManagerError;
use crate::state::AppState;
use bridge::protocol::{AutostartState, ServerState, StatusMessage};
use db::audit;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssignInput {
    pub version: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerStatusResponse {
    state: ServerState,
    assigned_version: Option<String>,
    pid: Option<u32>,
    uptime_ms: Option<u64>,
    detail: Option<String>,
    startup_warning: bool,
    /// What the boot-time autostart did for this manager's lifetime.
    autostart: AutostartState,
    /// Technical detail, present only for `failed`.
    autostart_message: Option<String>,
}

impl ServerStatusResponse {
    fn build(state: &AppState, assigned_version: Option<String>) -> Result<Self, ManagerError> {
        let status = state.services.server.status()?;
        let StatusMessage::Status {
            state: status,
            pid,
            uptime_ms,
            detail,
            startup_warning,
            ..
        } = crate::server_status::to_message(&status);
        let outcome = state.services.server.autostart_outcome();
        let (autostart, autostart_message) =
            crate::server_status::autostart_outcome(outcome.as_ref());
        Ok(Self {
            state: status,
            assigned_version,
            pid,
            uptime_ms,
            detail,
            startup_warning: startup_warning.unwrap_or(false),
            autostart,
            autostart_message,
        })
    }
}

/// `POST /api/server/start` - start the assigned version (non-blocking: the
/// caller observes `starting`/`running` on the status WebSocket stream).
pub async fn start(
    State(state): State<AppState>,
    Extension(ctx): Extension<SessionContext>,
) -> Result<Json<ServerStatusResponse>, AppError> {
    crate::lifecycle::start_and_seed(&state).await?;

    audit::record(&state.db, "server_start", &ctx.username, None).await;
    let assigned_version = state.services.server.assigned_version().await?;
    let response = ServerStatusResponse::build(&state, assigned_version)?;
    Ok(Json(response))
}

/// `POST /api/server/stop` - graceful stop, bounded by the stop policy.
pub async fn stop(
    State(state): State<AppState>,
    Extension(ctx): Extension<SessionContext>,
) -> Result<Json<ServerStatusResponse>, AppError> {
    crate::lifecycle::stop_and_clear(&state).await?;

    audit::record(&state.db, "server_stop", &ctx.username, None).await;
    let assigned_version = state.services.server.assigned_version().await?;
    let response = ServerStatusResponse::build(&state, assigned_version)?;
    Ok(Json(response))
}

/// `POST /api/server/restart` - stop then start the currently assigned
/// version, atomically.
pub async fn restart(
    State(state): State<AppState>,
    Extension(ctx): Extension<SessionContext>,
) -> Result<Json<ServerStatusResponse>, AppError> {
    crate::lifecycle::restart_and_seed(&state).await?;

    audit::record(&state.db, "server_restart", &ctx.username, None).await;
    let assigned_version = state.services.server.assigned_version().await?;
    let response = ServerStatusResponse::build(&state, assigned_version)?;
    Ok(Json(response))
}

/// `GET /api/server/version` - the currently assigned version or `null`.
pub async fn get_assigned_version(
    State(state): State<AppState>,
) -> Result<Json<serde_json::Value>, AppError> {
    let version = state.services.server.assigned_version().await?;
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
    let name = state.services.server.assign_version(&input.version).await?;

    audit::record(
        &state.db,
        "version_assign",
        &ctx.username,
        Some(name.clone()),
    )
    .await;
    Ok((StatusCode::OK, Json(json!({ "version": name }))).into_response())
}
