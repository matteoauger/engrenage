//! Errors of the installation feature, mapped to HTTP status by the routes.

/// Why an installation could not be started; mapped to HTTP status by
/// the routes.
#[derive(Debug, thiserror::Error)]
pub enum StartInstallError {
    #[error("invalid version '{0}'")]
    InvalidVersion(String),
    #[error("installation already queued or running")]
    AlreadyRunning,
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
}
