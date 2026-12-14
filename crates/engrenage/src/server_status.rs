//! Adapt lifecycle status values to the WebSocket protocol.

use bridge::protocol::{AutostartState, ServerState, StatusMessage};
use gameserver::{AutostartOutcome, ServerStatus};

/// Convert a gameserver status into an un-enriched protocol snapshot.
pub fn to_message(status: &ServerStatus) -> StatusMessage {
    let (state, pid, uptime_ms, detail, startup_warning) = match status {
        ServerStatus::Stopped => (ServerState::Stopped, None, None, None, None),
        ServerStatus::Starting { warning } => {
            (ServerState::Starting, None, None, None, Some(*warning))
        }
        ServerStatus::Running { pid, uptime } => (
            ServerState::Running,
            Some(*pid),
            uptime.map(|duration| duration.as_millis() as u64),
            None,
            None,
        ),
        ServerStatus::Stopping => (ServerState::Stopping, None, None, None, None),
        ServerStatus::Failed { message } => {
            (ServerState::Failed, None, None, Some(message.clone()), None)
        }
        ServerStatus::Unknown => (ServerState::Unknown, None, None, None, None),
    };

    StatusMessage::Status {
        state,
        pid,
        uptime_ms,
        detail,
        startup_warning,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delayed_starting_status_carries_the_readiness_warning() {
        assert_eq!(
            to_message(&ServerStatus::Starting { warning: true }),
            StatusMessage::Status {
                state: ServerState::Starting,
                pid: None,
                uptime_ms: None,
                detail: None,
                startup_warning: Some(true),
                assigned_version: None,
                autostart: None,
                autostart_message: None,
            }
        );
    }
}
