//! Stable public error envelope; SQL details stay out of client responses.
use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::json;

#[derive(Debug)]
pub struct Error(pub StatusCode, pub &'static str, pub &'static str);
pub type Result<T> = std::result::Result<T, Error>;
impl Error {
    pub fn bad(m: &'static str) -> Self {
        Self(StatusCode::BAD_REQUEST, "invalid_request", m)
    }
    pub fn denied() -> Self {
        Self(StatusCode::FORBIDDEN, "forbidden", "Not authorized")
    }
    pub fn missing() -> Self {
        Self(StatusCode::NOT_FOUND, "not_found", "Resource not found")
    }
    pub fn conflict(m: &'static str) -> Self {
        Self(StatusCode::CONFLICT, "conflict", m)
    }
    pub fn internal() -> Self {
        Self(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal_error",
            "Operation failed",
        )
    }
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.1)
    }
}
impl std::error::Error for Error {}
impl IntoResponse for Error {
    fn into_response(self) -> Response {
        (
            self.0,
            Json(json!({"error":{"code":self.1,"message":self.2,"type":self.1}})),
        )
            .into_response()
    }
}
impl From<sqlx::Error> for Error {
    fn from(_: sqlx::Error) -> Self {
        Self::internal()
    }
}
