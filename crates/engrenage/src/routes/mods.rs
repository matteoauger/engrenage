//! Authenticated HTTP adapter for ModDB discovery and version-scoped desired sets.
use axum::{
    Json,
    extract::{Multipart, Path, Query, State},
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
    #[serde(default)]
    offset: usize,
    #[serde(default)]
    sort: Option<String>,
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

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RevisionRequest {
    expected_revision: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateRequest {
    release_id: i64,
    expected_revision: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateAllRequest {
    entries: Vec<gameserver::mods::UpdateChoice>,
    expected_revision: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportRequest {
    source_version: String,
    expected_source_revision: u64,
    expected_target_revision: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewRequest {
    target_version: String,
    expected_revision: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplyRequest {
    target_version: String,
    expected_revision: u64,
    preview_token: String,
}

pub async fn deployment(
    State(state): State<AppState>,
) -> Result<Json<gameserver::mods::DeploymentStatus>, AppError> {
    Ok(Json(
        state
            .services
            .mods
            .deployment(&state.services.server)
            .await?,
    ))
}

pub async fn preview_deployment(
    State(state): State<AppState>,
    Json(input): Json<PreviewRequest>,
) -> Result<Json<gameserver::mods::DeploymentPreview>, AppError> {
    Ok(Json(
        state
            .services
            .mods
            .preview(
                &state.services.server,
                &input.target_version,
                input.expected_revision,
            )
            .await?,
    ))
}

pub async fn apply_deployment(
    State(state): State<AppState>,
    Json(input): Json<ApplyRequest>,
) -> Result<Response, AppError> {
    let job = state
        .services
        .mods
        .start_apply(
            &state.services.server,
            &input.target_version,
            input.expected_revision,
            &input.preview_token,
        )
        .await?;
    Ok((StatusCode::ACCEPTED, Json(job)).into_response())
}

pub async fn adoption_preview(
    State(state): State<AppState>,
) -> Result<Json<gameserver::mods::AdoptionPreview>, AppError> {
    Ok(Json(
        state
            .services
            .mods
            .adoption_preview(&state.services.server)
            .await?,
    ))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdoptRequest {
    live_fingerprint: String,
    expected_target_revision: u64,
    decisions: Vec<gameserver::mods::AdoptionDecision>,
}

pub async fn adopt(
    State(state): State<AppState>,
    Json(input): Json<AdoptRequest>,
) -> Result<Json<gameserver::mods::AdoptionResult>, AppError> {
    Ok(Json(
        state
            .services
            .mods
            .adopt(
                &state.services.server,
                &input.live_fingerprint,
                input.expected_target_revision,
                input.decisions,
            )
            .await?,
    ))
}

pub async fn upload(
    State(state): State<AppState>,
    Path(version): Path<String>,
    mut multipart: Multipart,
) -> Result<Response, AppError> {
    const MAX_UPLOAD_FILES: usize = 500;
    let mut expected_revision = None;
    let mut uploads = Vec::new();
    while let Some(field) = multipart.next_field().await.map_err(|error| {
        AppError::BadRequest(
            crate::error::ErrorCode::BadRequest,
            format!("invalid multipart upload: {error}"),
        )
    })? {
        match field.name() {
            Some("expectedRevision") => {
                let value = field.text().await.map_err(|error| {
                    AppError::BadRequest(
                        crate::error::ErrorCode::BadRequest,
                        format!("invalid expected revision: {error}"),
                    )
                })?;
                expected_revision = Some(value.parse::<u64>().map_err(|_| {
                    AppError::BadRequest(
                        crate::error::ErrorCode::BadRequest,
                        "invalid expected revision".into(),
                    )
                })?);
            }
            Some("file") => {
                if uploads.len() >= MAX_UPLOAD_FILES {
                    return Err(AppError::BadRequest(
                        crate::error::ErrorCode::BadRequest,
                        "too many uploaded files".into(),
                    ));
                }
                let file_name = field.file_name().map(str::to_owned).ok_or_else(|| {
                    AppError::BadRequest(
                        crate::error::ErrorCode::BadRequest,
                        "file must include a filename".into(),
                    )
                })?;
                let bytes = field.bytes().await.map_err(|error| {
                    AppError::BadRequest(
                        crate::error::ErrorCode::BadRequest,
                        format!("could not read uploaded archive: {error}"),
                    )
                })?;
                uploads.push((bytes.to_vec(), file_name));
            }
            _ => {}
        }
    }
    let expected_revision = expected_revision.ok_or_else(|| {
        AppError::BadRequest(
            crate::error::ErrorCode::BadRequest,
            "expectedRevision is required".into(),
        )
    })?;
    if uploads.is_empty() {
        return Err(AppError::BadRequest(
            crate::error::ErrorCode::BadRequest,
            "at least one file is required".into(),
        ));
    }
    let uploads = uploads
        .into_iter()
        .map(|(bytes, file_name)| gameserver::mods::LocalModUpload { bytes, file_name })
        .collect();
    let job = state
        .services
        .mods
        .start_uploads(version, expected_revision, uploads)
        .await?;
    Ok((StatusCode::ACCEPTED, Json(job)).into_response())
}

pub async fn import_sources(
    State(state): State<AppState>,
    Path(version): Path<String>,
) -> Result<Json<Value>, AppError> {
    let sources = state.services.mods.import_sources(&version).await?;
    Ok(Json(json!({ "sources": sources })))
}

pub async fn import(
    State(state): State<AppState>,
    Path(version): Path<String>,
    Json(input): Json<ImportRequest>,
) -> Result<Response, AppError> {
    let job = state
        .services
        .mods
        .start_import(
            (*state.services.server).clone(),
            version,
            input.source_version,
            input.expected_source_revision,
            input.expected_target_revision,
        )
        .await?;
    Ok((StatusCode::ACCEPTED, Json(job)).into_response())
}

pub async fn catalog(
    State(state): State<AppState>,
    Query(input): Query<CatalogQuery>,
) -> Result<Json<Value>, AppError> {
    if input.q.len() > 150 || input.offset > 100_000 {
        return Err(AppError::BadRequest(
            crate::error::ErrorCode::BadRequest,
            "search too long".into(),
        ));
    }
    let sort = match input.sort.as_deref() {
        None | Some("recent") => downloader::mods::CatalogSort::RecentlyUpdated,
        Some("downloads") => downloader::mods::CatalogSort::MostDownloaded,
        _ => {
            return Err(AppError::BadRequest(
                crate::error::ErrorCode::BadRequest,
                "invalid catalog sort".into(),
            ));
        }
    };
    let page = state
        .services
        .mods
        .catalog(
            &input.game_version,
            &input.q,
            input.compatible_only,
            sort,
            input.offset,
        )
        .await?;
    Ok(Json(
        json!({"versionSupported": page.version_supported, "items": page.items, "nextOffset": page.next_offset}),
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

pub async fn thumbnail(
    State(state): State<AppState>,
    Path((version, mod_id)): Path<(String, String)>,
) -> Result<Response, AppError> {
    let (bytes, media_type) = state
        .services
        .mods
        .thumbnail(&version, &mod_id)
        .await?
        .ok_or_else(|| AppError::NotFound("mod thumbnail not found".into()))?;
    Ok((
        [
            (axum::http::header::CONTENT_TYPE, media_type),
            (axum::http::header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            (axum::http::header::CACHE_CONTROL, "private, no-store"),
        ],
        bytes,
    )
        .into_response())
}

pub async fn check(
    State(state): State<AppState>,
    Path(version): Path<String>,
) -> Result<Json<Value>, AppError> {
    let (manifest, check_unavailable) = state.services.mods.check(&version).await?;
    Ok(Json(
        json!({"schemaVersion": manifest.schema_version, "gameVersion": manifest.game_version,
        "revision": manifest.revision, "mods": manifest.mods, "check": manifest.check,
        "checkUnavailable": check_unavailable}),
    ))
}

pub async fn remove(
    State(state): State<AppState>,
    Path((version, mod_id)): Path<(String, String)>,
    Json(input): Json<RevisionRequest>,
) -> Result<Json<gameserver::mods::Manifest>, AppError> {
    Ok(Json(
        state
            .services
            .mods
            .remove(&version, &mod_id, input.expected_revision)
            .await?,
    ))
}

pub async fn update(
    State(state): State<AppState>,
    Path((version, mod_id)): Path<(String, String)>,
    Json(input): Json<UpdateRequest>,
) -> Result<Response, AppError> {
    let job = state
        .services
        .mods
        .start_update(
            version,
            vec![gameserver::mods::UpdateChoice {
                mod_id,
                release_id: input.release_id,
            }],
            input.expected_revision,
        )
        .await?;
    Ok((StatusCode::ACCEPTED, Json(job)).into_response())
}

pub async fn update_all(
    State(state): State<AppState>,
    Path(version): Path<String>,
    Json(input): Json<UpdateAllRequest>,
) -> Result<Response, AppError> {
    let job = state
        .services
        .mods
        .start_update(version, input.entries, input.expected_revision)
        .await?;
    Ok((StatusCode::ACCEPTED, Json(job)).into_response())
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
