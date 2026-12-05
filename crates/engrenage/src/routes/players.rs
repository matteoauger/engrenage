//! `/api/players` read-only player roster endpoint.

use axum::{Json, extract::State};
use bridge::presence::PresenceSnapshot;
use gameserver::{
    ServerStatus,
    players::{OnlineStatus, PlayerInfo, PlayerSnapshot},
};

use crate::error::AppError;
use crate::state::AppState;

/// `GET /api/players` — merge known players with whitelist and ban records.
pub async fn list(State(state): State<AppState>) -> Result<Json<PlayerSnapshot>, AppError> {
    let mut snapshot = state.services.server.player_snapshot().await?;
    let server_status = match state.services.server.status() {
        Ok(status) => status,
        Err(error) => {
            tracing::warn!(error = %error, "could not read server status for player presence");
            ServerStatus::Unknown
        }
    };
    let presence = state
        .services
        .session
        .current()
        .map(|session| session.console().presence_snapshot());

    apply_presence(&mut snapshot.players, &server_status, presence.as_ref());

    Ok(Json(snapshot))
}

fn apply_presence(
    players: &mut [PlayerInfo],
    server_status: &ServerStatus,
    presence: Option<&PresenceSnapshot>,
) {
    let online_status = match server_status {
        ServerStatus::Stopped | ServerStatus::Failed { .. } => Some(OnlineStatus::Offline),
        ServerStatus::Running { .. } => None,
        ServerStatus::Starting | ServerStatus::Stopping | ServerStatus::Unknown => None,
    };

    for player in players {
        player.online_status = if let Some(status) = online_status {
            status
        } else if let Some(presence) = presence.filter(|presence| presence.is_reliable()) {
            if player_matches_presence(player, presence) {
                OnlineStatus::Online
            } else {
                OnlineStatus::Offline
            }
        } else {
            OnlineStatus::Unknown
        };
    }
}

fn player_matches_presence(player: &PlayerInfo, presence: &PresenceSnapshot) -> bool {
    player
        .name
        .as_deref()
        .is_some_and(|name| presence.is_online(name))
        || player
            .whitelist_entry
            .as_ref()
            .and_then(|entry| entry.player_name.as_deref())
            .is_some_and(|name| presence.is_online(name))
        || player
            .ban_entry
            .as_ref()
            .and_then(|entry| entry.player_name.as_deref())
            .is_some_and(|name| presence.is_online(name))
}
