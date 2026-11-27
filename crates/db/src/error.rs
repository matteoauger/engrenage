//! Typed errors of the persistence layer, shared by every repository.
//!
//! Deliberately small: the layer's failures are a SQLite failure
//! (reported to the client as a 500 with the technical detail logged),
//! a *corrupt database* signal — a lifecycle state string that does not
//! parse into its typed enum — or a blocking worker that died (panicked
//! or cancelled). All map onto `AppError::Internal`; the value is that
//! feature-level errors (`StartJobError`, `DeleteTarballError`, …) no
//! longer need an untyped `anyhow` variant to represent persistence
//! plumbing.

/// Why a persistence operation failed.
#[derive(Debug, thiserror::Error)]
pub enum DbError {
    /// A SQLite statement failed. Transported as a typed variant so
    /// repositories can return it with `?`; callers treat it as internal.
    #[error("sqlite failure: {0}")]
    Sql(#[from] rusqlite::Error),
    /// A stored lifecycle state string is not a valid enum value. This is
    /// a corrupt-database signal (the state column is only written by this
    /// codebase), surfaced instead of silently guessed.
    #[error("unknown {kind} state '{value}'")]
    UnknownState { kind: &'static str, value: String },
    /// The blocking worker executing a repository closure panicked. The
    /// connection may still be healthy; surfaced because the operation
    /// itself produced no result.
    #[error("database worker task panicked")]
    TaskPanicked,
    /// The blocking worker was aborted before it finished (e.g. the
    /// runtime shutting down). Distinct from [`DbError::TaskPanicked`]
    /// so diagnostics do not blame a panic on ordinary shutdown.
    #[error("database worker task was cancelled")]
    TaskCancelled,
}

impl From<tokio::task::JoinError> for DbError {
    fn from(join: tokio::task::JoinError) -> Self {
        if join.is_cancelled() {
            DbError::TaskCancelled
        } else {
            DbError::TaskPanicked
        }
    }
}
