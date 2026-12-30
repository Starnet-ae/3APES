//! Usage reporting: account-wide website views, key-scoped API views.
use crate::{auth, App, Result};
use axum::{extract::State, http::HeaderMap, Json};
use serde_json::{json, Value};
use sqlx::Row;

pub(super) fn exec_json(r: &sqlx::sqlite::SqliteRow) -> Value {
    json!({"id":r.get::<String,_>("id"),"model":r.get::<String,_>("alias"),"status":r.get::<String,_>("status"),"reserved":r.get::<i64,_>("reserved"),"input_tokens":r.get::<Option<i64>,_>("input_tokens"),"output_tokens":r.get::<Option<i64>,_>("output_tokens"),"charge":r.get::<Option<i64>,_>("charge"),"receipt":r.get::<Option<String>,_>("receipt"),"created_at":r.get::<i64,_>("created_at")})
}
// The legacy daily array remains available for API clients. Attribution is a
// separate durable rollup, scoped to the exact key for developer credentials.
async fn usage(s: &App, a: auth::Identity) -> Result<Json<Value>> {
    if crate::beta::active(s) {return crate::beta::usage(s,&a).await}
    let mut tx = s.db.begin().await?;
    let w = sqlx::query("SELECT balance,reserved FROM wallets WHERE user_id=?")
        .bind(&a.user)
        .fetch_one(&mut *tx)
        .await?;
    let key = a.key.as_deref();
    let rows = sqlx::query("SELECT e.*,m.name AS model_name,k.name AS key_name FROM executions e JOIN models m ON m.alias=e.alias LEFT JOIN api_keys k ON k.id=e.key_id AND k.user_id=e.user_id WHERE e.user_id=? AND (? IS NULL OR e.key_id=?) ORDER BY e.created_at DESC,e.id DESC LIMIT 200")
        .bind(&a.user).bind(key).bind(key).fetch_all(&mut *tx).await?;
    let d = if key.is_some() {
        Vec::new()
    } else {
        sqlx::query("SELECT * FROM daily_usage WHERE user_id=? ORDER BY day DESC LIMIT 365")
            .bind(&a.user)
            .fetch_all(&mut *tx)
            .await?
    };
    let attributed = sqlx::query("SELECT d.*,m.name AS model_name,k.name AS key_name FROM daily_usage_attribution d LEFT JOIN models m ON m.alias=d.alias LEFT JOIN api_keys k ON k.id=d.key_id AND k.user_id=d.user_id WHERE d.user_id=? AND d.day>=date('now','-364 days') AND (? IS NULL OR d.key_id=?) ORDER BY d.day DESC,d.alias,d.source,d.key_id")
        .bind(&a.user).bind(key).bind(key).fetch_all(&mut *tx).await?;
    tx.commit().await?;
    let requests: Vec<Value> = rows
        .iter()
        .map(|r| {
            let mut v = exec_json(r);
            v["source"] = json!(r.get::<String, _>("source"));
            v["key_id"] = json!(r.get::<Option<String>, _>("key_id"));
            v["key_name"] = json!(r.get::<Option<String>, _>("key_name"));
            v["model_name"] = json!(r.get::<String, _>("model_name"));
            v
        })
        .collect();
    let daily: Vec<Value> = d.iter().map(|r| json!({
        "day": r.get::<String,_>("day"), "model": r.get::<String,_>("alias"),
        "requests": r.get::<i64,_>("requests"), "input_tokens": r.get::<i64,_>("input_tokens"),
        "output_tokens": r.get::<i64,_>("output_tokens"), "charge": r.get::<i64,_>("charge")
    })).collect();
    let daily_attribution: Vec<Value> = attributed.iter().map(|r| json!({
        "day": r.get::<String,_>("day"), "model": r.get::<String,_>("alias"),
        "model_name": r.get::<Option<String>,_>("model_name"),
        "source": r.get::<String,_>("source"), "key_id": r.get::<String,_>("key_id"),
        "key_name": r.get::<Option<String>,_>("key_name"),
        "requests": r.get::<i64,_>("requests"), "input_tokens": r.get::<i64,_>("input_tokens"),
        "output_tokens": r.get::<i64,_>("output_tokens"), "charge": r.get::<i64,_>("charge")
    })).collect();
    Ok(Json(json!({
        "balance": w.get::<i64,_>("balance"), "reserved": w.get::<i64,_>("reserved"),
        "requests": requests, "daily": daily, "daily_attribution": daily_attribution
    })))
}
pub async fn web_usage(State(s): State<App>, h: HeaderMap) -> Result<Json<Value>> {
    usage(&s, auth::web(&s, &h).await?).await
}
pub async fn api_usage(State(s): State<App>, h: HeaderMap) -> Result<Json<Value>> {
    usage(&s, auth::api(&s, &h).await?).await
}
