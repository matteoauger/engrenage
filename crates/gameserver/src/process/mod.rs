//! Process control for the Vintage Story server.

pub use child::ChildServerProcess;

use crate::error::ServerError;
use std::time::Duration;

pub mod child;

/// Process control seam for the Vintage Story server.
///
/// Native `async fn` (RPITIT), not `async-trait`: static dispatch, zero
/// allocation per call. This makes the trait non-object-safe — acceptable,
/// it has exactly one implementation and exists purely as a seam. The
/// `async_fn_in_traits` lint is expected for the same reason: auto trait
/// bounds on the returned futures are not part of the contract here, and
/// concrete call sites infer `Send` from the single implementation.
#[expect(
    async_fn_in_trait,
    reason = "RPITIT by design: single-impl seam, no dyn dispatch"
)]
pub trait ServerProcess {
    /// Starts the server process
    async fn start(&mut self) -> Result<(), ServerError>;

    /// Stops the server process
    async fn stop(&mut self) -> Result<(), ServerError>;

    /// Restarts the server process
    async fn restart(&mut self) -> Result<(), ServerError>;

    /// Gets the process status. Performs no awaits today (`try_wait()` is
    /// sync on tokio too); it is async only for signature consistency with
    /// the rest of the trait — do not "optimize" it back to sync.
    async fn status(&mut self) -> Result<ServerStatus, ServerError>;

    /// Sends a command to the VintageStory server.
    async fn send_command(&mut self, command: &str) -> Result<(), ServerError>;
}

/// Represents the server process status
#[derive(Debug, Clone, PartialEq)]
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
