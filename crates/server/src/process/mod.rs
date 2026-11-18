pub use child::ChildServerProcess;
pub use systemd::SystemdServerProcess;

use crate::error::ServerError;
use std::time::Duration;

pub mod child;
pub mod systemd;

/// Represents a VintageStory Server process
pub enum Process {
    SystemdUnit(SystemdServerProcess),
    ChildProcess(ChildServerProcess),
}

pub trait ServerProcess {
    /// Starts the server process
    fn start(&mut self) -> Result<(), ServerError>;

    /// Stops the server process
    fn stop(&mut self) -> Result<(), ServerError>;

    /// Restarts the server process
    fn restart(&mut self) -> Result<(), ServerError>;

    /// Gets the process status.
    fn status(&mut self) -> Result<ServerStatus, ServerError>;

    /// Sends a command to the VintageStory server.
    fn send_command(&mut self, command: &str) -> Result<(), ServerError>;
}

/// Represents the server process status
#[derive(Debug, PartialEq)]
pub enum ServerStatus {
    /// Not running
    Stopped,

    /// Running, with pid and uptime
    Running { pid: u32, uptime: Option<Duration> },

    /// Failure, with an error message
    Failed { message: String },

    /// The process has been spawned, but is not ready yet
    Starting,

    /// A shutdown has been requested and is in progress
    Stopping,

    /// The supervisor state could not be determined
    Unknown,
}
