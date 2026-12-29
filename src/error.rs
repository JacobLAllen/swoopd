use crate::ratelimit::retry_after_header;
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::json;
use std::fmt;

/// Errors returned by API handlers. Each variant maps to a stable HTTP status
/// and a JSON body with a stable `code`, `error`, and `statusCode` shape.
#[derive(Debug)]
pub enum AppError {
    BadRequest(String),
    Unauthorized(String),
    Forbidden(String),
    /// A high-impact action needs a fresh password (and 2FA) confirmation.
    ConfirmRequired(String),
    NotFound(String),
    Conflict(String),
    Gone(String),
    PayloadTooLarge(String),
    /// Requests over the per-IP limit; carries the seconds to wait.
    TooManyRequests(u64),
    Internal(String),
}

pub type AppResult<T> = Result<T, AppError>;

impl AppError {
    pub fn bad_request(message: impl Into<String>) -> Self {
        Self::BadRequest(message.into())
    }

    pub fn unauthorized(message: impl Into<String>) -> Self {
        Self::Unauthorized(message.into())
    }

    pub fn forbidden(message: impl Into<String>) -> Self {
        Self::Forbidden(message.into())
    }

    pub fn confirmation_required(message: impl Into<String>) -> Self {
        Self::ConfirmRequired(message.into())
    }

    pub fn not_found(message: impl Into<String>) -> Self {
        Self::NotFound(message.into())
    }

    pub fn conflict(message: impl Into<String>) -> Self {
        Self::Conflict(message.into())
    }

    pub fn gone(message: impl Into<String>) -> Self {
        Self::Gone(message.into())
    }

    pub fn too_large(message: impl Into<String>) -> Self {
        Self::PayloadTooLarge(message.into())
    }

    pub fn too_many_requests(retry_after: u64) -> Self {
        Self::TooManyRequests(retry_after.max(1))
    }

    fn parts(&self) -> (StatusCode, &'static str, u16, &str) {
        match self {
            Self::BadRequest(m) => (StatusCode::BAD_REQUEST, "E1000", 1000, m),
            Self::Unauthorized(m) => (StatusCode::UNAUTHORIZED, "E2000", 2000, m),
            Self::Forbidden(m) => (StatusCode::FORBIDDEN, "E2001", 2001, m),
            Self::ConfirmRequired(m) => (StatusCode::FORBIDDEN, "E2002", 2002, m),
            Self::NotFound(m) => (StatusCode::NOT_FOUND, "E3000", 3000, m),
            Self::Conflict(m) => (StatusCode::CONFLICT, "E4000", 4000, m),
            Self::Gone(m) => (StatusCode::GONE, "E4100", 4100, m),
            Self::PayloadTooLarge(m) => (StatusCode::PAYLOAD_TOO_LARGE, "E4130", 4130, m),
            Self::TooManyRequests(_) => (
                StatusCode::TOO_MANY_REQUESTS,
                "E4290",
                4290,
                "Too many attempts. Please wait and try again.",
            ),
            Self::Internal(_) => (
                StatusCode::INTERNAL_SERVER_ERROR,
                "E5000",
                5000,
                "Something went wrong on the server.",
            ),
        }
    }
}

impl fmt::Display for AppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (_, _, _, message) = self.parts();
        f.write_str(message)
    }
}

impl std::error::Error for AppError {}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let (status, code, numeric_code, message) = self.parts();
        if let Self::Internal(detail) = &self {
            tracing::error!(error = %detail, "internal server error");
        }
        let body = Json(json!({
            "error": format!("{code}: {message}"),
            "code": numeric_code,
            "statusCode": status.as_u16(),
        }));
        let mut response = (status, body).into_response();
        if let Self::TooManyRequests(retry_after) = &self {
            response
                .headers_mut()
                .insert(header::RETRY_AFTER, retry_after_header(*retry_after));
        }
        response
    }
}

impl From<sqlx::Error> for AppError {
    fn from(error: sqlx::Error) -> Self {
        Self::Internal(format!("database error: {error}"))
    }
}

impl From<std::io::Error> for AppError {
    fn from(error: std::io::Error) -> Self {
        Self::Internal(format!("io error: {error}"))
    }
}
