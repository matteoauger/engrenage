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

    let mut parts = line.splitn(3, |byte| *byte == b' ');
    let (Some(date), Some(time), Some(message)) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    is_timestamp_prefix(date, time) && is_readiness_message_prefix(message)
}

fn is_readiness_message_prefix(message: &[u8]) -> bool {
    message.starts_with(READY_MARKER)
        || message
            .strip_prefix(SERVER_EVENT_PREFIX)
            .is_some_and(|text| text.starts_with(READY_MARKER))
}

fn is_timestamp_prefix(date: &[u8], time: &[u8]) -> bool {
    let mut date_parts = date.split(|byte| *byte == b'.');
    let valid_date = [1..=2, 1..=2, 4..=4].into_iter().all(|length| {
        date_parts
            .next()
            .is_some_and(|part| length.contains(&part.len()) && part.iter().all(u8::is_ascii_digit))
    }) && date_parts.next().is_none();
    valid_date
        && time.len() == 8
        && time[0..2].iter().all(u8::is_ascii_digit)
        && time[2] == b':'
        && time[3..5].iter().all(u8::is_ascii_digit)
        && time[5] == b':'
        && time[6..8].iter().all(u8::is_ascii_digit)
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

    #[test]
    fn readiness_matcher_accepts_variable_width_dates_across_chunks() {
        for date in ["7.3.2025", "07.3.2025", "7.03.2025", "07.03.2025"] {
            let line = format!(
                "{date} 19:53:34 [Server Event] Dedicated Server now running on Port 42420\n"
            );
            let mut matcher = ReadinessMatcher::default();
            assert!(!matcher.push(&line.as_bytes()[..8]));
            assert!(matcher.push(&line.as_bytes()[8..]), "{date}");
        }
    }

    #[test]
    fn readiness_matcher_rejects_malformed_timestamp_prefixes() {
        for timestamp in ["x.3.2025 19:53:34", "777.3.2025 19:53:34", "7.3.2025 nope"] {
            let line = format!("{timestamp} [Server Event] Dedicated Server now running on Port\n");
            assert!(!ReadinessMatcher::contains(line.as_bytes()));
        }
    }
}
