//! Server lifecycle and version-assignment services.

pub mod autostart;
pub mod error;
pub mod server_manager;
pub mod server_state;

pub use server_manager::{AutostartOutcome, ServerManager, ServerStatus};
