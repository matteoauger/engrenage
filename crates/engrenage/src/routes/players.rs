//! Player roster and whitelist-management endpoints.

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use bridge::presence::PresenceSnapshot;
use gameserver::{
    ServerStatus,
    players::{
        BanDuration, BanUnit, ListStatus, OnlineStatus, PlayerCommand, PlayerInfo, PlayerSnapshot,
    },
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

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KickPlayerRequest {
    reason: Option<String>,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BanPreset {
    OneHour,
    OneDay,
    SevenDays,
    ThirtyDays,
    Permanent,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BanPlayerRequest {
    preset: BanPreset,
    reason: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SetPlayerRole {
    role_code: String,
}

const PLAYER_ROLE_CODES: [&str; 9] = [
    "uvisitor",
    "crvisitor",
    "limitedsuplayer",
    "limitedcrplayer",
    "suplayer",
    "crplayer",
    "sumod",
    "crmod",
    "admin",
];

#[derive(Debug, Serialize)]
pub struct PlayerCommandAccepted {
    accepted: bool,
}

/// `GET /api/players` — merge known players with whitelist and ban records.
pub async fn list(State(state): State<AppState>) -> Result<Json<PlayersResponse>, AppError> {
    let snapshot = player_snapshot_with_presence(&state).await?;
    let whitelist_enabled = state.services.server.whitelist_enabled().await;

    Ok(Json(PlayersResponse {
        players: snapshot.players,
        whitelist_enabled,
    }))
}

/// `PUT /api/players/{player_id}/role` — assign a supported server role.
pub async fn set_player_role(
    State(state): State<AppState>,
    Path(player_id): Path<String>,
    Json(request): Json<SetPlayerRole>,
) -> Result<(StatusCode, Json<PlayerCommandAccepted>), AppError> {
    let role_code = supported_player_role(&request.role_code)?;
    let snapshot = state.services.server.player_snapshot().await?;
    let player = player_by_id(&snapshot, &player_id)?;
    if player
        .role_code
        .as_deref()
        .is_some_and(|current| current.trim().eq_ignore_ascii_case(role_code))
    {
        return Err(AppError::Conflict(
            ErrorCode::Conflict,
            "player already has this role".to_owned(),
        ));
    }

    let player_name = command_player_name(player)?.to_owned();
    state
        .services
        .server
        .dispatch_player_command(PlayerCommand::SetRole {
            player_name,
            role_code: role_code.to_owned(),
        })
        .await
        .map_err(AppError::from)?;

    Ok(accepted_command())
}

/// `POST /api/players/{player_id}/kick` — kick an online player.
pub async fn kick_player(
    State(state): State<AppState>,
    Path(player_id): Path<String>,
    Json(request): Json<KickPlayerRequest>,
) -> Result<(StatusCode, Json<PlayerCommandAccepted>), AppError> {
    let snapshot = player_snapshot_with_presence(&state).await?;
    let player = player_by_id(&snapshot, &player_id)?;
    if player.online_status != OnlineStatus::Online {
        return Err(AppError::Conflict(
            ErrorCode::Conflict,
            "player is not online".to_owned(),
        ));
    }

    state
        .services
        .server
        .dispatch_player_command(PlayerCommand::Kick {
            player_name: command_player_name(player)?.to_owned(),
            reason: request.reason,
        })
        .await
        .map_err(AppError::from)?;

    Ok(accepted_command())
}

/// `POST /api/players/{player_id}/ban` — apply a timed or permanent ban.
pub async fn ban_player(
    State(state): State<AppState>,
    Path(player_id): Path<String>,
    Json(request): Json<BanPlayerRequest>,
) -> Result<(StatusCode, Json<PlayerCommandAccepted>), AppError> {
    let snapshot = state.services.server.player_snapshot().await?;
    let player = player_by_id(&snapshot, &player_id)?;
    if player.ban_status == ListStatus::Listed {
        return Err(AppError::Conflict(
            ErrorCode::Conflict,
            "player already has a ban record".to_owned(),
        ));
    }

    let player_name = command_player_name(player)?.to_owned();
    let command = match request.preset {
        BanPreset::Permanent => {
            if request
                .reason
                .as_deref()
                .is_some_and(|reason| !reason.trim().is_empty())
            {
                return Err(AppError::BadRequest(
                    ErrorCode::BadRequest,
                    "permanent bans do not support a reason".to_owned(),
                ));
            }
            PlayerCommand::PermanentBan { player_name }
        }
        BanPreset::OneHour => PlayerCommand::TimedBan {
            player_name,
            duration: BanDuration::new(1, BanUnit::Hour).map_err(AppError::from)?,
            reason: required_ban_reason(request.reason)?,
        },
        BanPreset::OneDay => PlayerCommand::TimedBan {
            player_name,
            duration: BanDuration::new(1, BanUnit::Day).map_err(AppError::from)?,
            reason: required_ban_reason(request.reason)?,
        },
        BanPreset::SevenDays => PlayerCommand::TimedBan {
            player_name,
            duration: BanDuration::new(7, BanUnit::Day).map_err(AppError::from)?,
            reason: required_ban_reason(request.reason)?,
        },
        BanPreset::ThirtyDays => PlayerCommand::TimedBan {
            player_name,
            duration: BanDuration::new(30, BanUnit::Day).map_err(AppError::from)?,
            reason: required_ban_reason(request.reason)?,
        },
    };

    state
        .services
        .server
        .dispatch_player_command(command)
        .await
        .map_err(AppError::from)?;

    Ok(accepted_command())
}

/// `DELETE /api/players/{player_id}/ban` — remove any recorded ban.
pub async fn unban_player(
    State(state): State<AppState>,
    Path(player_id): Path<String>,
) -> Result<(StatusCode, Json<PlayerCommandAccepted>), AppError> {
    let snapshot = state.services.server.player_snapshot().await?;
    let player = player_by_id(&snapshot, &player_id)?;
    if player.ban_status != ListStatus::Listed {
        return Err(AppError::Conflict(
            ErrorCode::Conflict,
            "player has no ban record".to_owned(),
        ));
    }

    state
        .services
        .server
        .dispatch_player_command(PlayerCommand::Unban {
            player_name: command_player_name(player)?.to_owned(),
        })
        .await
        .map_err(AppError::from)?;

    Ok(accepted_command())
}

/// `POST /api/players/whitelist` — send a typed add command to the server.
pub async fn add_whitelist_player(
    State(state): State<AppState>,
    Json(request): Json<AddWhitelistPlayer>,
) -> Result<(StatusCode, Json<PlayerCommandAccepted>), AppError> {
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
) -> Result<(StatusCode, Json<PlayerCommandAccepted>), AppError> {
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
) -> Result<(StatusCode, Json<PlayerCommandAccepted>), AppError> {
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

fn accepted_command() -> (StatusCode, Json<PlayerCommandAccepted>) {
    (
        StatusCode::ACCEPTED,
        Json(PlayerCommandAccepted { accepted: true }),
    )
}

async fn player_snapshot_with_presence(state: &AppState) -> Result<PlayerSnapshot, AppError> {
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
    Ok(snapshot)
}

fn player_by_id<'a>(
    snapshot: &'a PlayerSnapshot,
    player_id: &str,
) -> Result<&'a PlayerInfo, AppError> {
    snapshot
        .players
        .iter()
        .find(|player| player.player_id == player_id)
        .ok_or_else(|| AppError::NotFound("player was not found".to_owned()))
}

fn command_player_name(player: &PlayerInfo) -> Result<&str, AppError> {
    player
        .name
        .as_deref()
        .or_else(|| {
            player
                .whitelist_entry
                .as_ref()
                .and_then(|entry| entry.player_name.as_deref())
        })
        .or_else(|| {
            player
                .ban_entry
                .as_ref()
                .and_then(|entry| entry.player_name.as_deref())
        })
        .filter(|name| !name.trim().is_empty())
        .ok_or_else(|| {
            AppError::Unavailable(
                ErrorCode::PlayerDataUnavailable,
                "player name is unavailable".to_owned(),
            )
        })
}

fn required_ban_reason(reason: Option<String>) -> Result<String, AppError> {
    reason
        .map(|reason| reason.trim().to_owned())
        .filter(|reason| !reason.is_empty())
        .ok_or_else(|| {
            AppError::BadRequest(
                ErrorCode::BadRequest,
                "a reason is required for timed bans".to_owned(),
            )
        })
}

fn supported_player_role(role_code: &str) -> Result<&'static str, AppError> {
    PLAYER_ROLE_CODES
        .iter()
        .copied()
        .find(|candidate| candidate.eq_ignore_ascii_case(role_code.trim()))
        .ok_or_else(|| {
            AppError::BadRequest(ErrorCode::BadRequest, "unsupported player role".to_owned())
        })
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
        ServerStatus::Starting { .. } | ServerStatus::Stopping | ServerStatus::Unknown => None,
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
