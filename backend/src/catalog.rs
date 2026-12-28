//! On-demand, complete confidential catalog snapshots. Discovery is not approval.
use crate::{auth, id, models, now, App, Error, Result};
use axum::{
    extract::State,
    http::{HeaderMap, StatusCode},
    Json,
};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use sqlx::Row;
use std::collections::HashSet;

const MAX_AGE: i64 = 300;
fn unavailable() -> Error {
    Error(
        StatusCode::SERVICE_UNAVAILABLE,
        "catalog_unavailable",
        "Verified model catalog unavailable or changed; refresh and review",
    )
}
#[derive(Debug)]
struct Entry {
    provider_id: String,
    alias: String,
    name: String,
    capability: String,
    fingerprint: String,
    metadata: String,
}
fn parse(rows: Vec<Value>) -> Result<Vec<Entry>> {
    if rows.len() > 10000 {
        return Err(unavailable());
    }
    let mut ids = HashSet::new();
    let mut aliases = HashSet::new();
    rows.into_iter()
        .map(|row| {
            let pid = row
                .get("id")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty() && s.len() <= 200 && !s.chars().any(char::is_control))
                .ok_or_else(unavailable)?
                .to_owned();
            let alias = models::alias(&pid);
            if !ids.insert(pid.clone()) || !aliases.insert(alias.clone()) {
                return Err(unavailable());
            }
            let name = row
                .get("name")
                .and_then(Value::as_str)
                .filter(|s| {
                    !s.trim().is_empty()
                        && s.len() <= 120
                        && *s != pid.as_str()
                        && !s.chars().any(char::is_control)
                })
                .unwrap_or(&alias)
                .to_owned();
            // Only explicit capability metadata is shown as such. Never infer support from a model name.
            let capability = match row.get("capability").and_then(Value::as_str) {
                Some("chat") => "chat",
                Some("embedding" | "embeddings") => "embedding",
                Some("image") => "image",
                Some("audio") => "audio",
                Some("text") => "text",
                _ => "unreviewed",
            }
            .to_owned();
            let metadata = serde_json::to_string(&row).map_err(|_| unavailable())?;
            if metadata.len() > 65536 {
                return Err(unavailable());
            }
            let fingerprint = hex::encode(Sha256::digest(metadata.as_bytes()));
            Ok(Entry {
                provider_id: pid,
                alias,
                name,
                capability,
                fingerprint,
                metadata,
            })
        })
        .collect()
}
// The previous complete snapshot survives malformed or failed discovery. A failed refresh never renews freshness.
pub async fn refresh(s: &App, force: bool) -> Result<()> {
    let _guard = s.catalog_lock.lock().await;
    let last: Option<i64> =
        sqlx::query_scalar("SELECT observed_at FROM catalog_refresh WHERE singleton=1")
            .fetch_optional(&s.db)
            .await?;
    if !force && last.is_some_and(|t| t <= now() && now() - t < MAX_AGE) {
        return Ok(());
    }
    let rows = parse(models::discover(s).await?)?;
    let timestamp = now();
    let mut tx = s.db.begin().await?;
    sqlx::query("UPDATE provider_catalog SET present=0")
        .execute(&mut *tx)
        .await?;
    for e in rows {
        sqlx::query("INSERT INTO provider_catalog(provider_id,alias,name,capability,fingerprint,metadata,observed_at,present) VALUES(?,?,?,?,?,?,?,1) ON CONFLICT(provider_id) DO UPDATE SET name=excluded.name,capability=excluded.capability,fingerprint=excluded.fingerprint,metadata=excluded.metadata,observed_at=excluded.observed_at,present=1")
            .bind(e.provider_id).bind(e.alias).bind(e.name).bind(e.capability).bind(e.fingerprint).bind(e.metadata).bind(timestamp).execute(&mut *tx).await?;
    }
    sqlx::query("INSERT INTO catalog_refresh VALUES(1,?) ON CONFLICT(singleton) DO UPDATE SET observed_at=excluded.observed_at").bind(timestamp).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(())
}
pub async fn fingerprint(s: &App, pid: &str) -> Result<String> {
    let fingerprint: Option<String> = sqlx::query_scalar("SELECT fingerprint FROM provider_catalog WHERE provider_id=? AND present=1 AND capability IN ('chat','unreviewed') AND observed_at<=unixepoch() AND observed_at>unixepoch()-300").bind(pid).fetch_optional(&s.db).await?;
    fingerprint.ok_or_else(unavailable)
}
pub async fn require(s: &App, m: &models::Model) -> Result<()> {
    if s.cfg.mock {
        return Ok(());
    }
    refresh(s, false).await?;
    let fp = fingerprint(s, &m.provider_id).await?;
    let p = s.provider.as_ref().ok_or_else(unavailable)?;
    p.model(m)?;
    if !p.catalog_approved(&m.provider_id, &fp) {
        return Err(unavailable());
    }
    Ok(())
}
pub async fn public(s: &App) -> Result<Vec<Value>> {
    refresh(s, true).await?;
    let rows = sqlx::query("SELECT c.*,m.name registry_name,m.capability registry_capability,m.enabled registry_enabled,m.input_ceiling,m.output_ceiling,p.customer_input,p.customer_output,p.id price_id FROM provider_catalog c LEFT JOIN models m ON m.provider_id=c.provider_id LEFT JOIN prices p ON p.id=m.price_revision WHERE c.present=1 ORDER BY c.name,c.alias").fetch_all(&s.db).await?;
    let mut out = Vec::new();
    for r in rows {
        let pid: String = r.get("provider_id");
        let alias: String = r.get("alias");
        let fp: String = r.get("fingerprint");
        let registered: Option<i64> = r.get("registry_enabled");
        let capability = r
            .get::<Option<String>, _>("registry_capability")
            .unwrap_or_else(|| r.get("capability"));
        let status = if capability != "chat" && capability != "unreviewed" {
            "catalog_only"
        } else if !s.cfg.mock
            && !s
                .provider
                .as_ref()
                .is_some_and(|p| p.catalog_approved(&pid, &fp))
        {
            "approval_required"
        } else if registered.is_none() {
            "registry_required"
        } else if registered == Some(0) {
            "disabled"
        } else if models::selected(s, &alias).await.is_ok() {
            "available"
        } else {
            "unavailable"
        };
        out.push(json!({"id":alias,"name":r.get::<Option<String>,_>("registry_name").unwrap_or_else(||r.get("name")),"capability":capability,"enabled":status=="available","status":status,"observed_at":r.get::<i64,_>("observed_at"),"input_ceiling":r.get::<Option<i64>,_>("input_ceiling"),"output_ceiling":r.get::<Option<i64>,_>("output_ceiling"),"customer_input":r.get::<Option<i64>,_>("customer_input"),"customer_output":r.get::<Option<i64>,_>("customer_output"),"price_revision":r.get::<Option<String>,_>("price_id")}));
    }
    Ok(out)
}
pub async fn admin_catalog(State(s): State<App>, h: HeaderMap) -> Result<Json<Value>> {
    auth::admin(&s, &h).await?;
    refresh(&s, true).await?;
    let rows = sqlx::query("SELECT c.*,m.enabled registry_enabled FROM provider_catalog c LEFT JOIN models m ON m.provider_id=c.provider_id ORDER BY c.provider_id").fetch_all(&s.db).await?;
    Ok(Json(json!(rows.iter().map(|r| {let pid:String=r.get("provider_id");let fp:String=r.get("fingerprint");json!({"provider_id":pid,"alias":r.get::<String,_>("alias"),"name":r.get::<String,_>("name"),"fingerprint":fp,"present":r.get::<i64,_>("present")==1,"observed_at":r.get::<i64,_>("observed_at"),"approved":s.provider.as_ref().is_some_and(|p|p.catalog_approved(&pid,&fp)),"registry_enabled":r.get::<Option<i64>,_>("registry_enabled"),"metadata":serde_json::from_str::<Value>(&r.get::<String,_>("metadata")).unwrap_or(Value::Null)})}).collect::<Vec<_>>())))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Activate {
    markup_bps: i64,
    confirmation: String,
}
/// Explicit admin action. Never changes an existing price, override, or disabled model.
pub async fn activate(
    State(s): State<App>,
    h: HeaderMap,
    Json(b): Json<Activate>,
) -> Result<Json<Value>> {
    auth::admin(&s, &h).await?;
    if b.confirmation != "activate-new-approved-chat-models"
        || !(0..=100000).contains(&b.markup_bps)
        || s.cfg.mock
    {
        return Err(Error::bad(
            "Live mode, explicit confirmation and valid markup required",
        ));
    }
    refresh(&s, true).await?;
    let p = s.provider.as_ref().ok_or_else(unavailable)?;
    p.ensure().await?;
    let mut tx = s.db.begin().await?;
    // Acquire a write lock before reading so a simultaneous catalog or registry edit cannot race activation.
    sqlx::query("UPDATE catalog_refresh SET observed_at=observed_at WHERE singleton=1")
        .execute(&mut *tx)
        .await?;
    let rows=sqlx::query("SELECT c.* FROM provider_catalog c WHERE c.present=1 AND c.observed_at<=unixepoch() AND c.observed_at>unixepoch()-300 ORDER BY c.provider_id").fetch_all(&mut *tx).await?;
    let mut result = Vec::new();
    for r in rows {
        let pid: String = r.get("provider_id");
        let a: String = r.get("alias");
        let fp: String = r.get("fingerprint");
        if !matches!(
            r.get::<String, _>("capability").as_str(),
            "chat" | "unreviewed"
        ) {
            result.push(json!({"id":a,"status":"catalog_only"}));
            continue;
        }
        let Some(bound) = p.catalog_bound(&pid, &fp) else {
            result.push(json!({"id":a,"status":"approval_required"}));
            continue;
        };
        let ci = models::marked(bound.provider_input, b.markup_bps)?;
        let co = models::marked(bound.provider_output, b.markup_bps)?;
        let n=sqlx::query("INSERT INTO models(alias,provider_id,name,capability,enabled,input_ceiling,output_ceiling) VALUES(?,?,?,'chat',1,?,?) ON CONFLICT(provider_id) DO NOTHING")
            .bind(&a).bind(&pid).bind(r.get::<String,_>("name")).bind(bound.input_ceiling).bind(bound.output_ceiling).execute(&mut *tx).await?.rows_affected();
        if n == 0 {
            result.push(json!({"id":a,"status":"existing_unchanged"}));
            continue;
        }
        let price = id();
        sqlx::query("INSERT INTO prices(id,alias,provider_input,provider_output,customer_input,customer_output,markup_bps) VALUES(?,?,?,?,?,?,?)").bind(&price).bind(&a).bind(bound.provider_input).bind(bound.provider_output).bind(ci).bind(co).bind(b.markup_bps).execute(&mut *tx).await?;
        sqlx::query("UPDATE models SET price_revision=? WHERE alias=?")
            .bind(&price)
            .bind(&a)
            .execute(&mut *tx)
            .await?;
        result.push(json!({"id":a,"status":"activated","price_revision":price}));
    }
    tx.commit().await?;
    Ok(Json(json!({"data":result})))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn duplicates_rejected() {
        assert!(parse(vec![json!({"id":"x"}), json!({"id":"x"})]).is_err());
    }
    #[test]
    fn alias_stable_fingerprint_changes() {
        let a = parse(vec![json!({"id":"x","pricing":{"prompt":"1"}})]).unwrap();
        let b = parse(vec![json!({"id":"x","pricing":{"prompt":"2"}})]).unwrap();
        assert_eq!(a[0].alias, b[0].alias);
        assert_ne!(a[0].fingerprint, b[0].fingerprint);
        assert_eq!(a[0].capability, "unreviewed");
        assert_ne!(a[0].name, "x");
    }
}
