use crate::core::{self, AppError, Result, State};
use argon2::{password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString}, Argon2};
use axum::{extract::State as AxState, http::{header, HeaderMap,StatusCode}, Json};
use rand::rngs::OsRng;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::FromRow;
use std::env;

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct User { pub id:String, pub email:String, pub role:String, pub disabled:i64 }
#[derive(Clone,Debug)]
pub struct ApiPrincipal { pub user: User, pub key_id: String }
#[derive(Deserialize)]
pub struct Credentials { pub email:String, pub password:String }
#[derive(Serialize)]
pub struct LoginReply { pub token: String, pub email:String, pub role:String }
#[derive(Deserialize)]
pub struct KeyCreate { pub label:String, pub expires_at:Option<i64> }

fn bearer(headers:&HeaderMap)->Result<&str> {
    headers.get(header::AUTHORIZATION)
        .and_then(|v|v.to_str().ok())
        .and_then(|v|v.strip_prefix("Bearer "))
        .filter(|s|!s.is_empty())
        .ok_or_else(AppError::unauthorized)
}
fn password_hash(p:&str)->Result<String> {
    let salt=SaltString::generate(&mut OsRng);
    Argon2::default().hash_password(p.as_bytes(),&salt)
        .map(|h|h.to_string()).map_err(|_|AppError::internal())
}
fn verify_password(p:&str,hash:&str)->bool {
    PasswordHash::new(hash).ok().map(|parsed| Argon2::default().verify_password(p.as_bytes(),&parsed).is_ok()).unwrap_or(false)
}
fn valid_email(s:&str)->bool { s.contains('@') && !s.contains(' ') && s.len()<=254 && s.len()>=3 }

// Website sessions are NOT accepted at Developer API routes.
pub async fn require_session(s:&State,h:&HeaderMap)->Result<User> {
    let token=bearer(h)?;
    if !token.starts_with("ss_") { return Err(AppError::unauthorized()) }
    let user=sqlx::query_as::<_,User>("SELECT u.id,u.email,u.role,u.disabled FROM users u JOIN sessions t ON t.user_id=u.id WHERE t.token_hash=? AND t.expires_at>? AND u.disabled=0")
        .bind(core::hash(token)).bind(core::now()).fetch_optional(&s.db).await?;
    user.ok_or_else(AppError::unauthorized)
}
// Developer API keys are NOT accepted for website / admin / key-management endpoints.
pub async fn require_api_key(s:&State,h:&HeaderMap)->Result<ApiPrincipal> {
    let token=bearer(h)?;
    if !token.starts_with("3a_") { return Err(AppError::unauthorized()) }
    let row:Option<(String,String,String,i64,String)>=sqlx::query_as(
        "SELECT u.id,u.email,u.role,u.disabled,k.id FROM users u JOIN api_keys k ON k.user_id=u.id WHERE k.key_hash=? AND k.revoked_at IS NULL AND (k.expires_at IS NULL OR k.expires_at>?) AND u.disabled=0"
    ).bind(core::hash(token)).bind(core::now()).fetch_optional(&s.db).await?;
    let (id,email,role,disabled,key_id)=row.ok_or_else(AppError::unauthorized)?;
    sqlx::query("UPDATE api_keys SET last_used_at=? WHERE id=?").bind(core::now()).bind(&key_id).execute(&s.db).await?;
    Ok(ApiPrincipal{user:User{id,email,role,disabled},key_id})
}
pub fn require_admin(user:&User)->Result<()> {
    if user.role!="admin" { Err(AppError::forbidden()) } else { Ok(()) }
}

