//! `/api/server/ws/console` — the interactive server console over
//! WebSocket: history replay, live output and verbatim stdin input.
//!
//! Like the status endpoint, auth happened at upgrade time; nothing
//! user-attributed happens per message (commands are logged, not audited —
//! raw stdin text is not an API action).

use std::sync::Arc;

use axum::{
    extract::{State, WebSocketUpgrade},
    response::Response,
};
use futures_util::StreamExt;
use tokio::sync::broadcast;

use bridge::protocol::{ConsoleInput, ConsoleMessage, SessionState};
use bridge::session::Session;

use crate::routes::ws::common::{WsSink, chunk_text, send_text};
use crate::state::AppState;

/// Console input frames larger than this are rejected with an `Error`
/// frame (the connection stays open): a bound on the abuse surface of the
/// verbatim stdin passthrough.
const MAX_CONSOLE_INPUT: usize = 4096;

/// History replay chunk size, in bytes (~64 KiB).
const HISTORY_CHUNK: usize = 64 * 1024;

/// `GET /api/server/ws/console` — WebSocket upgrade for the console.
pub async fn handler(State(state): State<AppState>, ws: WebSocketUpgrade) -> Response {
    ws.on_upgrade(move |socket| console_socket(state, socket))
}

/// The session a client is currently attached to, plus its live output
/// receiver. Resubscribed on every session swap.
type Attached = Option<(Arc<Session>, broadcast::Receiver<ConsoleMessage>)>;

async fn console_socket(state: AppState, socket: axum::extract::ws::WebSocket) {
    let (mut sender, mut receiver) = socket.split();

    let mut session_rx = state.services.session.subscribe();
    // Attach to whatever session exists at connect time (possibly none —
    // the client then learns the session is stopped and waits for the
    // next start). The watch borrow must end before any await, so the
    // snapshot is cloned out first.
    let initial = session_rx.borrow().clone();
    let mut current: Attached = None;
    let announced = match initial {
        Some(session) => attach(&mut sender, Some(session), &mut current).await,
        None => {
            send_text(
                &mut sender,
                &ConsoleMessage::Session {
                    state: SessionState::Stopped,
                    started_at: None,
                },
            )
            .await
        }
    };
    if announced.is_err() {
        tracing::debug!("ws/console: initial attach failed, closing");
        return;
    }

    loop {
        tokio::select! {
            incoming = receiver.next() => {
                match incoming {
                    Some(Ok(axum::extract::ws::Message::Text(text))) => {
                        handle_input(&state, &mut sender, text.as_str()).await;
                    }
                    Some(Ok(axum::extract::ws::Message::Close(_))) | None => {
                        tracing::debug!("ws/console: client disconnected");
                        break;
                    }
                    Some(Err(err)) => {
                        tracing::debug!("ws/console: receive error: {err}");
                        break;
                    }
                    Some(Ok(_)) => {}
                }
            }

            outgoing = next_console(&mut current) => {
                match outgoing {
                    Ok(message) => {
                        if send_text(&mut sender, &message).await.is_err() {
                            tracing::debug!("ws/console: send failed, closing");
                            break;
                        }
                    }
                    // Terminal: the client reconnects and replays history.
                    Err(broadcast::error::RecvError::Lagged(skipped)) => {
                        tracing::warn!("ws/console: lagged by {skipped} chunks, closing");
                        break;
                    }
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }

            _ = session_rx.changed() => {
                let latest = session_rx.borrow().clone();
                let unchanged = match (&current, &latest) {
                    (None, None) => true,
                    (Some((existing, _)), Some(new)) => Arc::ptr_eq(existing, new),
                    _ => false,
                };
                if unchanged {
                    continue;
                }
                // Session end → announce `Stopped`; session start/swap →
                // announce `Started` and replay the fresh history. The
                // terminal is cleared client-side on the next `Started`.
                if detach(&mut sender, &mut current).await.is_err()
                    || attach(&mut sender, latest, &mut current).await.is_err()
                {
                    tracing::debug!("ws/console: session notification send failed, closing");
                    break;
                }
            }
        }
    }
}

/// Announce the new session (if any) and replay its history: `Started`
/// with the session start time, ordered `History` chunks, then the empty
/// terminator marking the end of the replay. The live receiver is
/// subscribed *before* the snapshot so frames emitted while the history is
/// being replayed are buffered in the channel instead of lost.
async fn attach(
    sender: &mut WsSink,
    latest: Option<Arc<Session>>,
    current: &mut Attached,
) -> Result<(), axum::Error> {
    let Some(session) = latest else {
        return Ok(());
    };

    let console_rx = session.console().subscribe();
    let started_at = session
        .started_at()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .map(|since| since.as_millis() as u64);
    send_text(
        sender,
        &ConsoleMessage::Session {
            state: SessionState::Started,
            started_at,
        },
    )
    .await?;

    let history = session.console().history_snapshot();
    let text = String::from_utf8_lossy(&history);
    for chunk in chunk_text(&text, HISTORY_CHUNK) {
        send_text(
            sender,
            &ConsoleMessage::History {
                data: chunk.to_owned(),
            },
        )
        .await?;
    }
    send_text(
        sender,
        &ConsoleMessage::History {
            data: String::new(),
        },
    )
    .await?;

    *current = Some((session, console_rx));
    Ok(())
}

/// Announce the end of the current session (if any).
async fn detach(sender: &mut WsSink, current: &mut Attached) -> Result<(), axum::Error> {
    if current.is_some() {
        *current = None;
        send_text(
            sender,
            &ConsoleMessage::Session {
                state: SessionState::Stopped,
                started_at: None,
            },
        )
        .await?;
    }
    Ok(())
}

/// The next live console message of the current session; never resolves
/// while no session is attached.
async fn next_console(
    current: &mut Attached,
) -> Result<ConsoleMessage, broadcast::error::RecvError> {
    match current {
        Some((_, rx)) => rx.recv().await,
        None => std::future::pending().await,
    }
}

/// Handle one client frame: parse it as console input, validate the size
/// bound, and forward it verbatim to the server's stdin. Frame problems
/// are reported as `Error` frames and keep the connection open — only
/// socket failures are terminal (handled by the main loop).
async fn handle_input(state: &AppState, sender: &mut WsSink, text: &str) {
    let input = match serde_json::from_str::<ConsoleInput>(text) {
        Ok(input) => input,
        Err(err) => {
            report(sender, format!("malformed input frame: {err}")).await;
            return;
        }
    };

    let ConsoleInput::Input { data } = input;
    if data.len() > MAX_CONSOLE_INPUT {
        report(
            sender,
            format!("input too large (limit {MAX_CONSOLE_INPUT} bytes)"),
        )
        .await;
        return;
    }

    log_command(&data);

    if let Err(err) = state.services.server.console_write(&data).await {
        report(sender, err.to_string()).await;
    }
}

/// Send an `Error` frame; a failure to even send it means the socket is
/// dying and the main loop will observe it on its next select pass.
async fn report(sender: &mut WsSink, message: String) {
    let _ = send_text(sender, &ConsoleMessage::Error { message }).await;
}

/// Console commands are logged, not audited: raw stdin text is not an API
/// action. `/stop` gets a warning because it stops the game server. The
/// trailing newline the client sends as line framing is not part of the
/// command.
fn log_command(command: &str) {
    if command.trim_end_matches(['\n', '\r']) == "/stop" {
        tracing::warn!("ws/console: forwarding /stop to the server");
        return;
    }
    let truncated: String = command.chars().take(120).collect();
    tracing::debug!(command = %truncated, "ws/console: forwarding input");
}
