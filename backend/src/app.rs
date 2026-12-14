//! Shared application state and runtime configuration.
use crate::{provider, security};
use sqlx::SqlitePool;
use std::sync::Arc;

#[derive(Clone)]
pub struct App {
    pub db: SqlitePool,
    pub http: reqwest::Client,
    pub cfg: Arc<Config>,
    pub security: Option<Arc<security::Security>>,
    pub provider: Option<Arc<provider::Provider>>,
    pub catalog_lock: Arc<tokio::sync::Mutex<()>>,
}
pub struct Config {
    pub origin: String,
    pub signup: bool,
    pub mock: bool,
    pub mail_key: String,
    pub mail_from: String,
    pub developer_tls: bool,
}
