//! Authenticated HTTP adapter for ModDB discovery and version-scoped desired sets.
use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{error::AppError, state::AppState};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogQuery {
    game_version: String,
    #[serde(default)]
    q: String,
    #[serde(default = "yes")]
    compatible_only: bool,
}

fn yes() -> bool {
    true
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DetailQuery {
    game_version: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddRequest {
    mod_db_id: i64,
    release_id: i64,
    expected_revision: u64,
}

pub async fn catalog(
    State(state): State<AppState>,
    Query(input): Query<CatalogQuery>,
) -> Result<Json<Value>, AppError> {
    if input.q.len() > 150 {
        return Err(AppError::BadRequest(
            crate::error::ErrorCode::BadRequest,
            "search too long".into(),
        ));
    }
    let (version_supported, items) = state
        .services
        .mods
        .catalog(&input.game_version, &input.q, input.compatible_only)
        .await?;
    Ok(Json(
        json!({"versionSupported": version_supported, "items": items}),
    ))
}

pub async fn detail(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Query(input): Query<DetailQuery>,
) -> Result<Json<downloader::mods::ModDetail>, AppError> {
    Ok(Json(
        state.services.mods.detail(&input.game_version, id).await?,
    ))
}

pub async fn list(
    State(state): State<AppState>,
    Path(version): Path<String>,
) -> Result<Json<gameserver::mods::Manifest>, AppError> {
    Ok(Json(state.services.mods.list(&version).await?))
}

pub async fn add(
    State(state): State<AppState>,
    Path(version): Path<String>,
    Json(input): Json<AddRequest>,
) -> Result<Response, AppError> {
    let job = state
        .services
        .mods
        .start_add(
            version,
            input.mod_db_id,
            input.release_id,
            input.expected_revision,
        )
        .await?;
    Ok((StatusCode::ACCEPTED, Json(job)).into_response())
}

pub async fn job(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<gameserver::mods::ModJob>, AppError> {
    Ok(Json(state.services.mods.job(&id).await.ok_or_else(
        || AppError::NotFound("mod operation not found".into()),
    )?))
}
