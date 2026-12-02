//! `/api/players` read-only player roster endpoint.

use axum::{Json, extract::State};

use crate::error::AppError;
use crate::state::AppState;

/// `GET /api/players` — merge known players with whitelist and ban records.
pub async fn list(
    State(state): State<AppState>,
) -> Result<Json<gameserver::players::PlayerSnapshot>, AppError> {
    let snapshot = state.services.server.player_snapshot().await?;
    Ok(Json(snapshot))
}
