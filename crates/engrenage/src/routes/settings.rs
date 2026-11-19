//! `/api/settings` endpoints: the dashboard-editable subset of the
//! configuration. TOML is the single source of truth — a PATCH writes
//! through `config::ConfigStore::edit` into `engrenage.toml` and only
//! takes effect where the setting is consumed (e.g. autostart at boot).
//! Handlers shape responses and delegate to the store; the store owns
//! serialization, validation and the atomic write.

use std::sync::Arc;

use axum::{Extension, Json, extract::State};
use serde::{Deserialize, Serialize};

use config::ConfigError;
use db::audit;

use crate::auth::session::SessionContext;
use crate::error::{AppError, ErrorCode};
use crate::state::AppState;

/// The dashboard-editable settings. New fields join here (and in the
/// frontend's settings surface); fields that cannot change at runtime
/// (listen_addr, data_dir, …) stay out by design.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct SettingsDto {
    pub autostart_gameserver: bool,
}

impl From<&config::Config> for SettingsDto {
    fn from(config: &config::Config) -> Self {
        Self {
            autostart_gameserver: config.server.autostart_gameserver,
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
    Json(input): Json<SettingsDto>,
) -> Result<Json<SettingsDto>, AppError> {
    // Blocking file I/O under a write lock: keep it off the async core.
    let store = Arc::clone(&state.config);
    let updated = tokio::task::spawn_blocking(move || {
        store.edit("server.autostart_gameserver", input.autostart_gameserver)
    })
    .await
    .map_err(|err| AppError::Internal(anyhow::anyhow!("config edit task: {err}")))?
    .map_err(|err| match err {
        // Validation failures come from the backing file (hand-edited
        // since boot), not from the request — but a 4xx with the message
        // is far more actionable than a generic 500.
        ConfigError::Validate(message) => AppError::BadRequest(ErrorCode::BadRequest, message),
        err => AppError::Internal(anyhow::anyhow!("persisting settings: {err}")),
    })?;

    audit::record(
        &state.db,
        "settings_update",
        &ctx.username,
        Some(format!(
            "autostart_gameserver={}",
            updated.server.autostart_gameserver
        )),
    )
    .await;

    tracing::info!(
        autostart_gameserver = updated.server.autostart_gameserver,
        "settings updated"
    );
    Ok(Json(SettingsDto::from(&updated)))
}
