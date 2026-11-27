//! Errors produced by server-version installation workflows.
//!
//! Also hosts [`StartJobError`], shared by both background acquisition
//! jobs (download and extraction): the type lives here because `versions`
//! already depends on `install`, keeping every cross-module import in the
//! existing dependency direction.

use db::DbError;

pub use crate::jobs::{JobKind, StartJobError};

/// Failure while recovering interrupted installation work at boot.
#[derive(Debug, thiserror::Error)]
pub enum RecoveryError {
    /// SQLite could not reset stale installation rows.
    #[error(transparent)]
    Persistence(#[from] DbError),
    /// A leftover temporary extraction directory could not be inspected.
    #[error(transparent)]
    Io(#[from] std::io::Error),
}
