//! Binary composition root: initialize dependencies, enforce mode, and serve.
mod app;
mod auth;
mod beta;
mod billing;
mod catalog;
mod chat;
mod config;
mod database;
mod error;
mod inference;
mod models;
mod provider;
mod routes;
mod security;
mod util;

// Keep the established crate-level interfaces used by domain modules.
pub use app::{App, Config};
pub use config::{envval, flag, read_secret};
pub use database::database;
pub use error::{Error, Result};
pub use routes::router;
use std::{net::SocketAddr, sync::Arc, time::Duration};
pub use util::{id, now};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    dotenvy::dotenv().ok();
    // Release gate intentionally cannot be overridden by configuration.
    let mode = envval("APP_MODE", "development");
    anyhow::ensure!(matches!(mode.as_str(),"development"|"hardware-test"),"Production blocked pending signed hardware, provider billing and secret-release acceptance");
    let secure = mode == "hardware-test";
    let bind: SocketAddr = envval("BIND_ADDRESS", "127.0.0.1:8080").parse()?;
    let origin = envval("PUBLIC_ORIGIN", "http://localhost:5173");
    anyhow::ensure!(
        (!secure && (origin == "http://localhost:5173" || origin == "http://127.0.0.1:5173"))
            || (secure && origin == "https://3apes.ai"),
        "Invalid mode/origin"
    );
    anyhow::ensure!(
        bind.ip().is_loopback() || flag("ALLOW_CONTAINER_DEV_BIND") || secure,
        "Only loopback binding allowed unless explicitly running isolated development container"
    );
    let path = envval("SQLITE_PATH", "data/3apes.db");
    if let Some(p) = std::path::Path::new(&path).parent() {
        if !p.as_os_str().is_empty() {
            std::fs::create_dir_all(p)?;
        }
    }
    let lock = std::fs::OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .open(format!("{path}.lock"))?;
    fs2::FileExt::try_lock_exclusive(&lock)
        .map_err(|_| anyhow::anyhow!("Database already used by another router"))?;
    let db = database(&path).await?;
    billing::recover(&db).await?;
    anyhow::ensure!(
        secure || !flag("LIVE_PROVIDER_DEV"),
        "Live provider is only available inside hardware-test via PAP"
    );
    let live = secure && flag("LIVE_PROVIDER");
    let provider = if live && secure {
        Some(provider::Provider::load().await?)
    } else {
        None
    };
    if let Some(p) = &provider {
        let _ = p.key().await?;
    }
    let cfg = Config {
        origin,
        signup: flag("SIGNUP_ENABLED"),
        mock: !live,
        mail_key: if secure {
            read_secret("RESEND_API_KEY_FILE").unwrap_or_default()
        } else {
            envval("RESEND_API_KEY", "")
        },
        mail_from: envval("MAIL_FROM", ""),
        developer_tls: secure && flag("DEVELOPER_TLS_INSIDE_TDX"),
    };
    let http = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .redirect(reqwest::redirect::Policy::none())
        .build()?;
    let security = if secure {
        Some(security::Security::load()?)
    } else {
        None
    };
    if let Some(sec) = security.as_ref() {
        if sec.delegated() {
            let p = provider
                .as_ref()
                .ok_or_else(|| anyhow::anyhow!("Signed provider required"))?;
            anyhow::ensure!(
                p.rotating() && sec.binds(cfg.signup, cfg.developer_tls, &p.policy_hash),
                "Signed capabilities or metering policy mismatch"
            );
            sec.watch(db.clone()).await?;
        } else {
            anyhow::ensure!(
                !cfg.signup && (!cfg.developer_tls || provider.as_ref().is_some_and(|p| p.trial())),
                "Legacy release cannot open public access"
            );
        }
    }
    let s = App {
        db,
        http,
        cfg: Arc::new(cfg),
        security,
        provider,
        catalog_lock: Arc::new(tokio::sync::Mutex::new(())),
    };
    if beta::active(&s) {
        anyhow::ensure!(
            !s.cfg.signup && secure,
            "Private beta requires closed signup"
        );
        beta::init(&s.db).await?;
    }
    auth::bootstrap(&s).await?;
    models::seed(&s).await?;
    let maintenance = s.clone();
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(3600)).await;
            let _ = billing::prune(&maintenance.db).await;
        }
    });
    let listener = tokio::net::TcpListener::bind(bind).await?;
    eprintln!("3apes {mode} candidate; listening on {bind}");
    let routes = if secure {
        security::public_router(s)
    } else {
        router(s)
    };
    axum::serve(listener, routes).await?;
    drop(lock);
    Ok(())
}
