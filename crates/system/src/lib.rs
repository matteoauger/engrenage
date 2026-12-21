//! Operating-system process control for the Vintage Story server child.
//!
//! This crate owns process creation, signal-based shutdown, and access to
//! the child's stdin and status. Higher-level server lifecycle policy lives
//! in `gameserver`; dashboard signal handling lives in `engrenage`.

pub mod command;
pub mod config;
pub mod error;
pub mod metrics;
pub mod process;
