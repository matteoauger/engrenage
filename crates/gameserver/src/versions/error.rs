//! Errors produced by version-discovery and acquisition workflows.

use db::DbError;

/// Failure while refreshing the upstream version feed.
#[derive(Debug, thiserror::Error)]
pub enum RefreshError {
    /// The feed request or response failed.
    #[error("version feed refresh failed: {0}")]
    Downloader(#[source] anyhow::Error),
    /// Persisting feed versions failed.
    #[error(transparent)]
    Persistence(#[from] DbError),
}

/// Why a downloaded tarball could not be deleted.
#[derive(Debug, thiserror::Error)]
pub enum DeleteTarballError {
    #[error("invalid version '{0}'")]
    InvalidVersion(String),
    #[error("no download for this version")]
    NotFound,
    #[error("download already queued or running")]
    InFlight,
    #[error("the version '{0}' is assigned to the server")]
    VersionInUse(String),
    #[error("stop the server before deleting version '{0}'")]
    ServerRunning(String),
    /// Persistence failure (SQLite errors, corrupt state column).
    #[error(transparent)]
    Internal(#[from] DbError),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Mods(#[from] crate::mods::ModError),
}
