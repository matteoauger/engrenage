//! Player roster and whitelist-management endpoints.

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use bridge::presence::PresenceSnapshot;
use gameserver::{
    ServerStatus,
    players::{ListStatus, OnlineStatus, PlayerCommand, PlayerInfo},
};
use serde::{Deserialize, Serialize};

use crate::error::{AppError, ErrorCode};
use crate::state::AppState;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayersResponse {
    players: Vec<PlayerInfo>,
    whitelist_enabled: Option<bool>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddWhitelistPlayer {
    player_name: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SetWhitelistMode {
    enabled: bool,
}

#[derive(Debug, Serialize)]
pub struct WhitelistCommandAccepted {
    accepted: bool,
}

/// `GET /api/players` — merge known players with whitelist and ban records.
pub async fn list(State(state): State<AppState>) -> Result<Json<PlayersResponse>, AppError> {
    let mut snapshot = state.services.server.player_snapshot().await?;
    let whitelist_enabled = state.services.server.whitelist_enabled().await;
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

    Ok(Json(PlayersResponse {
        players: snapshot.players,
        whitelist_enabled,
    }))
}

/// `POST /api/players/whitelist` — send a typed add command to the server.
pub async fn add_whitelist_player(
    State(state): State<AppState>,
    Json(request): Json<AddWhitelistPlayer>,
) -> Result<(StatusCode, Json<WhitelistCommandAccepted>), AppError> {
    let requested_name = request.player_name.trim();
    if requested_name.is_empty() || requested_name.chars().any(char::is_control) {
        return Err(AppError::BadRequest(
            ErrorCode::BadRequest,
            "invalid player name".to_owned(),
        ));
    }

    let snapshot = state.services.server.player_snapshot().await?;
    if snapshot.players.iter().any(|player| {
        player.whitelist_status == ListStatus::Listed && player_matches_name(player, requested_name)
    }) {
        return Err(AppError::Conflict(
            ErrorCode::Conflict,
            "player is already whitelisted".to_owned(),
        ));
    }

    let matching_player = snapshot
        .players
        .iter()
        .find(|player| player_matches_name(player, requested_name));

    let player_name = matching_player
        .and_then(|player| player.name.as_deref())
        .or_else(|| {
            matching_player.and_then(|player| {
                player
                    .whitelist_entry
                    .as_ref()
                    .and_then(|entry| entry.player_name.as_deref())
            })
        })
        .unwrap_or(requested_name)
        .to_owned();

    state
        .services
        .server
        .dispatch_player_command(PlayerCommand::WhitelistAdd { player_name })
        .await
        .map_err(AppError::from)?;

    Ok(accepted_command())
}

/// `DELETE /api/players/whitelist/{player_id}` — remove a listed player.
pub async fn remove_whitelist_player(
    State(state): State<AppState>,
    Path(player_id): Path<String>,
) -> Result<(StatusCode, Json<WhitelistCommandAccepted>), AppError> {
    let snapshot = state.services.server.player_snapshot().await?;
    let Some(player) = snapshot
        .players
        .iter()
        .find(|player| player.player_id == player_id)
    else {
        return Err(AppError::NotFound("player was not found".to_owned()));
    };
    if player.whitelist_status != ListStatus::Listed {
        return Err(AppError::Conflict(
            ErrorCode::Conflict,
            "player is not whitelisted".to_owned(),
        ));
    }

    let player_name = player
        .name
        .as_deref()
        .or_else(|| {
            player
                .whitelist_entry
                .as_ref()
                .and_then(|entry| entry.player_name.as_deref())
        })
        .ok_or_else(|| {
            AppError::Unavailable(
                ErrorCode::PlayerDataUnavailable,
                "player name is unavailable".to_owned(),
            )
        })?;

    state
        .services
        .server
        .dispatch_player_command(PlayerCommand::WhitelistRemove {
            player_name: player_name.to_owned(),
        })
        .await
        .map_err(AppError::from)?;

    Ok(accepted_command())
}

/// `PUT /api/players/whitelist/mode` — enable or disable enforcement.
pub async fn set_whitelist_mode(
    State(state): State<AppState>,
    Json(request): Json<SetWhitelistMode>,
) -> Result<(StatusCode, Json<WhitelistCommandAccepted>), AppError> {
    state
        .services
        .server
        .dispatch_player_command(PlayerCommand::WhitelistEnabled {
            enabled: request.enabled,
        })
        .await
        .map_err(AppError::from)?;

    Ok(accepted_command())
}

fn accepted_command() -> (StatusCode, Json<WhitelistCommandAccepted>) {
    (
        StatusCode::ACCEPTED,
        Json(WhitelistCommandAccepted { accepted: true }),
    )
}

fn player_matches_name(player: &PlayerInfo, name: &str) -> bool {
    player
        .name
        .as_deref()
        .is_some_and(|known| known.eq_ignore_ascii_case(name))
        || player
            .whitelist_entry
            .as_ref()
            .and_then(|entry| entry.player_name.as_deref())
            .is_some_and(|known| known.eq_ignore_ascii_case(name))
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
