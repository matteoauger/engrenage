//! Errors of the version-discovery and download features, mapped to HTTP
//! status by the routes.

/// Why a download could not be started; mapped to HTTP status by
/// the routes.
#[derive(Debug, thiserror::Error)]
pub enum StartDownloadError {
    #[error("invalid version '{0}'")]
    InvalidVersion(String),
    #[error("download already queued or running")]
    AlreadyRunning,
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
}

/// Why a downloaded tarball could not be deleted; mapped to HTTP by the
/// routes.
#[derive(Debug, thiserror::Error)]
pub enum DeleteTarballError {
    #[error("invalid version '{0}'")]
    InvalidVersion(String),
    #[error("no download for this version")]
    NotFound,
    #[error("download already queued or running")]
    InFlight,
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
}
