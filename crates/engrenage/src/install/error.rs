//! Errors of the installation feature, mapped to HTTP status by the routes.
//!
//! Also hosts [`StartJobError`], shared by both background acquisition
//! jobs (download and extraction): the type lives here because `versions`
//! already depends on `install`, keeping every cross-module import in the
//! existing dependency direction.

use crate::error::{AppError, ErrorCode};

/// Which acquisition job a shared error refers to; selects the client
/// error code (`download_already_running` vs `install_already_running`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobKind {
    Download,
    Install,
}

impl std::fmt::Display for JobKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            JobKind::Download => "download",
            JobKind::Install => "installation",
        })
    }
}

/// Why starting a background acquisition job (download or extraction)
/// failed; mapped to HTTP status by the routes.
#[derive(Debug, thiserror::Error)]
pub enum StartJobError {
    #[error("invalid version '{0}'")]
    InvalidVersion(String),
    #[error("{0} already queued or running")]
    AlreadyRunning(JobKind),
    /// Untyped plumbing failure (persistence context chains, task joins).
    /// Fully removing this variant requires typed errors in the db crate.
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
}

impl From<StartJobError> for AppError {
    fn from(err: StartJobError) -> Self {
        match err {
            StartJobError::InvalidVersion(name) => AppError::BadRequest(
                ErrorCode::InvalidVersion,
                format!("invalid version '{name}'"),
            ),
            StartJobError::AlreadyRunning(JobKind::Download) => AppError::Conflict(
                ErrorCode::DownloadAlreadyRunning,
                "download already queued or running".to_owned(),
            ),
            StartJobError::AlreadyRunning(JobKind::Install) => AppError::Conflict(
                ErrorCode::InstallAlreadyRunning,
                "installation already queued or running".to_owned(),
            ),
            StartJobError::Internal(err) => AppError::Internal(err),
        }
    }
}
