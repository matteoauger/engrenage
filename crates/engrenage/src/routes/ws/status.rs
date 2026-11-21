//! `/api/server/ws/status` — live server status over WebSocket.
//!
//! The connection is authenticated at upgrade time by the API middleware;
//! after the upgrade nothing user-attributed happens, so the handler does
//! not consume the session context. The status channel never touches the
//! session slot: the status bridge is a boot-level singleton.

use axum::{
    extract::{State, WebSocketUpgrade},
    response::Response,
};
use futures_util::StreamExt;
use tokio::sync::broadcast;

use bridge::protocol::StatusMessage;
use gameserver::process::ServerStatus;

use crate::routes::ws::common::send_text;
use crate::state::AppState;

/// `GET /api/server/ws/status` — WebSocket upgrade for the status stream.
pub async fn handler(State(state): State<AppState>, ws: WebSocketUpgrade) -> Response {
    ws.on_upgrade(move |socket| status_socket(state, socket))
}

async fn status_socket(state: AppState, socket: axum::extract::ws::WebSocket) {
    tracing::debug!("ws/status: client connected");

    let (mut sender, mut receiver) = socket.split();

    // The initial snapshot comes from the manager (authoritative), not a
    // broadcast replay: a fresh connection must see the true current state
    // even if a transition was broadcast moments before it subscribed.
    let snapshot = match state.services.server.status() {
        Ok(status) => StatusMessage::from(&status),
        Err(_) => StatusMessage::from(&ServerStatus::Unknown),
    };
    if send_text(&mut sender, &snapshot).await.is_err() {
        tracing::debug!("ws/status: initial snapshot send failed");
        return;
    }

    let mut rx = state.services.status_bridge.subscribe();
    loop {
        tokio::select! {
            outgoing = rx.recv() => {
                match outgoing {
                    Ok(message) => {
                        if send_text(&mut sender, &message).await.is_err() {
                            tracing::debug!("ws/status: send failed, closing");
                            break;
                        }
                    }
                    // Terminal: the client reconnects and re-reads the
                    // HTTP status as its bootstrap snapshot.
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