pub async fn register(AxState(s):AxState<State>,Json(input):Json<Credentials>)->Result<Json<Value>> {
    if !s.cfg.signup_enabled { return Err(AppError::forbidden()) }
    let email=input.email.trim().to_lowercase();
    if !valid_email(&email) || !(12..=128).contains(&input.password.len()) { return Err(AppError::bad()) }
    let pw=input.password;
    let hashed=tokio::task::spawn_blocking(move||password_hash(&pw)).await.map_err(|_|AppError::internal())??;
    let uid=core::id();let mut tx=s.db.begin().await?;
    let inserted=sqlx::query("INSERT INTO users(id,email,password_hash,role,created_at) VALUES(?,?,?,'user',?)")
        .bind(&uid).bind(&email).bind(hashed).bind(core::now()).execute(&mut *tx).await;
    if let Err(e)=inserted {return Err(if let sqlx::Error::Database(ref db)=e {if db.is_unique_violation(){AppError::new(StatusCode::CONFLICT,"email_exists","Account already exists")}else{e.into()}}else{e.into()})}
    sqlx::query("INSERT INTO wallets(user_id) VALUES(?)").bind(&uid).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(Json(json!({"created":true})))
}
pub async fn login(AxState(s):AxState<State>,Json(input):Json<Credentials>)->Result<Json<LoginReply>> {
    let email=input.email.trim().to_lowercase();
    let found:Option<(String,String,String,i64)>=sqlx::query_as("SELECT id,password_hash,role,disabled FROM users WHERE email=?")
        .bind(&email).fetch_optional(&s.db).await?;
    let (id,hash,role,disabled)=found.ok_or_else(AppError::unauthorized)?;
    if disabled!=0 {return Err(AppError::unauthorized())}
    let password=input.password;
    let valid=tokio::task::spawn_blocking(move||verify_password(&password,&hash)).await.map_err(|_|AppError::internal())?;
    if !valid {return Err(AppError::unauthorized())}
    let token=core::secret("ss_");
    sqlx::query("INSERT INTO sessions(token_hash,user_id,expires_at,created_at) VALUES(?,?,?,?)")
        .bind(core::hash(&token)).bind(id).bind(core::now()+12*3600).bind(core::now()).execute(&s.db).await?;
    Ok(Json(LoginReply{token,email,role}))
}
pub async fn me(AxState(s):AxState<State>,h:HeaderMap)->Result<Json<Value>> {
    let u=require_session(&s,&h).await?;
    Ok(Json(json!({"id":u.id,"email":u.email,"role":u.role})))
}
pub async fn logout(AxState(s):AxState<State>,h:HeaderMap)->Result<Json<Value>> {
    require_session(&s,&h).await?;
    sqlx::query("DELETE FROM sessions WHERE token_hash=?").bind(core::hash(bearer(&h)?)).execute(&s.db).await?;
    Ok(Json(json!({"ok":true})))
}
pub async fn list_keys(AxState(s):AxState<State>,h:HeaderMap)->Result<Json<Value>> {
    let u=require_session(&s,&h).await?;
    let rows=sqlx::query_as::<_,(String,String,String,i64,Option<i64>,Option<i64>,Option<i64>)>(
        "SELECT id,label,prefix,created_at,expires_at,revoked_at,last_used_at FROM api_keys WHERE user_id=? ORDER BY created_at DESC")
        .bind(u.id).fetch_all(&s.db).await?;
    Ok(Json(json!({"keys":rows.iter().map(|(id,label,prefix,created_at,expires_at,revoked_at,last_used_at)|json!({"id":id,"label":label,"prefix":prefix,"created_at":created_at,"expires_at":expires_at,"revoked_at":revoked_at,"last_used_at":last_used_at})).collect::<Vec<_>>()})))
}
pub async fn create_key(AxState(s):AxState<State>,h:HeaderMap,Json(input):Json<KeyCreate>)->Result<Json<Value>> {
    let u=require_session(&s,&h).await?;
    if input.label.is_empty() || input.label.len()>80 || input.expires_at.is_some_and(|x|x<=core::now()) {return Err(AppError::bad())}
    let key=core::secret("3a_");let key_id=core::id();
    sqlx::query("INSERT INTO api_keys(id,user_id,label,prefix,key_hash,created_at,expires_at) VALUES(?,?,?,?,?,?,?)")
        .bind(&key_id).bind(u.id).bind(input.label).bind(&key[..12]).bind(core::hash(&key)).bind(core::now()).bind(input.expires_at)
        .execute(&s.db).await?;
    Ok(Json(json!({"id":key_id,"key":key})))
}
pub async fn revoke_key(AxState(s):AxState<State>,h:HeaderMap,axum::extract::Path(key_id):axum::extract::Path<String>)->Result<Json<Value>> {
    let u=require_session(&s,&h).await?;
    let affected=sqlx::query("UPDATE api_keys SET revoked_at=? WHERE id=? AND user_id=? AND revoked_at IS NULL")
        .bind(core::now()).bind(key_id).bind(u.id).execute(&s.db).await?.rows_affected();
    if affected==0 {return Err(AppError::not_found())}
    Ok(Json(json!({"revoked":true})))
}
// Explicit administrator bootstrap: requires both credentials. Never auto-promote based on email alone.
pub async fn bootstrap_admin(db:&sqlx::SqlitePool)->Result<()> {
    let email=env::var("BOOTSTRAP_ADMIN_EMAIL").unwrap_or_default().trim().to_lowercase();
    let password=env::var("BOOTSTRAP_ADMIN_PASSWORD").unwrap_or_default();
    if email.is_empty() && password.is_empty() {return Ok(())}
    if !valid_email(&email) || password.len()<12 {return Err(AppError::bad())}
    let existing:Option<i64>=sqlx::query_scalar("SELECT 1 FROM users WHERE role='admin' LIMIT 1").fetch_optional(db).await?;
    if existing.is_some() {return Ok(())}
    let existing_email:Option<i64>=sqlx::query_scalar("SELECT 1 FROM users WHERE email=?").bind(&email).fetch_optional(db).await?;
    if existing_email.is_some() {return Err(AppError::conflict())}
    let hashed=tokio::task::spawn_blocking(move||password_hash(&password)).await.map_err(|_|AppError::internal())??;
    let uid=core::id();let mut tx=db.begin().await?;
    sqlx::query("INSERT INTO users(id,email,password_hash,role,created_at) VALUES(?,?,?,'admin',?)")
        .bind(&uid).bind(email).bind(hashed).bind(core::now()).execute(&mut *tx).await?;
    sqlx::query("INSERT INTO wallets(user_id) VALUES(?)").bind(uid).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(())
}
