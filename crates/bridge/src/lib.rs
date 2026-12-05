//! I/O bridging for WebSocket consumers. Purely async (tokio), no HTTP
//! framework, and no knowledge of application or server-service state.
//!
//! Owns three things:
//!
//! - [`protocol`]: the message contract shared by both WebSocket endpoints,
//! - [`console`] / [`session`]: session-log tailing + history + broadcast,
//! - [`status`]: the boot-level status-change broadcast.
//!
//! Status polling accepts protocol snapshots from its caller; this crate
//! owns the wire types and fan-out but not server lifecycle policy.

pub mod console;
pub mod error;
pub mod presence;
pub mod protocol;
pub mod session;
pub mod status;
