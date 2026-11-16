//! `/api/server` endpoints: the assigned game version the (future) server
//! lifecycle will run. Handlers only extract input, delegate to
//! `server_state` and shape responses; the audit trail is written here
//! because only the handler knows the acting user.

use axum::{
    Extension, Json,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use serde_json::json;

use crate::auth::session::SessionContext;
use crate::db::audit;
use crate::error::{AppError, ErrorCode};
use crate::server_state::{self, AssignError};
use crate::state::AppState;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssignInput {
    pub version: String,
}

/// `GET /api/server/version` — the currently assigned version or `null`.
pub async fn get_assigned_version(
    State(state): State<AppState>,
) -> Result<Json<serde_json::Value>, AppError> {
    let version = server_state::assigned_version(&state).await?;
    Ok(Json(json!({ "version": version })))
}

/// `PUT /api/server/version` — assign a version. 400 for an invalid name,
/// 404 for an unknown version, 409 when its runner folder is not on disk
/// (extraction happens when the tarball is downloaded).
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
