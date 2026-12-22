//! Framework-independent Vintage Story server services.
//!
//! `gameserver` coordinates version acquisition, installation, assignment,
//! and process lifecycle. HTTP and WebSocket adapters live in `engrenage`;
//! operating-system process control lives in `system`.

pub mod install;
pub mod jobs;
pub mod lifecycle;
pub mod logs;
pub mod metrics;
pub mod mods;
pub mod players;
pub mod state;
pub mod versions;

pub use lifecycle::server_manager::{AutostartOutcome, ServerManager, ServerStatus};
pub use logs::{LogEntry, LogFiles, LogPage, LogSearch, LogsError};
pub use state::GameServer;
