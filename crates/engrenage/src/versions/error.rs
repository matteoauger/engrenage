//! Errors of the version-discovery and download features, mapped to HTTP
//! status by the routes.

use crate::error::{AppError, ErrorCode};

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
    /// Untyped plumbing failure (persistence context chains).
    /// Fully removing this variant requires typed errors in the db crate.
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

impl From<DeleteTarballError> for AppError {
    fn from(err: DeleteTarballError) -> Self {
        match err {
            DeleteTarballError::InvalidVersion(name) => AppError::BadRequest(
                ErrorCode::InvalidVersion,
                format!("invalid version '{name}'"),
            ),
            DeleteTarballError::NotFound => {
                AppError::NotFound("no download for this version".to_owned())
            }
            DeleteTarballError::InFlight => AppError::Conflict(
                ErrorCode::DownloadAlreadyRunning,
                "download already queued or running".to_owned(),
            ),
            DeleteTarballError::Internal(err) => AppError::Internal(err),
            DeleteTarballError::Io(err) => AppError::Internal(err.into()),
        }
    }
}
