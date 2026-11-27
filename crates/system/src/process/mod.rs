//! Process control for the Vintage Story server child.

pub use child::ChildServerProcess;

use std::time::Duration;

pub mod child;

/// Represents the server process status
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProcessStatus {
    /// Not running
    Stopped,

    /// Running, with pid and uptime
    Running { pid: u32, uptime: Option<Duration> },

    /// Failure, with an error message
    Failed { message: String },

    /// A shutdown has been requested and is in progress
    Stopping,
}
