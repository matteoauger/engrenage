//! VintageStory server module
//! Contains utilities, managers and different objects related to the lifecycle
//! of a VintageStory server. This acts as a transitory layer.
//! The actual server running is in the `server` crate.
pub mod autostart;
pub mod error;
pub mod server_manager;
pub mod server_state;

pub use server_manager::ServerManager;
