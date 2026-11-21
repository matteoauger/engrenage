//! Errors of the server crate: process control and console commands.
//! The `Display` messages are the canonical English texts; the dashboard
//! maps the variants to HTTP status (see
//! `crates/engrenage/src/vsserver/error.rs`).

/// Represents an error regarding server running.
#[derive(Debug, thiserror::Error)]
pub enum ServerError {
    /// Indicates that no runner (i.e server executable) was found.
    #[error("runner executable not found")]
    RunnerNotFound,

    /// Indicates that an issue happened on server runtime.
    #[error("runtime error: {0}")]
    RuntimeError(String),

    /// IO failure from the process-control plumbing (spawn, wait, stdin
    /// writes...). Propagated with `?` from `std::io::Error`.
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),

    /// Error on process shutdown or kill.
    #[error("shutdown error: {0}")]
    ShutdownError(String),

    /// Indicates that an operation requiring the server to run was attempted on an
    /// inactive server. For instance, trying to stop the server or send a
    /// command.
    #[error("the server is not running")]
    NotRunning,

    /// Indicates that an operation requiring a stopped server was attempted on
    /// a running server. For instance, starting up the server.
    #[error("the server is already running")]
    AlreadyRunning,

    /// Indicates an error while trying to run a command on the server.
    #[error("command error: {0}")]
    CommandError(#[from] CommandError),

    /// Indicates that a command was attempted while the server was shutting
    /// down and will not process it.
    #[error("the server is shutting down")]
    CommandWhileStopping,
}

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum CommandError {
    #[error("command is empty")]
    Empty,
    #[error("command is too long")]
    TooLong,

    /// Indicates that the input command is illegal (wrong format, invalid
    /// characters...). Gives out a reason as a String.
    #[error("illegal command: {0}")]
    Illegal(String),
}
