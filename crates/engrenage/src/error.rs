use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::Serialize;
use serde_json::json;

/// Stable machine-readable error codes, serialized to the JSON body next to
/// the English message. The client maps codes to localized strings
/// (web/src/api/errors.ts); the message is HTTP-communication only and must
/// not be rendered untranslated in the UI.
///
/// Codes are part of the client contract: never rename one — add a new
/// variant instead.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    InvalidCredentials,
    AuthenticationRequired,
    PasswordTooShort,
    PasswordTooLong,
    PasswordTooCommon,
    CurrentPasswordIncorrect,
    InvalidVersion,
    DownloadAlreadyRunning,
    InstallAlreadyRunning,
    VersionNotDownloaded,
    VersionNotInstalled,
    VersionInUse,
    ModsNotApplied,
    ServerRunning,
    ServerNotRunning,
    ServerNotConfigured,
    ServerPortInUse,
    PlayerDataUnavailable,
    NoCompatibleRelease,
    AlreadyAdded,
    DownloadFailed,
    InvalidArchive,
    RevisionConflict,
    BadRequest,
    NotFound,
    Conflict,
    Internal,
}

/// Typed application error, mapped to HTTP status codes by `IntoResponse`.
/// The `code` argument localizes the response; `BadRequest`/`Unauthorized`/
/// `Conflict` take the code from the caller, the other variants have one
/// fixed code each.
#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("not found: {0}")]
    NotFound(String),

    #[error("bad request: {1}")]
    BadRequest(ErrorCode, String),

    #[error("unauthorized: {1}")]
    Unauthorized(ErrorCode, String),

    #[error("conflict: {1}")]
    Conflict(ErrorCode, String),

    #[error("service unavailable: {1}")]
    Unavailable(ErrorCode, String),

    #[error(transparent)]
    Internal(#[from] anyhow::Error),
}

/// Persistence failures are internal by construction: there is no
/// client-recoverable action for a SQLite error or a corrupt state
/// column, so they land on the same fixed 500 response (the detail is
/// logged in `into_response`).
impl From<db::DbError> for AppError {
    fn from(err: db::DbError) -> Self {
        AppError::Internal(err.into())
    }
}

impl AppError {
    fn status(&self) -> StatusCode {
        match self {
            AppError::NotFound(_) => StatusCode::NOT_FOUND,
            AppError::BadRequest(..) => StatusCode::BAD_REQUEST,
            AppError::Unauthorized(..) => StatusCode::UNAUTHORIZED,
            AppError::Conflict(..) => StatusCode::CONFLICT,
            AppError::Unavailable(..) => StatusCode::SERVICE_UNAVAILABLE,
            AppError::Internal(_) => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }

    fn code(&self) -> ErrorCode {
        match self {
            AppError::NotFound(_) => ErrorCode::NotFound,
            AppError::BadRequest(code, _) | AppError::Unauthorized(code, _) => *code,
            AppError::Conflict(code, _) => *code,
            AppError::Unavailable(code, _) => *code,
            AppError::Internal(_) => ErrorCode::Internal,
        }
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        // Internal failures are logged here but never echoed to the client —
        // the response carries a fixed generic message instead.
        if let AppError::Internal(err) = &self {
            tracing::error!(error = ?err, "internal error");
        }

        let message = match &self {
            AppError::Internal(_) => "internal error".to_owned(),
            _ => self.to_string(),
        };

        let body = json!({
            "error": message,
            "code": self.code(),
        });
        (self.status(), Json(body)).into_response()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn not_found_maps_to_404() {
        let response = AppError::NotFound("x".to_owned()).into_response();
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }

    #[test]
    fn conflict_maps_to_409() {
        let response = AppError::Conflict(ErrorCode::Conflict, "busy".to_owned()).into_response();
        assert_eq!(response.status(), StatusCode::CONFLICT);
    }

    #[test]
    fn internal_maps_to_500() {
        let response = AppError::Internal(anyhow::anyhow!("boom")).into_response();
        assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    }

    #[test]
    fn unavailable_maps_to_503() {
        let response = AppError::Unavailable(
            ErrorCode::PlayerDataUnavailable,
            "player data is unavailable".to_owned(),
        )
        .into_response();
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    }

    #[tokio::test]
    async fn body_is_json_error_object_with_code() {
        let response = AppError::BadRequest(ErrorCode::CurrentPasswordIncorrect, "oops".to_owned())
            .into_response();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);

        let bytes = http_body_util::BodyExt::collect(response.into_body())
            .await
            .unwrap()
            .to_bytes();
        assert_eq!(
            &bytes[..],
            br#"{"code":"current_password_incorrect","error":"bad request: oops"}"#
        );
    }
}
