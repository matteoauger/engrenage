//! Errors of the server lifecycle and assignment features, mapped to HTTP
//! status by the routes.

use gameserver::error::ServerError;

/// Why a lifecycle operation failed; mapped to HTTP by the routes.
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
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
}

impl From<ServerError> for ManagerError {
    fn from(err: ServerError) -> Self {
        match err {
            ServerError::NotRunning => Self::NotRunning,
            ServerError::AlreadyRunning => Self::Running,
            // Not reachable through the manager: it resolves the runner
            // folder before handing the launch config over.
            ServerError::RunnerNotFound => {
                Self::Internal(anyhow::anyhow!("runner executable missing"))
            }
            ServerError::RuntimeError(_) | ServerError::ShutdownError(_) => {
                Self::Internal(anyhow::anyhow!("{err}"))
            }
            ServerError::CommandError(_) | ServerError::CommandWhileStopping => Self::Internal(
                anyhow::anyhow!("unexpected command error in a lifecycle operation"),
            ),
        }
    }
}

/// Why a version could not be assigned; mapped to HTTP by the routes.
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
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
}
