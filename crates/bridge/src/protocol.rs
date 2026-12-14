//! WebSocket message protocol shared by the status and console endpoints.
//!
//! These serde types are the cross-language contract: serialized as JSON
//! with a `type` tag and camelCase field names. The bridge only defines and
//! carries them — encoding to JSON text happens one level up in engrenage,
//! which frames the WebSocket messages.

/// The supervisor state of the game server process, as reported on the
/// status channel. Uptime is a separate field, and failure detail goes into
/// `detail`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServerState {
    /// The server is not running.
    Stopped,
    /// The server is starting up.
    Starting,
    /// The server is running.
    Running,
    /// A shutdown has been requested and is in progress.
    Stopping,
    /// The server process failed (see `detail`).
    Failed,
    /// The supervisor state could not be determined.
    Unknown,
}

/// The boot-time autostart outcome, serialized as stable snake_case codes.
/// `not_attempted` covers both "flag off" and "has not run yet". Defined
/// here because the status stream carries it; the engrenage layer maps
/// its manager outcome onto it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AutostartState {
    /// Autostart did not run (flag off) or has not run yet.
    NotAttempted,
    /// Autostart started the server.
    Started,
    /// Autostart skipped: no version was assigned at boot.
    SkippedNoVersion,
    /// Autostart attempted a start and it failed (see
    /// `StatusMessage::Status::autostart_message`).
    Failed,
}

/// A message on the status channel: the current server state, broadcast on
/// every observed state or pid change.
///
/// The assignment/autostart extras are populated by the engrenage status
/// stream (they are manager-level facts, not supervisor facts).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum StatusMessage {
    /// Current server status snapshot.
    Status {
        /// The supervisor state.
        state: ServerState,
        /// Process id, present only while running.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pid: Option<u32>,
        /// Uptime in milliseconds, present only while running. Frozen at
        /// broadcast time: clients tick it locally from the snapshot.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        uptime_ms: Option<u64>,
        /// Technical detail (e.g. the failure message of a failed state).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        detail: Option<String>,
        /// True when the process has exceeded the startup warning threshold
        /// without emitting the application readiness marker.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        startup_warning: Option<bool>,
        /// The currently assigned game version, if any.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        assigned_version: Option<String>,
        /// The boot-time autostart outcome for this manager's lifetime.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        autostart: Option<AutostartState>,
        /// Technical detail, present only when autostart is `failed`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        autostart_message: Option<String>,
    },
}

/// Lifecycle of a console session: opened when a server start places a
/// fresh `Session` in the slot, closed when the session clears.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionState {
    /// A session (log capture) has begun.
    Started,
    /// The session has ended.
    Stopped,
}

/// Which output stream a console chunk came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StreamKind {
    /// Standard output.
    Stdout,
    /// Standard error. Never emitted today: stdout and stderr share one
    /// capture file handle, so attribution is lost at the file layer. Kept
    /// in the protocol for forward compatibility (structured logs later).
    Stderr,
}

/// A message on the console channel, in emission order:
/// `Session` (replayed from state) → ordered `History` chunks terminated by
/// an empty `History { data: "" }` → live `Output` chunks. `State` notices
/// and `Error` reports may interleave with live output.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum ConsoleMessage {
    /// Session lifecycle announcement (the current state at subscribe time,
    /// plus when the session began).
    Session {
        /// Whether a session is currently open.
        state: SessionState,
        /// Epoch milliseconds the session started, if one is open.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        started_at: Option<u64>,
    },
    /// One chunk of the replayed session history, in order. An empty `data`
    /// terminates the replay; the first live `Output` follows it.
    History {
        /// Chunk text (already lossy-decoded UTF-8).
        data: String,
    },
    /// One chunk of live console output.
    Output {
        /// Which stream the chunk belongs to.
        stream: StreamKind,
        /// Chunk text (already lossy-decoded UTF-8).
        data: String,
    },
    /// Session lifecycle transition notice (`started` / `stopped`).
    State {
        /// The new session state.
        state: SessionState,
    },
    /// Bridge-side error report (e.g. history replay failure). The
    /// connection stays usable; live output keeps flowing.
    Error {
        /// Human-readable error text.
        message: String,
    },
}

