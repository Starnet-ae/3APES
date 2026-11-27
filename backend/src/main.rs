// 3apes Next: Rust/Axum router, SQLite prepaid billing and Phala adapter.
// Security policy: attestation/HPKE are NOT implemented here. Inference is off
// by default. Never market this build as a verified confidential deployment.
mod core;
mod auth;
mod models;
mod billing;
mod inference;

use axum::{http::{header,HeaderValue,Method},routing::{get,post,delete},Json,Router};
use core::{Config,State};
use serde_json::json;
use sqlx::{sqlite::{SqliteConnectOptions,SqliteJournalMode,SqlitePoolOptions},SqlitePool};
use std::{env,path::Path,sync::Arc,time::Duration};
use tower_http::{cors::CorsLayer,trace::TraceLayer};

#[tokio::main]
async fn main()->Result<(),Box<dyn std::error::Error>>{
    tracing_subscriber::fmt().with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_|"threeapes_router=info".into())).init();
    let path=env::var("SQLITE_PATH").unwrap_or_else(|_|"./data/3apes.db".into());
    if let Some(parent)=Path::new(&path).parent(){std::fs::create_dir_all(parent)?;}
    let db:SqlitePool=SqlitePoolOptions::new().max_connections(5).connect_with(
        SqliteConnectOptions::new().filename(&path).create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal).busy_timeout(Duration::from_secs(10)).foreign_keys(true)
    ).await?;
    sqlx::migrate!().run(&db).await?;
    auth::bootstrap_admin(&db).await?;
    billing::recover_on_start(&db).await?;
    let cfg=Config::from_env();
    let cors=CorsLayer::new()
        .allow_origin(cfg.origin.parse::<HeaderValue>()?)
        .allow_methods([Method::GET,Method::POST,Method::DELETE,Method::PUT])
        .allow_headers([header::AUTHORIZATION,header::CONTENT_TYPE,"idempotency-key".parse::<axum::http::HeaderName>()?]);
    // Only a connection timeout, not a total inference timeout.
    let client=reqwest::Client::builder().connect_timeout(Duration::from_secs(20)).build()?;
    let state=State{db,http:client,cfg:Arc::new(cfg.clone())};
    let app=Router::new()
        .route("/healthz",get(||async {Json(json!({"ok":true,"service":"3apes-next"}))}))
        .route("/api/security/status",get(||async {Json(json!({"attestation_verified":false,"browser_hpke_enabled":false,"downstream_attestation_verified":false,"privacy_claim":"NOT VERIFIED"}))}))
        .route("/api/auth/register",post(auth::register))
        .route("/api/auth/login",post(auth::login))
        .route("/api/auth/me",get(auth::me))
        .route("/api/auth/logout",post(auth::logout))
        .route("/api/keys",get(auth::list_keys).post(auth::create_key))
        .route("/api/keys/{key_id}",delete(auth::revoke_key))
        .route("/api/wallet",get(billing::wallet))
        .route("/api/ledger",get(billing::ledger))
        .route("/api/usage",get(billing::usage_account))
        .route("/api/models",get(models::public_models))
        .route("/api/chats",get(inference::chats).post(inference::new_chat))
        .route("/api/chats/{id}",get(inference::chat_detail).delete(inference::delete_chat))
        .route("/api/chats/{id}/messages",post(inference::send_chat))
        .route("/api/admin/users",get(billing::admin_users))
        .route("/api/admin/credits/grant",post(billing::admin_grant))
        .route("/api/admin/models",get(models::admin_models))
        .route("/api/admin/models/refresh",post(models::refresh))
        .route("/api/admin/models/{id}",axum::routing::put(models::configure))
        .route("/api/admin/models/{id}/price",post(models::set_price))
        .route("/api/admin/reconciliation",get(billing::admin_unresolved))
        .route("/v1/models",get(models::public_models_api))
        .route("/v1/chat/completions",post(inference::complete_api))
        .route("/v1/usage",get(billing::usage_api))
        .layer(cors).layer(TraceLayer::new_for_http()).with_state(state);
    let listener=tokio::net::TcpListener::bind(&cfg.bind).await?;
    tracing::info!(bind=%cfg.bind,"3apes next listening (TEE verification NOT implemented)");
    axum::serve(listener,app).await?;
    Ok(())
}
