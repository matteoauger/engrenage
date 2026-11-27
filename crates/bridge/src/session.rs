//! `Session`: the console-bridge bundle for one running server session.
//!
//! The status bridge is boot-level and never session-scoped; the `Session`
//! bundles only what dies with a session: the console tail. engrenage wraps
//! a `Session` in `Arc` when placing it into its session slot — the session
//! itself is never cloned.

use std::path::PathBuf;
use std::time::SystemTime;

use crate::console::ConsoleBridge;
use crate::error::BridgeError;

/// One console session: the tailing bridge for the session's capture file
/// plus the session start time.
pub struct Session {
    console: ConsoleBridge,
    started_at: SystemTime,
}

impl Session {
    /// Spawns a session around the given console capture file. Must be
    /// called with a tokio runtime available (it spawns the tail task).
    pub fn spawn(log_path: PathBuf) -> Result<Self, BridgeError> {
        let console = ConsoleBridge::spawn(log_path)?;
        Ok(Self {
            console,
            started_at: SystemTime::now(),
        })
    }

    /// The console bridge for this session.
    pub fn console(&self) -> &ConsoleBridge {
        &self.console
    }

    /// When this session was opened (bridged to the manager's server start).
    pub fn started_at(&self) -> SystemTime {
        self.started_at
    }
}
