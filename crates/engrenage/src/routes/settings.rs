//! `/api/settings` endpoints: the dashboard-editable subset of the
//! configuration. TOML is the single source of truth — a PATCH writes
//! through `config::ConfigStore::edit_many` into `engrenage.toml` (one
//! atomic write for all changed keys) and only takes effect where the
//! setting is consumed (e.g. autostart at boot; the port at the next
//! server spawn). Handlers shape responses and delegate to the store; the
//! store owns serialization, validation and the atomic write.

use std::sync::Arc;

use axum::{Extension, Json, extract::State};
use serde::{Deserialize, Serialize};

use config::{ConfigError, Edit};
use db::audit;

use crate::auth::session::SessionContext;
use crate::error::{AppError, ErrorCode};
use crate::state::AppState;

/// The dashboard-editable settings. New fields join here (and in the
/// frontend's settings surface); fields that cannot change at runtime
/// (listen_addr, data_dir, …) stay out by design.
///
/// GET always exposes every field. PATCH uses [`SettingsPatch`], where absent
/// values remain unchanged. The port is applied on the next server spawn;
/// changing it does not silently restart a running server.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct SettingsDto {
    pub autostart_gameserver: bool,
    pub server_port: u16,
    pub log_retention_months: u8,
}

/// PATCH accepts only changed values; absent fields remain untouched.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct SettingsPatch {
    pub autostart_gameserver: Option<bool>,
    pub server_port: Option<u16>,
    pub log_retention_months: Option<u8>,
}

impl From<&config::Config> for SettingsDto {
    fn from(config: &config::Config) -> Self {
        Self {
            autostart_gameserver: config.server.autostart_gameserver,
            server_port: config.server.port,
            log_retention_months: config.server.log_retention_months,
        }
    }
}

/// Read the current settings.
pub async fn get(state: State<AppState>) -> Json<SettingsDto> {
    Json(SettingsDto::from(&state.config.get()))
}

/// Persist changed settings into the config file and confirm with the
/// resulting values.
pub async fn patch(
    state: State<AppState>,
    Extension(ctx): Extension<SessionContext>,
    Json(input): Json<SettingsPatch>,
) -> Result<Json<SettingsDto>, AppError> {
    if input
        .log_retention_months
        .is_some_and(|months| ![1, 3, 6, 12, 24].contains(&months))
    {
        return Err(AppError::BadRequest(
            ErrorCode::BadRequest,
            "logRetentionMonths must be one of 1, 3, 6, 12, or 24".to_owned(),
        ));
    }

    let mut edits = Vec::new();
    if let Some(autostart) = input.autostart_gameserver {
        edits.push(edit("server.autostart_gameserver", autostart)?);
    }
    if let Some(port) = input.server_port {
        edits.push(edit("server.port", port)?);
    }
    if let Some(months) = input.log_retention_months {
        edits.push(edit("server.log_retention_months", months)?);
    }
    if edits.is_empty() {
        return Err(AppError::BadRequest(
            ErrorCode::BadRequest,
            "at least one setting must be provided".to_owned(),
        ));
    }

    // Blocking file I/O under a write lock: keep it off the async core.
    // All keys are applied atomically: a failure (e.g. an invalid port)
    // leaves the file and the running config untouched.
    let store = Arc::clone(&state.config);
    let updated = tokio::task::spawn_blocking(move || store.edit_many(edits))
        .await
        .map_err(|err| AppError::Internal(anyhow::anyhow!("config edit task: {err}")))?
        .map_err(|err| match err {
            // Validation failures surface as a 400 with the message,
            // whether they come from the request itself (an invalid
            // port) or from the backing file (hand-edited into an
            // invalid state since boot) — both are far more actionable
            // than a generic 500.
            ConfigError::Validate(message) => AppError::BadRequest(ErrorCode::BadRequest, message),
            err => AppError::Internal(anyhow::anyhow!("persisting settings: {err}")),
        })?;

    let mut details = Vec::new();
    if input.autostart_gameserver.is_some() {
        details.push(format!(
            "autostart_gameserver={}",
            updated.server.autostart_gameserver
        ));
    }
    if input.server_port.is_some() {
        details.push(format!("port={}", updated.server.port));
    }
    if input.log_retention_months.is_some() {
        details.push(format!(
            "log_retention_months={}",
            updated.server.log_retention_months
        ));
    }
    audit::record(
        &state.db,
        "settings_update",
        &ctx.username,
        Some(details.join(", ")),
    )
    .await;

    tracing::info!(
        autostart_gameserver = updated.server.autostart_gameserver,
        port = updated.server.port,
        log_retention_months = updated.server.log_retention_months,
        "settings updated"
    );
    Ok(Json(SettingsDto::from(&updated)))
}

/// Build one serializable edit, mapping the (defensive) serialization
/// failure onto an internal error.
fn edit<T: Serialize>(key: &'static str, value: T) -> Result<Edit, AppError> {
    Edit::new(key, value)
        .map_err(|err| AppError::Internal(anyhow::anyhow!("building edit '{key}': {err}")))
}