/// A message from a WebSocket client into the console: one chunk of text to
/// forward to the game server's stdin, exactly as given (the client owns
/// the line framing — line-oriented servers act once the chunk carries its
/// trailing newline).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum ConsoleInput {
    /// Client input to forward verbatim.
    Input {
        /// The input text.
        data: String,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Round-trips a serde value through JSON text.
    fn roundtrip<T>(value: &T) -> T
    where
        T: serde::Serialize + serde::de::DeserializeOwned + PartialEq,
    {
        let json = serde_json::to_string(value).expect("serialization failed");
        serde_json::from_str(&json).expect("deserialization failed")
    }

    /// The status message survives a JSON round-trip unchanged.
    #[test]
    fn status_message_should_roundtrip_each_variant() {
        let message = StatusMessage::Status {
            state: ServerState::Running,
            pid: Some(4242),
            uptime_ms: Some(12_345),
            detail: Some("detail".to_owned()),
            startup_warning: None,
            assigned_version: Some("1.22.7".to_owned()),
            autostart: Some(AutostartState::Started),
            autostart_message: None,
        };
        assert_eq!(roundtrip(&message), message);
    }

    /// The status extras are omitted when unset: a supervisor-only
    /// conversion (no assignment context) serializes without them.
    #[test]
    fn status_message_should_skip_unset_extras() {
        let json = serde_json::to_string(&StatusMessage::Status {
            state: ServerState::Stopped,
            pid: None,
            uptime_ms: None,
            detail: None,
            startup_warning: None,
            assigned_version: None,
            autostart: None,
            autostart_message: None,
        })
        .expect("serialization failed");
        assert_eq!(
            json, r#"{"type":"status","state":"stopped"}"#,
            "extras must not appear on the wire when unset: {json}"
        );
        let parsed: StatusMessage = serde_json::from_str(&json).expect("deserialization failed");
        assert_eq!(
            parsed,
            StatusMessage::Status {
                state: ServerState::Stopped,
                pid: None,
                uptime_ms: None,
                detail: None,
                startup_warning: None,
                assigned_version: None,
                autostart: None,
                autostart_message: None,
            }
        );
    }

    #[test]
    fn status_message_should_roundtrip_startup_warning() {
        let message = StatusMessage::Status {
            state: ServerState::Starting,
            pid: None,
            uptime_ms: None,
            detail: None,
            startup_warning: Some(true),
            assigned_version: None,
            autostart: None,
            autostart_message: None,
        };
        let json = serde_json::to_string(&message).expect("serialization");

        assert!(json.contains(r#""startupWarning":true"#));
        assert_eq!(roundtrip(&message), message);
    }

    /// Every console message survives a JSON round-trip unchanged.
    #[test]
    fn console_message_should_roundtrip_each_variant() {
        let messages = vec![
            ConsoleMessage::Session {
                state: SessionState::Started,
                started_at: Some(1_700_000_000_000),
            },
            ConsoleMessage::History {
                data: "chunk".to_owned(),
            },
            ConsoleMessage::Output {
                stream: StreamKind::Stdout,
                data: "output".to_owned(),
            },
            ConsoleMessage::State {
                state: SessionState::Stopped,
            },
            ConsoleMessage::Error {
                message: "boom".to_owned(),
            },
        ];
        for message in messages {
            assert_eq!(roundtrip(&message), message);
        }
    }

    /// Unknown `type` tags are rejected instead of silently misrouted.
    #[test]
    fn console_message_should_reject_unknown_type_tag() {
        assert!(serde_json::from_str::<ConsoleMessage>(r#"{"type":"bogus"}"#).is_err());
    }

    /// Documentation-as-test: an empty `History` chunk marks the end of the
    /// history replay (see the [`ConsoleMessage`] docs for the ordering).
    #[test]
    fn empty_history_chunk_should_terminate_history() {
        let message: ConsoleMessage =
            serde_json::from_str(r#"{"type":"history","data":""}"#).expect("deserialization");
        assert_eq!(
            message,
            ConsoleMessage::History {
                data: String::new()
            }
        );
    }
}
