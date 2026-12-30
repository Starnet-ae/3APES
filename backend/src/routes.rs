//! HTTP route registry. The secure tunnel calls this router in-process.
use crate::{auth, billing, catalog, chat, inference, models, security, App, Result};
use axum::{
    extract::{DefaultBodyLimit, State},
    http::{header, HeaderValue},
    routing::{delete, get, patch, post},
    Json, Router,
};
use serde_json::{json, Value};
use tower_http::cors::CorsLayer;

pub(crate) async fn health(State(s): State<App>) -> Result<Json<Value>> {
    sqlx::query("SELECT 1").execute(&s.db).await?;
    Ok(Json(json!({"ok":true,"service":"3apes"})))
}
pub fn router(s: App) -> Router {
    let origin: HeaderValue = s.cfg.origin.parse().expect("valid origin");
    Router::new()
        .route("/healthz", get(health))
        .route("/api/security/status", get(security::status))
        .route("/api/register", post(auth::register))
        .route("/api/login", post(auth::login))
        .route("/api/logout", post(auth::logout))
        .route("/api/session", get(auth::session))
        .route("/api/password/forgot", post(auth::forgot))
        .route("/api/password/reset", post(auth::reset))
        .route("/api/keys", get(auth::keys).post(auth::create_key))
        .route("/api/keys/{id}", delete(auth::revoke_key))
        .route("/api/models", get(models::web_models))
        .route("/v1/models", get(models::api_models))
        .route("/api/chats", get(chat::list).post(chat::create))
        .route("/api/chats/{id}", patch(chat::rename).delete(chat::remove))
        .route(
            "/api/chats/{id}/messages",
            get(chat::messages).post(inference::chat_send),
        )
        .route("/api/playground", post(inference::playground))
        .route("/v1/chat/completions", post(inference::developer))
        .route("/api/usage", get(billing::web_usage))
        .route("/v1/usage", get(billing::api_usage))
        .route("/api/admin/beta", get(crate::beta::status).post(crate::beta::change))
        .route("/api/admin/users", get(billing::users))
        .route("/api/admin/grants", post(billing::grant))
        .route(
            "/api/admin/models",
            get(models::admin_list).post(models::publish),
        )
        .route("/api/admin/discovery", get(models::discover_admin))
        .route("/api/admin/catalog", get(catalog::admin_catalog))
        .route("/api/admin/catalog/activate", post(catalog::activate))
        .route("/api/admin/adjustments", post(billing::adjust))
        .route("/api/admin/health", get(billing::admin_health))
        .route("/api/admin/incidents", get(billing::incidents))
        .route("/api/admin/incidents/{id}", post(billing::clear_incident))
        .route("/api/admin/reconciliation", get(billing::reconciliation))
        .route("/api/admin/reconciliation/{id}", post(billing::reconcile))
        .layer(DefaultBodyLimit::max(2 * 1024 * 1024))
        .layer(
            CorsLayer::new()
                .allow_origin(origin)
                .allow_methods([
                    axum::http::Method::GET,
                    axum::http::Method::POST,
                    axum::http::Method::PATCH,
                    axum::http::Method::DELETE,
                ])
                .allow_headers([
                    header::AUTHORIZATION,
                    header::CONTENT_TYPE,
                    header::HeaderName::from_static("idempotency-key"),
                ]),
        )
        .with_state(s)
}
