//! `/api/server/ws/status` — the live server status stream: the only way
//! clients learn server status (the HTTP status route was removed).
//!
//! The connection is authenticated at upgrade time by the API middleware;
//! after the upgrade nothing user-attributed happens, so the handler does
//! not consume the session context. The status channel never touches the
//! session slot: the status bridge is a boot-level singleton.
//!
//! Payload: supervisor state fields arrive via the status bridge's
//! broadcasts; the assignment/autostart extras are manager-level facts
//! that can change *without* a state transition (an assignment switch, an
//! autostart outcome recorded after its final broadcast), so a slow
//! convergence ticker re-sends the enriched snapshot when anything on the
//! wire differs from what was last sent.

use std::time::Duration;

use axum::{
    extract::{State, WebSocketUpgrade},
    response::Response,
};
use futures_util::StreamExt;
use tokio::sync::broadcast;

use bridge::protocol::{AutostartState, StatusMessage};
use gameserver::process::ServerStatus;

use crate::lifecycle::server_manager::AutostartOutcome;
use crate::lifecycle::server_state;
use crate::routes::ws::common::send_text;
use crate::state::AppState;

/// `GET /api/server/ws/status` — WebSocket upgrade for the status stream.
pub async fn handler(State(state): State<AppState>, ws: WebSocketUpgrade) -> Response {
    ws.on_upgrade(move |socket| status_socket(state, socket))
}

/// Extras refresh cadence: assignments and autostart outcomes that did not
/// ride a state broadcast converge within this interval.
const EXTRAS_TICK: Duration = Duration::from_secs(1);

async fn status_socket(state: AppState, socket: axum::extract::ws::WebSocket) {
    tracing::debug!("ws/status: client connected");

    let (mut sender, mut receiver) = socket.split();

    // The initial snapshot comes from the manager (authoritative), not a
    // broadcast replay: a fresh connection must see the true current
    // state even if a transition was broadcast moments before it
    // subscribed.
    let snapshot = enriched_status(&state).await;
    let mut last_sent = Some(snapshot.clone());
    if send_text(&mut sender, &snapshot).await.is_err() {
        tracing::debug!("ws/status: initial snapshot send failed");
        return;
    }

    let mut rx = state.services.status_bridge.subscribe();
    // The interval's first tick fires immediately; it only re-sends on a
    // real difference, and the snapshot was just sent, so nothing
    // duplicates.
    let mut extras_tick = tokio::time::interval(EXTRAS_TICK);
    loop {
        tokio::select! {
            _ = extras_tick.tick() => {
                let message = enriched_status(&state).await;
                if last_sent.as_ref() != Some(&message) {
                    if send_text(&mut sender, &message).await.is_err() {
                        tracing::debug!("ws/status: send failed, closing");
                        break;
                    }
                    last_sent = Some(message);
                }
            }
            outgoing = rx.recv() => {
                match outgoing {
                    Ok(message) => {
                        let message = enrich_broadcast(message, &state).await;
                        if send_text(&mut sender, &message).await.is_err() {
                            tracing::debug!("ws/status: send failed, closing");
                            break;
                        }
                        last_sent = Some(message);
                    }
                    // Terminal: the client reconnects and takes a fresh
                    // WS snapshot as its bootstrap.
                    Err(broadcast::error::RecvError::Lagged(skipped)) => {
                        tracing::warn!("ws/status: lagged by {skipped} broadcasts, closing");
                        break;
                    }
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
            incoming = receiver.next() => {
                match incoming {
                    // The client only ever closes this socket; nothing else
                    // is expected from it.
                    None | Some(Ok(axum::extract::ws::Message::Close(_))) => {
                        tracing::debug!("ws/status: client disconnected");
                        break;
                    }
                    Some(Err(err)) => {
                        tracing::debug!("ws/status: receive error: {err}");
                        break;
                    }
                    Some(Ok(_)) => {}
                }
            }
        }
    }
}

/// The full status snapshot: supervisor state from the manager plus the
/// assignment/autostart extras.
async fn enriched_status(state: &AppState) -> StatusMessage {
    let status = state
        .services
        .server
        .status()
        .unwrap_or(ServerStatus::Unknown);
    enrich_broadcast(StatusMessage::from(&status), state).await
}

/// Fill the assignment/autostart extras of a supervisor-level message.
/// The broadcast channel only ever carries plain supervisor conversions
/// (`From<&ServerStatus>`), so overwriting the extras here is always a
/// fill, never a clobber of meaningful values.
async fn enrich_broadcast(mut message: StatusMessage, state: &AppState) -> StatusMessage {
    // `StatusMessage` has a single variant, so this destructure is
    // irrefutable.
    let StatusMessage::Status {
        assigned_version,
        autostart,
        autostart_message,
        ..
    } = &mut message;

    // An unreadable assignment reads as unassigned rather than failing
    // the stream: the next tick retries, and the state fields stay live.
    *assigned_version = server_state::assigned_version(state).await.unwrap_or(None);

    let outcome = state.services.server.autostart_outcome();
    (*autostart, *autostart_message) = match outcome.as_ref() {
        Some(AutostartOutcome::Started) => (Some(AutostartState::Started), None),
        Some(AutostartOutcome::SkippedNoVersion) => (Some(AutostartState::SkippedNoVersion), None),
        Some(AutostartOutcome::Failed { message }) => {
            (Some(AutostartState::Failed), Some(message.clone()))
        }
        None => (Some(AutostartState::NotAttempted), None),
    };
    message
}
