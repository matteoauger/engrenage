//! Typed configuration errors.

/// Anything that can go wrong while loading, validating or persisting
/// `engrenage.toml`. Library code never panics on these — callers map them
/// to their own error types.
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("config file I/O failed: {0}")]
    Io(#[from] std::io::Error),
    #[error("config file parse failed: {0}")]
    Parse(String),
    #[error("invalid configuration: {0}")]
    Validate(String),
    #[error("config value serialization failed: {0}")]
    Serialize(String),
    #[error("config store lock poisoned by a prior panic")]
    Lock,
}
