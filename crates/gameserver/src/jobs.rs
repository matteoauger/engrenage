//! Shared errors for starting background acquisition jobs.

use db::DbError;

/// Which acquisition job a shared error refers to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobKind {
    /// Download a server-version archive.
    Download,
    /// Extract a downloaded server-version archive.
    Install,
}

impl std::fmt::Display for JobKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Download => "download",
            Self::Install => "installation",
        })
    }
}

/// Why starting a background acquisition job failed.
#[derive(Debug, thiserror::Error)]
pub enum StartJobError {
    /// The requested version name is invalid.
    #[error("invalid version '{0}'")]
    InvalidVersion(String),
    /// The same job is already queued or running for the version.
    #[error("{0} already queued or running")]
    AlreadyRunning(JobKind),
    /// Persistence failed while claiming the job.
    #[error(transparent)]
    Internal(#[from] DbError),
}
