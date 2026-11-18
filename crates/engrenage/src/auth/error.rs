//! Errors of the auth module, mapped to HTTP status by the handlers.

/// Typed policy violation. The `Display` message is the user-facing English
/// text (HTTP body only); `code()` is the stable machine-readable code the
/// client maps to a localized string (see web/src/api/errors.ts).
#[derive(Debug, thiserror::Error)]
pub enum PasswordPolicyError {
    #[error("new password must be at least 8 characters")]
    TooShort,
    #[error("new password must be at most 128 characters")]
    TooLong,
    #[error("password is too common")]
    TooCommon,
}

impl PasswordPolicyError {
    pub fn code(&self) -> crate::error::ErrorCode {
        match self {
            PasswordPolicyError::TooShort => crate::error::ErrorCode::PasswordTooShort,
            PasswordPolicyError::TooLong => crate::error::ErrorCode::PasswordTooLong,
            PasswordPolicyError::TooCommon => crate::error::ErrorCode::PasswordTooCommon,
        }
    }
}
