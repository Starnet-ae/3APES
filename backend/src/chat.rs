//! Website chat ownership, history and conversation management.
use crate::{auth, id, App, Error, Result};
use axum::{
    extract::{Path, State},
    http::HeaderMap,
    Json,
};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::Row;
#[derive(Deserialize)]
pub struct Title {
    title: String,
}
fn title(t: String) -> Result<String> {
    let t = t.trim().to_string();
    if t.is_empty() || t.chars().count() > 120 {
        return Err(Error::bad("Title must be 1–120 characters"));
    }
    Ok(t)
}
pub async fn list(State(s): State<App>, h: HeaderMap) -> Result<Json<Value>> {
    let a = auth::web(&s, &h).await?;
    let rows = sqlx::query(
        "SELECT id,title,updated_at,busy FROM chats WHERE user_id=? ORDER BY updated_at DESC",
    )
    .bind(a.user)
    .fetch_all(&s.db)
    .await?;
    Ok(Json(json!(rows.iter().map(|r|json!({"id":r.get::<String,_>("id"),"title":r.get::<String,_>("title"),"updated_at":r.get::<i64,_>("updated_at"),"busy":r.get::<Option<String>,_>("busy").is_some()})).collect::<Vec<_>>() )))
}
pub async fn create(
    State(s): State<App>,
    h: HeaderMap,
    Json(b): Json<Title>,
) -> Result<Json<Value>> {
    let a = auth::web(&s, &h).await?;
    let i = id();
    let t = title(b.title)?;
    sqlx::query("INSERT INTO chats(id,user_id,title) VALUES(?,?,?)")
        .bind(&i)
        .bind(a.user)
        .bind(&t)
        .execute(&s.db)
        .await?;
    Ok(Json(json!({"id":i,"title":t})))
}
pub async fn rename(
    State(s): State<App>,
    h: HeaderMap,
    Path(i): Path<String>,
    Json(b): Json<Title>,
) -> Result<Json<Value>> {
    let a = auth::web(&s, &h).await?;
    let n = sqlx::query("UPDATE chats SET title=?,updated_at=unixepoch() WHERE id=? AND user_id=?")
        .bind(title(b.title)?)
        .bind(i)
        .bind(a.user)
        .execute(&s.db)
        .await?
        .rows_affected();
    if n == 0 {
        return Err(Error::missing());
    }
    Ok(Json(json!({"ok":true})))
}
pub async fn remove(
    State(s): State<App>,
    h: HeaderMap,
    Path(i): Path<String>,
) -> Result<Json<Value>> {
    let a = auth::web(&s, &h).await?;
    let n = sqlx::query("DELETE FROM chats WHERE id=? AND user_id=? AND busy IS NULL")
        .bind(i)
        .bind(a.user)
        .execute(&s.db)
        .await?
        .rows_affected();
    if n == 0 {
        return Err(Error::conflict("Chat unavailable or has an active request"));
    }
    Ok(Json(json!({"ok":true})))
}
pub async fn messages(
    State(s): State<App>,
    h: HeaderMap,
    Path(i): Path<String>,
) -> Result<Json<Value>> {
    let a = auth::web(&s, &h).await?;
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM chats WHERE id=? AND user_id=?")
        .bind(&i)
        .bind(a.user)
        .fetch_one(&s.db)
        .await?;
    if n == 0 {
        return Err(Error::missing());
    }
    let rows = sqlx::query(
        "SELECT id,request_id,role,content,status,seq FROM messages WHERE chat_id=? ORDER BY seq",
    )
    .bind(i)
    .fetch_all(&s.db)
    .await?;
    Ok(Json(json!(rows.iter().map(|r|json!({"id":r.get::<String,_>("id"),"request_id":r.get::<String,_>("request_id"),"role":r.get::<String,_>("role"),"content":r.get::<String,_>("content"),"status":r.get::<String,_>("status"),"seq":r.get::<i64,_>("seq")})).collect::<Vec<_>>() )))
}
