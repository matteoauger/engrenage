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

use config::{ConfigError, Edit, LogPalette};
use db::audit;

use crate::auth::session::SessionContext;
use crate::error::{AppError, ErrorCode};
use crate::state::AppState;

/// The dashboard-editable settings. New fields join here (and in the
/// frontend's settings surface); fields that cannot change at runtime
/// (listen_addr, data_dir, …) stay out by design.
///
/// The DTO serves both directions: GET always exposes every field;
/// PATCH treats absent `server_port` and `console_palette` values as
/// "leave unchanged". The port is applied by the server manager at spawn
/// time (always forwarded as `--port`), so a change takes effect on the next
/// start or restart — the frontend offers that restart explicitly.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct SettingsDto {
    pub autostart_gameserver: bool,
    pub console_palette: Option<LogPalette>,
    pub server_port: Option<u16>,
}

impl From<&config::Config> for SettingsDto {
    fn from(config: &config::Config) -> Self {
        Self {
            autostart_gameserver: config.server.autostart_gameserver,
            console_palette: Some(config.console.log_palette),
            server_port: Some(config.server.port),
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
    // Values that cannot fail TOML serialization (bool, u16); the map to
    // Internal is purely defensive.
    let mut edits = vec![edit(
        "server.autostart_gameserver",
        input.autostart_gameserver,
    )?];
    if let Some(port) = input.server_port {
        edits.push(edit("server.port", port)?);
    }
    if let Some(palette) = input.console_palette {
        edits.push(edit("console.log_palette", palette)?);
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

    let mut detail = format!(
        "autostart_gameserver={}",
        updated.server.autostart_gameserver
    );
    if input.server_port.is_some() {
        detail.push_str(&format!(", port={}", updated.server.port));
    }
    if input.console_palette.is_some() {
        detail.push_str(&format!(
            ", console.log_palette={}",
            palette_key(updated.console.log_palette)
        ));
    }

    audit::record(&state.db, "settings_update", &ctx.username, Some(detail)).await;

    tracing::info!(
        autostart_gameserver = updated.server.autostart_gameserver,
        port = updated.server.port,
        console_palette = palette_key(updated.console.log_palette),
        "settings updated"
    );
    Ok(Json(SettingsDto::from(&updated)))
}

fn palette_key(palette: LogPalette) -> &'static str {
    match palette {
        LogPalette::Default => "default",
        LogPalette::Colorblind => "colorblind",
    }
}

/// Build one serializable edit, mapping the (defensive) serialization
/// failure onto an internal error.
fn edit<T: Serialize>(key: &'static str, value: T) -> Result<Edit, AppError> {
    Edit::new(key, value)
        .map_err(|err| AppError::Internal(anyhow::anyhow!("building edit '{key}': {err}")))
}
