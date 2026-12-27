//! Errors produced by server lifecycle and version assignment workflows.

use db::DbError;
use system::error::ProcessError;

/// Why a lifecycle operation failed.
#[derive(Debug, thiserror::Error)]
pub enum ManagerError {
    #[error("no server version is assigned")]
    NotConfigured,
    #[error("version '{0}' is not extracted")]
    NotInstalled(String),
    #[error("the server is already running")]
    Running,
    #[error("the server is not running")]
    NotRunning,
    /// Persistence failure (SQLite errors, corrupt state column).
    #[error(transparent)]
    Persistence(#[from] DbError),
    /// A child-process control operation failed.
    #[error(transparent)]
    Process(#[from] ProcessError),
    /// The server is shutting down: a manager stop owns the phase, or a
    /// console-typed `/stop` was already delivered. Writes to the child are
    /// refused while the shutdown converges.
    #[error("the server is shutting down")]
    ShuttingDown,
    #[error("the applied mods do not match the selected runner or live files have changed")]
    ModsNotApplied,
}

/// Why a version could not be assigned.
#[derive(Debug, thiserror::Error)]
pub enum AssignError {
    #[error("invalid version '{0}'")]
    Invalid(String),
    #[error("unknown version '{0}'")]
    Unknown(String),
    #[error("version '{0}' is not extracted")]
    NotInstalled(String),
    #[error("the server is running; changing versions requires a stop first")]
    Running,
    #[error("live mods must be applied before switching game versions")]
    ModsNotApplied,
    #[error(transparent)]
    Io(#[from] std::io::Error),
    /// Persistence failure (SQLite errors, corrupt state column).
    #[error(transparent)]
    Internal(#[from] DbError),
}
