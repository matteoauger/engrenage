//! WebSocket-session integration around gameserver lifecycle operations.

pub mod autostart;
pub mod error;

use std::sync::Arc;

use bridge::protocol::ConsoleMessage;
use bridge::session::Session;
use gameserver::lifecycle::error::ManagerError;

use crate::state::AppState;

const READY_MARKER: &[u8] = b"Dedicated Server now running on Port";
const SERVER_EVENT_PREFIX: &[u8] = b"[Server Event] ";
const MAX_READINESS_LINE: usize = 1024;

/// Start the assigned version, then publish a fresh console session.
pub async fn start_and_seed(state: &AppState) -> Result<(), ManagerError> {
    state.services.server.start().await?;
    seed_session(state);
    Ok(())
}

/// Stop the server and clear only the session that was active before the stop.
pub async fn stop_and_clear(state: &AppState) -> Result<(), ManagerError> {
    let current = state.services.session.current();
    state.services.server.stop().await?;
    if let Some(current) = current {
        state.services.session.clear_if_current(&current);
    }
    Ok(())
}

/// Restart the server and publish a fresh console session.
pub async fn restart_and_seed(state: &AppState) -> Result<(), ManagerError> {
    state.services.server.restart().await?;
    seed_session(state);
    Ok(())
}

pub(crate) fn seed_session(state: &AppState) {
    match Session::spawn(state.services.server.console_log_path()) {
        Ok(session) => {
            let session = Arc::new(session);
            state.services.session.set(Some(Arc::clone(&session)));
            spawn_readiness_watcher(state, session, state.services.server.readiness_generation());
        }
        Err(err) => tracing::warn!("console session could not start: {err}"),
    }
}

/// Observe only the current console session for this process generation.
/// The console bridge remains server-agnostic; this application adapter
/// recognizes Vintage Story's readiness message and updates lifecycle status.
fn spawn_readiness_watcher(state: &AppState, session: Arc<Session>, generation: u64) {
    let mut output_rx = session.console().subscribe();
    let mut session_rx = state.services.session.subscribe();
    let server = Arc::clone(&state.services.server);
    let mut matcher = ReadinessMatcher::default();

    if matcher.push(session.console().history_snapshot().as_slice()) {
        if server.mark_ready(generation) {
            tracing::info!("Vintage Story readiness marker found in console history");
        }
        return;
    }

    tokio::spawn(async move {
        loop {
            tokio::select! {
                changed = session_rx.changed() => {
                    if changed.is_err() {
                        break;
                    }
                    let current = session_rx.borrow().clone();
                    if !current
                        .as_ref()
                        .is_some_and(|latest| Arc::ptr_eq(latest, &session))
                    {
                        break;
                    }
                }
                output = output_rx.recv() => {
                    match output {
                        Ok(ConsoleMessage::Output { data, .. }) => {
                            if matcher.push(data.as_bytes()) {
                                if server.mark_ready(generation) {
                                    tracing::info!("Vintage Story readiness marker observed");
                                }
                                break;
                            }
                        }
                        Ok(_) => {}
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                            if ReadinessMatcher::contains(&session.console().history_snapshot()) {
                                if server.mark_ready(generation) {
                                    tracing::info!("Vintage Story readiness marker recovered from console history");
                                }
                                break;
                            }
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                    }
                }
            }
        }
    });
}

#[derive(Default)]
struct ReadinessMatcher {
    pending: Vec<u8>,
    discarding_line: bool,
}

impl ReadinessMatcher {
    fn push(&mut self, bytes: &[u8]) -> bool {
        for byte in bytes {
            if *byte == b'\n' {
                self.pending.clear();
                self.discarding_line = false;
                continue;
            }
            if self.discarding_line {
                continue;
            }

            self.pending.push(*byte);
            if is_readiness_line_prefix(&self.pending) {
                return true;
            }
            if self.pending.len() > MAX_READINESS_LINE {
                self.pending.clear();
                self.discarding_line = true;
            }
        }
        false
    }

    fn contains(bytes: &[u8]) -> bool {
        Self::default().push(bytes)
    }
}

fn is_readiness_line_prefix(line: &[u8]) -> bool {
    if is_readiness_message_prefix(line) {
        return true;
    }

    const TIMESTAMP_PREFIX_LEN: usize = 20;
    let Some((timestamp, message)) = line.split_at_checked(TIMESTAMP_PREFIX_LEN) else {
        return false;
    };
    is_timestamp_prefix(timestamp) && is_readiness_message_prefix(message)
}

fn is_readiness_message_prefix(message: &[u8]) -> bool {
    message.starts_with(READY_MARKER)
        || message
            .strip_prefix(SERVER_EVENT_PREFIX)
            .is_some_and(|text| text.starts_with(READY_MARKER))
}

fn is_timestamp_prefix(timestamp: &[u8]) -> bool {
    timestamp.len() == 20
        && timestamp[0..2].iter().all(u8::is_ascii_digit)
        && timestamp[2] == b'.'
        && timestamp[3..5].iter().all(u8::is_ascii_digit)
        && timestamp[5] == b'.'
        && timestamp[6..10].iter().all(u8::is_ascii_digit)
        && timestamp[10] == b' '
        && timestamp[11..13].iter().all(u8::is_ascii_digit)
        && timestamp[13] == b':'
        && timestamp[14..16].iter().all(u8::is_ascii_digit)
        && timestamp[16] == b':'
        && timestamp[17..19].iter().all(u8::is_ascii_digit)
        && timestamp[19] == b' '
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readiness_matcher_should_handle_a_marker_split_across_chunks() {
        let mut matcher = ReadinessMatcher::default();

        assert!(
            !matcher.push(b"14.12.2026 22:17:01 [Server Event] Dedicated Server now running on")
        );
        assert!(matcher.push(b" Port 42420 and all ips\n"));
    }

    #[test]
    fn readiness_matcher_should_ignore_unrelated_output() {
        let mut matcher = ReadinessMatcher::default();

        assert!(!matcher.push(b"Starting server threads\n"));
        assert!(!matcher.push(b"Port 42420 is configured\n"));
        assert!(
            !matcher.push(b"Log says: Dedicated Server now running on Port 42420 and all ips!\n")
        );
    }

    #[test]
    fn readiness_matcher_should_accept_timestamped_marker_lines() {
        let mut matcher = ReadinessMatcher::default();

        assert!(matcher.push(
            b"14.12.2026 08:00:13 [Server Event] Dedicated Server now running on Port 42420 and all ips!\n"
        ));
    }

    #[test]
    fn readiness_matcher_should_accept_fixture_marker_without_a_timestamp() {
        let mut matcher = ReadinessMatcher::default();

        assert!(matcher.push(b"Dedicated Server now running on Port 42420\n"));
    }
}
