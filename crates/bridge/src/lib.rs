//! I/O bridging between the game server process and the WebSocket
//! consumers. Purely async (tokio), no HTTP framework, no knowledge of the
//! engrenage application (no app state, no config, no database types).
//!
//! Owns three things:
//!
//! - [`protocol`]: the message contract shared by both WebSocket endpoints,
//! - [`console`] / [`session`]: session-log tailing + history + broadcast,
//! - [`status`]: the boot-level status-change broadcast.
//!
//! The crate depends on `gameserver` only for the [`ServerStatus`] type
//! contract; it never spawns or drives the process itself.

pub mod console;
pub mod error;
pub mod protocol;
pub mod session;
pub mod status;
