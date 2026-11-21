//! Errors of the bridge crate. The bridge never talks HTTP; its errors are
//! consumed by engrenage, which maps them onto its own error types.

/// Why a bridge operation failed.
#[derive(Debug, thiserror::Error)]
pub enum BridgeError {
    /// File I/O on the session console log (initial load, tailing).
    #[error("console log io error: {0}")]
    Io(#[from] std::io::Error),
}
