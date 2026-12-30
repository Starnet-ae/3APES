//! Invite-only access. Trial attempts are separate from the financial ledger.
use crate::{auth, App, Error, Result};
use axum::{extract::State, http::HeaderMap, Json};
use serde_json::{json, Value};
use sqlx::{Row, SqlitePool};
pub fn active(s: &App) -> bool {
    s.provider.as_ref().is_some_and(|p| p.trial())
}
pub async fn init(db: &SqlitePool) -> Result<()> {
    sqlx::raw_sql("CREATE TABLE IF NOT EXISTS beta_scope(slot INTEGER PRIMARY KEY CHECK(slot=1),guest TEXT REFERENCES users(id),allowance INTEGER NOT NULL CHECK(allowance BETWEEN 0 AND 10000),enabled INTEGER NOT NULL);
 INSERT OR IGNORE INTO beta_scope VALUES(1,NULL,0,1);
 CREATE TABLE IF NOT EXISTS beta_attempts(id TEXT PRIMARY KEY,owner TEXT NOT NULL REFERENCES users(id),chat TEXT,idem TEXT NOT NULL,sid TEXT NOT NULL,ts INTEGER NOT NULL DEFAULT(unixepoch()),receipt TEXT UNIQUE,key_id TEXT,source TEXT NOT NULL,i INTEGER,o INTEGER,UNIQUE(owner,idem));").execute(db).await?;
    Ok(())
}
pub async fn member(db: &SqlitePool, u: &str) -> Result<bool> {
    Ok(sqlx::query_scalar::<_,i64>("SELECT count(*) FROM users WHERE id=? AND (role='admin' OR id=(SELECT guest FROM beta_scope WHERE slot=1))").bind(u).fetch_one(db).await?==1)
}
pub async fn allowed(s: &App, u: &str) -> Result<()> {
    if active(s) && !member(&s.db, u).await? {
        return Err(Error::denied());
    }
    if u.starts_with("guest-") && !active(s) {
        return Err(Error::denied());
    }
    Ok(())
}
pub async fn enabled(db: &SqlitePool) -> Result<bool> {
    Ok(
        sqlx::query_scalar::<_, i64>("SELECT enabled FROM beta_scope WHERE slot=1")
            .fetch_one(db)
            .await?
            == 1,
    )
}
async fn view(db: &SqlitePool) -> Result<Value> {
    let r=sqlx::query("SELECT b.*,u.email,(SELECT count(*) FROM beta_attempts WHERE owner=b.guest) used FROM beta_scope b LEFT JOIN users u ON u.id=b.guest WHERE b.slot=1").fetch_one(db).await?;
    Ok(
        json!({"email":r.get::<Option<String>,_>("email"),"guest":r.get::<Option<String>,_>("guest"),"used":r.get::<i64,_>("used"),"allowance":r.get::<i64,_>("allowance"),"enabled":r.get::<i64,_>("enabled")==1}),
    )
}
pub async fn status(State(s): State<App>, h: HeaderMap) -> Result<Json<Value>> {
    auth::admin(&s, &h).await?;
    if !active(&s) {
        return Err(Error::denied());
    }
    Ok(Json(view(&s.db).await?))
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Change {
    action: String,
    guest: Option<String>,
    allowance: Option<i64>,
}
pub async fn change(
    State(s): State<App>,
    h: HeaderMap,
    Json(b): Json<Change>,
) -> Result<Json<Value>> {
    auth::admin(&s, &h).await?;
    if !active(&s) || s.cfg.signup {
        return Err(Error::denied());
    }
    Ok(Json(edit(&s.db, b).await?))
}
async fn edit(db: &SqlitePool, b: Change) -> Result<Value> {
    let limit = b.allowance.unwrap_or(0);
    if !(0..=10000).contains(&limit) {
        return Err(Error::bad("Use 0 to 10000 attempts"));
    }
    let mut secret = None;
    let mut tx = db.begin().await?;
    let n = match b.action.as_str() {
        "issue" if limit > 0 && b.guest.is_none() => {
            let id = format!("guest-{}", crate::id());
            let email = format!("{}@3apes.invalid", &id[..19]);
            let pass = auth::secret("test_");
            let hash = auth::hash_password(pass.clone()).await?;
            sqlx::query("INSERT INTO users(id,email,password_hash,role) VALUES(?,?,?,'user')")
                .bind(&id)
                .bind(&email)
                .bind(hash)
                .execute(&mut *tx)
                .await?;
            sqlx::query("INSERT INTO wallets(user_id) VALUES(?)")
                .bind(&id)
                .execute(&mut *tx)
                .await?;
            secret = Some((email, pass));
            sqlx::query("UPDATE beta_scope SET guest=?,allowance=? WHERE slot=1 AND guest IS NULL")
                .bind(id)
                .bind(limit)
                .execute(&mut *tx)
                .await?
                .rows_affected()
        }
        "revoke" => {
            let u = b.guest.ok_or_else(Error::denied)?;
            let n = sqlx::query("UPDATE beta_scope SET guest=NULL,allowance=0 WHERE guest=?")
                .bind(&u)
                .execute(&mut *tx)
                .await?
                .rows_affected();
            if n == 1 {
                sqlx::query("DELETE FROM sessions WHERE user_id=?")
                    .bind(&u)
                    .execute(&mut *tx)
                    .await?;
                sqlx::query("UPDATE users SET password_hash='revoked' WHERE id=? AND role='user'")
                    .bind(u)
                    .execute(&mut *tx)
                    .await?;
            }
            n
        }
        "limit" if b.allowance.is_some() => {
            sqlx::query("UPDATE beta_scope SET allowance=? WHERE guest=?")
                .bind(limit)
                .bind(b.guest)
                .execute(&mut *tx)
                .await?
                .rows_affected()
        }
        "pause" | "resume" => sqlx::query("UPDATE beta_scope SET enabled=? WHERE slot=1")
            .bind(b.action == "resume")
            .execute(&mut *tx)
            .await?
            .rows_affected(),
        _ => return Err(Error::bad("Invalid beta action")),
    };
    if n != 1 {
        return Err(Error::conflict("Tester changed. Refresh first."));
    }
    tx.commit().await?;
    let mut v = view(db).await?;
    if let Some((email, pass)) = secret {
        v["issued"] = json!({"email":email,"password":pass})
    }
    Ok(v)
}
pub async fn usage(s: &App, a: &auth::Identity) -> Result<Json<Value>> {
    let rows=sqlx::query("SELECT t.*,k.name FROM beta_attempts t LEFT JOIN api_keys k ON t.key_id=k.id WHERE t.owner=? AND (? IS NULL OR t.key_id=?) ORDER BY ts DESC LIMIT 200").bind(&a.user).bind(&a.key).bind(&a.key).fetch_all(&s.db).await?;
    let days=sqlx::query("SELECT date(ts,'unixepoch') day,source,key_id,count(*) n,sum(i) i,sum(o) o FROM beta_attempts WHERE owner=? AND (? IS NULL OR key_id=?) AND receipt IS NOT NULL GROUP BY day,source,key_id ORDER BY day DESC").bind(&a.user).bind(&a.key).bind(&a.key).fetch_all(&s.db).await?;
    let requests:Vec<_>=rows.iter().map(|r|json!({"id":r.get::<String,_>("id"),"model":"qwen-beta","model_name":"Qwen 2.5 7B","source":r.get::<String,_>("source"),"key_id":r.get::<Option<String>,_>("key_id"),"key_name":r.get::<Option<String>,_>("name"),"created_at":r.get::<i64,_>("ts"),"status":if r.get::<Option<String>,_>("receipt").is_some(){"settled"}else{"unverified"},"input_tokens":r.get::<Option<i64>,_>("i"),"output_tokens":r.get::<Option<i64>,_>("o"),"charge":0,"receipt":r.get::<Option<String>,_>("receipt")})).collect();
    let daily:Vec<_>=days.iter().map(|r|json!({"day":r.get::<String,_>("day"),"model":"qwen-beta","model_name":"Qwen 2.5 7B","source":r.get::<String,_>("source"),"key_id":r.get::<Option<String>,_>("key_id").unwrap_or_default(),"key_name":null,"requests":r.get::<i64,_>("n"),"input_tokens":r.get::<i64,_>("i"),"output_tokens":r.get::<i64,_>("o"),"charge":0})).collect();
    Ok(Json(
        json!({"balance":0,"reserved":0,"requests":requests,"daily":daily,"daily_attribution":daily}),
    ))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn single_slot_and_revocation() {
        let db = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        sqlx::migrate!().run(&db).await.unwrap();
        init(&db).await.unwrap();
        let invite = || Change {
            action: "issue".into(),
            guest: None,
            allowance: Some(7),
        };
        let v = edit(&db, invite()).await.unwrap();
        let id = v["guest"].as_str().unwrap();
        assert!(member(&db, id).await.unwrap());
        assert_eq!(v["allowance"], 7);
        assert!(view(&db).await.unwrap().get("issued").is_none());
        assert!(edit(&db, invite()).await.is_err());
        edit(
            &db,
            Change {
                action: "limit".into(),
                guest: Some(id.into()),
                allowance: Some(25),
            },
        )
        .await
        .unwrap();
        assert_eq!(view(&db).await.unwrap()["allowance"], 25);
        edit(
            &db,
            Change {
                action: "revoke".into(),
                guest: Some(id.into()),
                allowance: None,
            },
        )
        .await
        .unwrap();
        assert!(!member(&db, id).await.unwrap());
        assert_ne!(edit(&db, invite()).await.unwrap()["guest"], id);
    }
}
