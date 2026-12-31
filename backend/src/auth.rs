//! Authentication, credential isolation, account and API-key management.
use crate::{envval, id, now, App, Error, Result};
use argon2::{
    password_hash::{rand_core::OsRng, PasswordHash, SaltString},
    Argon2, PasswordHasher, PasswordVerifier,
};
use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    Json,
};
use rand::RngCore;
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use sqlx::Row;
use std::time::Duration;

#[derive(Clone, Debug)]
pub struct Identity {
    pub user: String,
    pub key: Option<String>,
    pub admin: bool,
}
fn digest(s: &str) -> String {
    hex::encode(Sha256::digest(s.as_bytes()))
}
pub(crate) fn secret(prefix: &str) -> String {
    let mut b = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut b);
    format!("{prefix}{}", hex::encode(b))
}
fn unauthorized() -> Error {
    Error(
        StatusCode::UNAUTHORIZED,
        "unauthorized",
        "Invalid or expired credential",
    )
}
fn token(h: &HeaderMap) -> Result<&str> {
    h.get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .filter(|v| v.len() <= 128)
        .ok_or_else(unauthorized)
}
pub async fn web(s: &App, h: &HeaderMap) -> Result<Identity> {
    let t = token(h)?;
    if !t.starts_with("ss_") {
        return Err(unauthorized());
    }
    let r=sqlx::query("SELECT u.id,u.role,s.pop_key FROM sessions s JOIN users u ON u.id=s.user_id WHERE s.hash=? AND s.expires>?").bind(digest(t)).bind(now()).fetch_optional(&s.db).await?.ok_or_else(unauthorized)?;
    let key: Option<String> = r.get("pop_key");
    if s.security.is_none() && key.is_some() {
        return Err(unauthorized());
    }
    if s.security.is_some() {
        let proof = h.get("x-3apes-verified-pop").and_then(|v| v.to_str().ok());
        if key.is_none() || key.as_deref() != proof {
            return Err(unauthorized());
        }
    }
    crate::beta::allowed(s, r.get("id")).await?;
    Ok(Identity {
        user: r.get("id"),
        key: None,
        admin: r.get::<String, _>("role") == "admin",
    })
}
pub async fn api(s: &App, h: &HeaderMap) -> Result<Identity> {
    if s.security
        .as_ref()
        .is_some_and(|sec| !s.cfg.developer_tls || !sec.valid())
    {
        return Err(unauthorized());
    }
    let t = token(h)?;
    if !t.starts_with("3a_") {
        return Err(unauthorized());
    }
    let r=sqlx::query("SELECT id,user_id FROM api_keys WHERE hash=? AND revoked_at IS NULL AND (expires IS NULL OR expires>?)").bind(digest(t)).bind(now()).fetch_optional(&s.db).await?.ok_or_else(unauthorized)?;
    let u: String = r.get("user_id");
    crate::beta::allowed(s, &u).await?;
    if crate::beta::active(s) {
        let role: String = sqlx::query_scalar("SELECT role FROM users WHERE id=?")
            .bind(&u)
            .fetch_one(&s.db)
            .await?;
        if role != "admin" {
            return Err(Error::denied());
        }
    }
    Ok(Identity {
        user: u,
        key: Some(r.get("id")),
        admin: false,
    })
}
pub async fn admin(s: &App, h: &HeaderMap) -> Result<Identity> {
    let a = web(s, h).await?;
    if !a.admin {
        return Err(Error::denied());
    }
    Ok(a)
}
fn email(v: &str) -> Result<String> {
    let e = v.trim().to_lowercase();
    if e.len() > 254 || e.len() < 3 || !e.contains('@') || e.chars().any(char::is_whitespace) {
        return Err(Error::bad("Invalid email"));
    }
    Ok(e)
}
fn password(v: &str) -> Result<()> {
    if !(12..=256).contains(&v.len()) {
        return Err(Error::bad("Password must be 12–256 bytes"));
    }
    Ok(())
}
pub(crate) async fn hash_password(p: String) -> Result<String> {
    tokio::task::spawn_blocking(move || {
        Argon2::default()
            .hash_password(p.as_bytes(), &SaltString::generate(&mut OsRng))
            .map(|h| h.to_string())
            .map_err(|_| Error::internal())
    })
    .await
    .map_err(|_| Error::internal())?
}
async fn throttle(s: &App, category: &str, e: &str) -> Result<()> {
    let window = now() / 300;
    let mut tx = s.db.begin().await?;
    for (subject, limit) in [
        ("global".to_owned(), 100i64),
        (format!("subject:{}", digest(e)), 5i64),
    ] {
        let n=sqlx::query("INSERT INTO auth_windows(category,subject,window,attempts) VALUES(?,?,?,1) ON CONFLICT(category,subject,window) DO UPDATE SET attempts=attempts+1 WHERE attempts<?").bind(category).bind(subject).bind(window).bind(limit).execute(&mut *tx).await?.rows_affected();
        if n != 1 {
            return Err(Error(
                StatusCode::TOO_MANY_REQUESTS,
                "rate_limited",
                "Try again later",
            ));
        }
    }
    tx.commit().await?;
    Ok(())
}
#[derive(Deserialize)]
pub struct Credentials {
    email: String,
    password: String,
}
async fn insert_user(s: &App, e: String, p: String, role: &str) -> Result<String> {
    password(&p)?;
    let hash = hash_password(p).await?;
    let u = id();
    let mut tx = s.db.begin().await?;
    let n=sqlx::query("INSERT INTO users(id,email,password_hash,role) VALUES(?,?,?,?) ON CONFLICT(email) DO NOTHING").bind(&u).bind(e).bind(hash).bind(role).execute(&mut *tx).await?.rows_affected();
    if n != 1 {
        return Err(Error::conflict("Account already exists"));
    }
    sqlx::query("INSERT INTO wallets(user_id) VALUES(?)")
        .bind(&u)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(u)
}
async fn new_session(s: &App, u: &str, h: &HeaderMap) -> Result<Json<Value>> {
    let pop = h.get("x-3apes-verified-pop").and_then(|v| v.to_str().ok());
    if s.security.is_some() && pop.is_none() {
        return Err(unauthorized());
    }
    let t = secret("ss_");
    sqlx::query("INSERT INTO sessions(hash,user_id,expires,pop_key) VALUES(?,?,?,?)")
        .bind(digest(&t))
        .bind(u)
        .bind(now() + 86400)
        .bind(if s.security.is_some() { pop } else { None })
        .execute(&s.db)
        .await?;
    Ok(Json(json!({"token":t,"expires_in":86400})))
}
pub async fn bootstrap(s: &App) -> anyhow::Result<()> {
    let e = envval("BOOTSTRAP_ADMIN_EMAIL", "");
    let p = if s.security.is_some() {
        crate::read_secret("BOOTSTRAP_ADMIN_PASSWORD_FILE").unwrap_or_default()
    } else {
        envval("BOOTSTRAP_ADMIN_PASSWORD", "")
    };
    if e.is_empty() && p.is_empty() {
        return Ok(());
    }
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users WHERE role='admin'")
        .fetch_one(&s.db)
        .await?;
    if n == 0 {
        let e = email(&e).map_err(|_| anyhow::anyhow!("invalid admin email"))?;
        insert_user(s, e, p, "admin")
            .await
            .map_err(|_| anyhow::anyhow!("admin bootstrap failed"))?;
    }
    Ok(())
}
pub async fn register(
    State(s): State<App>,
    h: HeaderMap,
    Json(b): Json<Credentials>,
) -> Result<Json<Value>> {
    if !s.cfg.signup {
        return Err(Error::denied());
    }
    let e = email(&b.email)?;
    throttle(&s, "register", &e).await?;
    let u = insert_user(&s, e, b.password, "user").await?;
    new_session(&s, &u, &h).await
}
pub async fn login(
    State(s): State<App>,
    h: HeaderMap,
    Json(b): Json<Credentials>,
) -> Result<Json<Value>> {
    let e = email(&b.email)?;
    throttle(&s, "login", &e).await?;
    password(&b.password).map_err(|_| unauthorized())?;
    let row = sqlx::query("SELECT id,password_hash FROM users WHERE email=?")
        .bind(e)
        .fetch_optional(&s.db)
        .await?;
    let (u, hash) = if let Some(r) = row {
        (
            Some(r.get::<String, _>("id")),
            r.get::<String, _>("password_hash"),
        )
    } else {
        (
            None,
            hash_password("dummy-password-never-valid".into()).await?,
        )
    };
    let valid = tokio::task::spawn_blocking(move || {
        PasswordHash::new(&hash)
            .map(|h| {
                Argon2::default()
                    .verify_password(b.password.as_bytes(), &h)
                    .is_ok()
            })
            .unwrap_or(false)
    })
    .await
    .map_err(|_| Error::internal())?;
    if !valid {
        return Err(unauthorized());
    }
    let u = u.ok_or_else(unauthorized)?;
    crate::beta::allowed(&s, &u).await?;
    new_session(&s, &u, &h).await
}
pub async fn logout(State(s): State<App>, h: HeaderMap) -> Result<Json<Value>> {
    web(&s, &h).await?;
    sqlx::query("DELETE FROM sessions WHERE hash=?")
        .bind(digest(token(&h)?))
        .execute(&s.db)
        .await?;
    Ok(Json(json!({"ok":true})))
}
pub async fn session(State(s): State<App>, h: HeaderMap) -> Result<Json<Value>> {
    let a = web(&s, &h).await?;
    let r=sqlx::query("SELECT u.email,w.balance,w.reserved FROM users u JOIN wallets w ON w.user_id=u.id WHERE u.id=?").bind(&a.user).fetch_one(&s.db).await?;
    let mut remaining = None;
    if crate::beta::active(&s) && !a.admin {
        remaining=sqlx::query_scalar::<_,i64>("SELECT max(0,allowance-(SELECT count(*) FROM beta_attempts WHERE owner=guest)) FROM beta_scope WHERE guest=?").bind(&a.user).fetch_optional(&s.db).await?;
    }
    Ok(Json(
        json!({"remaining":remaining,"id":a.user,"email":r.get::<String,_>("email"),"admin":a.admin,"balance":r.get::<i64,_>("balance"),"reserved":r.get::<i64,_>("reserved")}),
    ))
}
#[derive(Deserialize)]
pub struct Forgot {
    email: String,
}
pub async fn forgot(State(s): State<App>, Json(b): Json<Forgot>) -> Result<Json<Value>> {
    let e = email(&b.email)?;
    throttle(&s, "reset", &e).await?;
    if !s.cfg.mail_key.is_empty() && !s.cfg.mail_from.is_empty() {
        if let Some(u) = sqlx::query_scalar::<_, String>("SELECT id FROM users WHERE email=?")
            .bind(&e)
            .fetch_optional(&s.db)
            .await?
        {
            let t = secret("reset_");
            let mut tx = s.db.begin().await?;
            sqlx::query("DELETE FROM reset_tokens WHERE user_id=?")
                .bind(&u)
                .execute(&mut *tx)
                .await?;
            sqlx::query("INSERT INTO reset_tokens VALUES(?,?,?)")
                .bind(digest(&t))
                .bind(&u)
                .bind(now() + 1200)
                .execute(&mut *tx)
                .await?;
            tx.commit().await?;
            let url = format!("{}/#reset={}", s.cfg.origin, t);
            let client = s.http.clone();
            let key = s.cfg.mail_key.clone();
            let from = s.cfg.mail_from.clone();
            tokio::spawn(async move {
                let _=client.post("https://api.resend.com/emails").bearer_auth(key).timeout(Duration::from_secs(20)).json(&json!({"from":from,"to":[e],"subject":"Reset your 3apes password","text":format!("Reset your password (valid 20 minutes): {url}")})).send().await;
            });
        }
    }
    Ok(Json(
        json!({"message":"If eligible, a reset email will be sent."}),
    ))
}
#[derive(Deserialize)]
pub struct Reset {
    token: String,
    password: String,
}
pub async fn reset(State(s): State<App>, Json(b): Json<Reset>) -> Result<Json<Value>> {
    throttle(&s, "reset-confirm", &digest(&b.token)).await?;
    password(&b.password)?;
    let hash = hash_password(b.password).await?;
    let mut tx = s.db.begin().await?;
    let u: Option<String> =
        sqlx::query_scalar("DELETE FROM reset_tokens WHERE hash=? AND expires>? RETURNING user_id")
            .bind(digest(&b.token))
            .bind(now())
            .fetch_optional(&mut *tx)
            .await?;
    let u = u.ok_or_else(|| Error::bad("Invalid or expired reset token"))?;
    sqlx::query("UPDATE users SET password_hash=? WHERE id=?")
        .bind(hash)
        .bind(&u)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM sessions WHERE user_id=?")
        .bind(&u)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM reset_tokens WHERE user_id=?")
        .bind(&u)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(Json(json!({"ok":true})))
}
pub async fn keys(State(s): State<App>, h: HeaderMap) -> Result<Json<Value>> {
    let a = web(&s, &h).await?;
    if crate::beta::active(&s) && !a.admin {
        return Err(Error::denied());
    }
    let rows=sqlx::query("SELECT id,name,prefix,created_at,expires,revoked_at FROM api_keys WHERE user_id=? ORDER BY created_at DESC").bind(a.user).fetch_all(&s.db).await?;
    Ok(Json(json!(rows.iter().map(|r|json!({"id":r.get::<String,_>("id"),"name":r.get::<String,_>("name"),"prefix":r.get::<String,_>("prefix"),"created_at":r.get::<i64,_>("created_at"),"expires":r.get::<Option<i64>,_>("expires"),"revoked_at":r.get::<Option<i64>,_>("revoked_at")})).collect::<Vec<_>>() )))
}
#[derive(Deserialize)]
pub struct KeyBody {
    name: String,
    expires_days: Option<i64>,
}
pub async fn create_key(
    State(s): State<App>,
    h: HeaderMap,
    Json(b): Json<KeyBody>,
) -> Result<Json<Value>> {
    let a = web(&s, &h).await?;
    if crate::beta::active(&s) && !a.admin {
        return Err(Error::denied());
    }
    if b.name.trim().is_empty()
        || b.name.len() > 80
        || b.expires_days.is_some_and(|x| !(1..=365).contains(&x))
    {
        return Err(Error::bad("Invalid key settings"));
    }
    let k = secret("3a_");
    let i = id();
    sqlx::query("INSERT INTO api_keys(id,user_id,name,hash,prefix,expires) VALUES(?,?,?,?,?,?)")
        .bind(&i)
        .bind(a.user)
        .bind(b.name)
        .bind(digest(&k))
        .bind(&k[..11])
        .bind(b.expires_days.map(|d| now() + d * 86400))
        .execute(&s.db)
        .await?;
    Ok(Json(json!({"id":i,"key":k})))
}
pub async fn revoke_key(
    State(s): State<App>,
    h: HeaderMap,
    Path(k): Path<String>,
) -> Result<Json<Value>> {
    let a = web(&s, &h).await?;
    if crate::beta::active(&s) && !a.admin {
        return Err(Error::denied());
    }
    let n = sqlx::query("UPDATE api_keys SET revoked_at=? WHERE id=? AND user_id=?")
        .bind(now())
        .bind(k)
        .bind(a.user)
        .execute(&s.db)
        .await?
        .rows_affected();
    if n == 0 {
        return Err(Error::missing());
    }
    Ok(Json(json!({"ok":true})))
}
