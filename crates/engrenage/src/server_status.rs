//! Adapt lifecycle status values to the WebSocket protocol.

use bridge::protocol::{AutostartState, ServerState, StatusMessage};
use gameserver::{AutostartOutcome, ServerStatus};

/// Convert a gameserver status into an un-enriched protocol snapshot.
pub fn to_message(status: &ServerStatus) -> StatusMessage {
    let (state, pid, uptime_ms, detail) = match status {
        ServerStatus::Stopped => (ServerState::Stopped, None, None, None),
        ServerStatus::Starting => (ServerState::Starting, None, None, None),
        ServerStatus::Running { pid, uptime } => (
            ServerState::Running,
            Some(*pid),
            uptime.map(|duration| duration.as_millis() as u64),
            None,
        ),
        ServerStatus::Stopping => (ServerState::Stopping, None, None, None),
        ServerStatus::Failed { message } => {
            (ServerState::Failed, None, None, Some(message.clone()))
        }
        ServerStatus::Unknown => (ServerState::Unknown, None, None, None),
    };

    StatusMessage::Status {
        state,
        pid,
        uptime_ms,
        detail,
        assigned_version: None,
        autostart: None,
        autostart_message: None,
    }
}

/// Convert the domain autostart outcome into the status-stream vocabulary.
pub fn autostart_outcome(outcome: Option<&AutostartOutcome>) -> (AutostartState, Option<String>) {
    match outcome {
        Some(AutostartOutcome::Started) => (AutostartState::Started, None),
        Some(AutostartOutcome::SkippedNoVersion) => (AutostartState::SkippedNoVersion, None),
        Some(AutostartOutcome::Failed { message }) => {
            (AutostartState::Failed, Some(message.clone()))
        }
        None => (AutostartState::NotAttempted, None),
    }
}
