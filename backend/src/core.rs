use axum::{http::StatusCode, response::{IntoResponse, Response}, Json};
use rand::{rngs::OsRng, RngCore};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{env, sync::Arc};
use sqlx::SqlitePool;

pub type Result<T> = std::result::Result<T, AppError>;

#[derive(Debug)]
pub struct AppError { pub status: StatusCode, pub code: &'static str, pub message: &'static str }
impl AppError {
    pub fn new(status: StatusCode, code: &'static str, message: &'static str) -> Self { Self { status, code, message } }
    pub fn unauthorized() -> Self { Self::new(StatusCode::UNAUTHORIZED, "unauthorized", "Authentication required") }
    pub fn forbidden() -> Self { Self::new(StatusCode::FORBIDDEN, "forbidden", "Not authorized") }
    pub fn bad() -> Self { Self::new(StatusCode::BAD_REQUEST, "bad_request", "Invalid request") }
    pub fn not_found() -> Self { Self::new(StatusCode::NOT_FOUND, "not_found", "Resource not found") }
    pub fn conflict() -> Self { Self::new(StatusCode::CONFLICT, "conflict", "Request conflicts with existing state") }
    pub fn unavailable() -> Self { Self::new(StatusCode::SERVICE_UNAVAILABLE, "unavailable", "Service is unavailable") }
    pub fn payment() -> Self { Self::new(StatusCode::PAYMENT_REQUIRED, "insufficient_credits", "Insufficient available credit") }
    pub fn internal() -> Self { Self::new(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", "Internal server error") }
}
impl std::fmt::Display for AppError {
    fn fmt(&self,f:&mut std::fmt::Formatter<'_>)->std::fmt::Result { write!(f,"{}: {}",self.code,self.message) }
}
impl std::error::Error for AppError {}
impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        (self.status, Json(json!({"error":{"code":self.code,"message":self.message}}))).into_response()
    }
}
impl From<sqlx::Error> for AppError {
    fn from(e: sqlx::Error) -> Self { tracing::error!(error=%e, "database operation failed"); Self::internal() }
}
impl From<reqwest::Error> for AppError {
    fn from(e: reqwest::Error) -> Self { tracing::warn!(error=%e, "provider request failed"); Self::unavailable() }
}

#[derive(Clone)]
pub struct Config {
    pub bind: String,
    pub origin: String,
    pub signup_enabled: bool,
    pub inference_enabled: bool,
    pub provider_base: String,
    pub provider_key: String,
}
impl Config {
    pub fn from_env() -> Self {
        Self {
            bind: env::var("BIND_ADDRESS").unwrap_or_else(|_|"127.0.0.1:8080".into()),
            origin: env::var("PUBLIC_ORIGIN").unwrap_or_else(|_|"http://localhost:5173".into()),
            signup_enabled: env::var("SIGNUP_ENABLED").unwrap_or_default()=="true",
            inference_enabled: env::var("INFERENCE_ENABLED").unwrap_or_default()=="true",
            provider_base: env::var("PHALA_API_BASE_URL").unwrap_or_default(),
            provider_key: env::var("PHALA_API_KEY").unwrap_or_default(),
        }
    }
}
#[derive(Clone)]
pub struct State {
    pub db: SqlitePool,
    pub http: reqwest::Client,
    pub cfg: Arc<Config>,
}
pub fn now() -> i64 { chrono::Utc::now().timestamp() }
pub fn id() -> String { uuid::Uuid::new_v4().to_string() }
pub fn secret(prefix: &str) -> String {
    use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
    let mut bytes = [0_u8;32]; OsRng.fill_bytes(&mut bytes);
    format!("{}{}",prefix,URL_SAFE_NO_PAD.encode(bytes))
}
pub fn hash(s: &str) -> String { format!("{:x}",Sha256::digest(s.as_bytes())) }
pub fn json_error(status: StatusCode, code: &'static str, message: &'static str) -> AppError {
    AppError::new(status, code, message)
}
pub fn simple_json(value: Value) -> Json<Value> { Json(value) }

// 1 USD = 1,000,000,000 integer nanodollars. No floating-point money.
pub const USD_UNITS: i64 = 1_000_000_000;
pub fn unit_cost(tokens: i64, rate_per_million: i64) -> Result<i64> {
    if tokens < 0 || rate_per_million < 0 { return Err(AppError::bad()) }
    let n = (tokens as i128).checked_mul(rate_per_million as i128).ok_or_else(AppError::bad)?;
    let charge = (n + 999_999) / 1_000_000; // ceiling to one nanodollar
    i64::try_from(charge).map_err(|_|AppError::bad())
}
pub fn total_cost(input: i64, output: i64, in_rate: i64, out_rate: i64) -> Result<i64> {
    unit_cost(input,in_rate)?.checked_add(unit_cost(output,out_rate)?).ok_or_else(AppError::bad)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn nanodollar_accounting() {
        assert_eq!(unit_cost(1_000_000,USD_UNITS).unwrap(),USD_UNITS);
        assert_eq!(unit_cost(1,USD_UNITS).unwrap(),1000);
        assert!(unit_cost(-1,1).is_err());
    }
}
