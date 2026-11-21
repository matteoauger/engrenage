//! Errors of the server lifecycle and assignment features. The mapping
//! to HTTP status lives in the `From<…> for AppError` implementations
//! here, so the routes stay free of error-mapping boilerplate.

use crate::error::{AppError, ErrorCode};
use db::DbError;
use gameserver::error::ServerError;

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
    /// The runner executable was not found at launch. Not reachable
    /// through the manager today: it resolves the runner folder before
    /// handing the launch config over.
    #[error("runner executable not found")]
    RunnerNotFound,
    /// The process failed at runtime.
    #[error("runtime error: {0}")]
    Runtime(String),
    /// The process failed during shutdown or kill.
    #[error("shutdown error: {0}")]
    Shutdown(String),
    /// Persistence failure (SQLite errors, corrupt state column).
    #[error(transparent)]
    Persistence(#[from] DbError),
    /// The server is shutting down: a manager stop owns the phase, or a
    /// console-typed `/stop` was already delivered. Writes to the child are
    /// refused while the shutdown converges.
    #[error("the server is shutting down")]
    ShuttingDown,
    /// Process-control plumbing only: supervisor-state surprises and
    /// command machinery used outside its lifecycle window. Persistence
    /// failures have their own variant.
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
}

impl From<ServerError> for ManagerError {
    fn from(err: ServerError) -> Self {
        match err {
            ServerError::NotRunning => Self::NotRunning,
            ServerError::AlreadyRunning => Self::Running,
            ServerError::RunnerNotFound => Self::RunnerNotFound,
            ServerError::RuntimeError(message) => Self::Runtime(message),
            ServerError::Io(err) => Self::Runtime(err.to_string()),
            ServerError::ShutdownError(message) => Self::Shutdown(message),
            // Command validation is only driven through `send_command`,
            // never by the manager's lifecycle operations.
            ServerError::CommandError(_) => Self::Internal(anyhow::anyhow!(
                "unexpected command error in a lifecycle operation"
            )),
            // The console passthrough legitimately produces this: a line
            // typed while the server is already shutting down.
            ServerError::CommandWhileStopping => Self::ShuttingDown,
        }
    }
}

impl From<ManagerError> for AppError {
    fn from(err: ManagerError) -> Self {
        match err {
            ManagerError::NotConfigured => AppError::Conflict(
                ErrorCode::ServerNotConfigured,
                "no server version is assigned".to_owned(),
            ),
            ManagerError::NotInstalled(name) => AppError::Conflict(
                ErrorCode::VersionNotInstalled,
                format!("version '{name}' is not extracted"),
            ),
            ManagerError::Running => AppError::Conflict(
                ErrorCode::ServerRunning,
                "the server is running or starting".to_owned(),
            ),
            ManagerError::NotRunning => AppError::Conflict(
                ErrorCode::ServerNotRunning,
                "the server is not running".to_owned(),
            ),
            ManagerError::RunnerNotFound => AppError::Conflict(
                ErrorCode::VersionNotInstalled,
                "runner executable missing".to_owned(),
            ),
            ManagerError::Runtime(message) => {
                AppError::Internal(anyhow::anyhow!("runtime error: {message}"))
            }
            ManagerError::Shutdown(message) => {
                AppError::Internal(anyhow::anyhow!("shutdown error: {message}"))
            }
            ManagerError::Persistence(err) => AppError::Internal(err.into()),
            ManagerError::ShuttingDown => AppError::Conflict(
                ErrorCode::Conflict,
                "the server is shutting down".to_owned(),
            ),
            ManagerError::Internal(err) => AppError::Internal(err),
        }
    }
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
    /// Persistence failure (SQLite errors, corrupt state column).
    #[error(transparent)]
    Internal(#[from] DbError),
}

impl From<AssignError> for AppError {
    fn from(err: AssignError) -> Self {
        match err {
            AssignError::Invalid(name) => AppError::BadRequest(
                ErrorCode::InvalidVersion,
                format!("invalid version '{name}'"),
            ),
            AssignError::Unknown(name) => AppError::NotFound(format!("unknown version '{name}'")),
            AssignError::NotInstalled(name) => AppError::Conflict(
                ErrorCode::VersionNotInstalled,
                format!("version '{name}' is not extracted"),
            ),
            AssignError::Running => AppError::Conflict(
                ErrorCode::ServerRunning,
                "stop the server before changing versions".to_owned(),
            ),
            AssignError::Internal(err) => AppError::Internal(err.into()),
        }
    }
}
