//! Stable model aliases, published prices and admission checks.
use crate::auth;
use crate::{id, App, Error, Result};
use axum::{
    extract::State,
    http::{HeaderMap, StatusCode},
    Json,
};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use sqlx::Row;

#[derive(Clone, Debug, sqlx::FromRow)]
pub struct Model {
    pub alias: String,
    pub provider_id: String,
    pub name: String,
    pub input_ceiling: i64,
    pub output_ceiling: i64,
    pub price_id: String,
    pub customer_input: i64,
    pub customer_output: i64,
    pub provider_input: i64,
    pub provider_output: i64,
}
pub async fn selected(s: &App, alias: &str) -> Result<Model> {
    let m=sqlx::query_as::<_,Model>("SELECT m.alias,m.provider_id,m.name,m.input_ceiling,m.output_ceiling,p.id price_id,p.customer_input,p.customer_output,p.provider_input,p.provider_output FROM models m JOIN prices p ON m.price_revision=p.id WHERE m.alias=? AND m.enabled=1 AND m.capability='chat'").bind(alias).fetch_optional(&s.db).await?.ok_or_else(||Error::bad("Model unavailable or not approved"))?;
    if s.cfg.mock && m.provider_id != "mock/chat" {
        return Err(Error::bad("Only mock/chat is supported in mock mode"));
    }
    if !s.cfg.mock && m.provider_id == "mock/chat" {
        return Err(Error::bad("Mock model unavailable in live mode"));
    }
    if !s.cfg.mock {
        let p = s.provider.as_ref().ok_or_else(|| {
            Error(
                StatusCode::SERVICE_UNAVAILABLE,
                "verification_required",
                "Provider not approved",
            )
        })?;
        p.model(&m)?;
        crate::catalog::require(s, &m).await?;
        let blocked:i64=sqlx::query_scalar("SELECT COUNT(*) FROM provider_incidents WHERE alias=? AND code='usage_over_ceiling' AND cleared_at IS NULL").bind(&m.alias).fetch_one(&s.db).await?;
        if blocked > 0 {
            return Err(Error::conflict("Model suspended for metering incident"));
        }
    }
    Ok(m)
}
pub(crate) fn alias(provider: &str) -> String {
    format!(
        "3apes-{}",
        hex::encode(Sha256::digest(provider.as_bytes()))[..20].to_string()
    )
}
pub(crate) async fn discover(s: &App) -> Result<Vec<Value>> {
    if s.cfg.mock {
        return Ok(vec![
            json!({"id":"mock/chat","name":"Mock chat","capability":"chat"}),
        ]);
    }
    let p = s.provider.as_ref().ok_or_else(|| {
        Error(
            StatusCode::SERVICE_UNAVAILABLE,
            "verification_required",
            "PAP is required for live discovery",
        )
    })?;
    p.discovery().await
}
pub async fn web_models(State(s): State<App>, h: HeaderMap) -> Result<Json<Value>> {
    let user = auth::web(&s, &h).await?;
    if let Some(p) = s.provider.as_ref().filter(|p| p.trial()) {
        return crate::provider::trial::list(&s, p, &user).await;
    }
    Ok(Json(json!({"data":crate::catalog::public(&s).await?})))
}
pub async fn api_models(State(s): State<App>, h: HeaderMap) -> Result<Json<Value>> {
    let a=auth::api(&s, &h).await?;
    if let Some(p)=s.provider.as_ref().filter(|p|p.trial()){
        let Json(mut data)=crate::provider::trial::list(&s,p,&a).await?;
        if let Some(rows)=data["data"].as_array_mut(){rows.retain(|m|m["enabled"]==true);}
        data["object"]=json!("list");
        return Ok(Json(data))
    }
    let data = crate::catalog::public(&s)
        .await?
        .into_iter()
        .filter(|x| x["enabled"] == true && x["capability"] == "chat")
        .map(|mut x| {
            x["object"] = json!("model");
            x["owned_by"] = json!("3apes");
            x["created"] = json!(0);
            x
        })
        .collect::<Vec<_>>();
    Ok(Json(json!({"object":"list","data":data})))
}
pub async fn admin_list(State(s): State<App>, h: HeaderMap) -> Result<Json<Value>> {
    auth::admin(&s, &h).await?;
    let rows=sqlx::query("SELECT m.*,p.provider_input,p.provider_output,p.customer_input,p.customer_output,p.markup_bps FROM models m LEFT JOIN prices p ON p.id=m.price_revision ORDER BY m.alias").fetch_all(&s.db).await?;
    Ok(Json(json!(rows.iter().map(|r|json!({"alias":r.get::<String,_>("alias"),"provider_id":r.get::<String,_>("provider_id"),"name":r.get::<String,_>("name"),"capability":r.get::<String,_>("capability"),"enabled":r.get::<i64,_>("enabled")==1,"input_ceiling":r.get::<i64,_>("input_ceiling"),"output_ceiling":r.get::<i64,_>("output_ceiling"),"price_revision":r.get::<Option<String>,_>("price_revision"),"provider_input":r.get::<Option<i64>,_>("provider_input"),"provider_output":r.get::<Option<i64>,_>("provider_output"),"customer_input":r.get::<Option<i64>,_>("customer_input"),"customer_output":r.get::<Option<i64>,_>("customer_output"),"markup_bps":r.get::<Option<i64>,_>("markup_bps")})).collect::<Vec<_>>() )))
}
pub async fn discover_admin(State(s): State<App>, h: HeaderMap) -> Result<Json<Value>> {
    auth::admin(&s, &h).await?;
    Ok(Json(json!(discover(&s).await?)))
}
#[derive(Deserialize)]
pub struct Publish {
    pub provider_id: String,
    pub name: String,
    pub capability: String,
    pub enabled: bool,
    pub input_ceiling: i64,
    pub output_ceiling: i64,
    pub provider_input: i64,
    pub provider_output: i64,
    pub markup_bps: i64,
    pub customer_input: Option<i64>,
    pub customer_output: Option<i64>,
}
pub(crate) fn marked(rate: i64, bps: i64) -> Result<i64> {
    i64::try_from((i128::from(rate) * (10000 + i128::from(bps)) + 9999) / 10000)
        .map_err(|_| Error::bad("Rate overflow"))
}
async fn save(s: &App, b: Publish) -> Result<Value> {
    if b.provider_id.is_empty()
        || b.provider_id.len() > 200
        || b.name.trim().is_empty()
        || b.name.len() > 120
        || !matches!(
            b.capability.as_str(),
            "chat" | "embedding" | "image" | "audio"
        )
        || !(1..=2_000_000).contains(&b.input_ceiling)
        || !(1..=100_000).contains(&b.output_ceiling)
        || !(0..=100_000).contains(&b.markup_bps)
        || [
            b.provider_input,
            b.provider_output,
            b.customer_input.unwrap_or(0),
            b.customer_output.unwrap_or(0),
        ]
        .iter()
        .any(|v| !(0..=1_000_000_000_000).contains(v))
    {
        return Err(Error::bad("Invalid model configuration"));
    }
    if b.enabled && b.capability != "chat" {
        return Err(Error::bad("Only chat inference implemented"));
    }
    if b.enabled && !s.cfg.mock {
        let p = s
            .provider
            .as_ref()
            .ok_or_else(|| Error::bad("Live provider not configured"))?;
        if !p.approved(
            &b.provider_id,
            b.input_ceiling,
            b.output_ceiling,
            b.provider_input,
            b.provider_output,
        ) {
            return Err(Error::bad("Model not covered by signed metering policy"));
        }
        crate::catalog::refresh(s, true).await?;
        let fp = crate::catalog::fingerprint(s, &b.provider_id).await?;
        if !p.catalog_approved(&b.provider_id, &fp) {
            return Err(Error::bad("Live catalog changed or not approved"));
        }
        p.ensure().await?;
    }
    if b.enabled && s.cfg.mock && b.provider_id != "mock/chat" {
        return Err(Error::bad("Only mock model in development mode"));
    }
    let a = alias(&b.provider_id);
    let p = id();
    let ci = b
        .customer_input
        .unwrap_or(marked(b.provider_input, b.markup_bps)?);
    let co = b
        .customer_output
        .unwrap_or(marked(b.provider_output, b.markup_bps)?);
    let mut tx = s.db.begin().await?;
    sqlx::query("INSERT INTO models(alias,provider_id,name,capability,enabled,input_ceiling,output_ceiling) VALUES(?,?,?,?,?,?,?) ON CONFLICT(alias) DO UPDATE SET name=excluded.name,capability=excluded.capability,enabled=excluded.enabled,input_ceiling=excluded.input_ceiling,output_ceiling=excluded.output_ceiling").bind(&a).bind(b.provider_id).bind(b.name).bind(b.capability).bind(b.enabled).bind(b.input_ceiling).bind(b.output_ceiling).execute(&mut *tx).await?;
    sqlx::query("INSERT INTO prices(id,alias,provider_input,provider_output,customer_input,customer_output,markup_bps) VALUES(?,?,?,?,?,?,?)").bind(&p).bind(&a).bind(b.provider_input).bind(b.provider_output).bind(ci).bind(co).bind(b.markup_bps).execute(&mut *tx).await?;
    sqlx::query("UPDATE models SET price_revision=? WHERE alias=?")
        .bind(&p)
        .bind(&a)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(json!({"alias":a,"price_revision":p}))
}
pub async fn publish(
    State(s): State<App>,
    h: HeaderMap,
    Json(b): Json<Publish>,
) -> Result<Json<Value>> {
    auth::admin(&s, &h).await?;
    Ok(Json(save(&s, b).await?))
}
pub async fn seed(s: &App) -> anyhow::Result<()> {
    if s.cfg.mock {
        let n: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM models WHERE provider_id='mock/chat'")
                .fetch_one(&s.db)
                .await?;
        if n == 0 {
            save(
                s,
                Publish {
                    provider_id: "mock/chat".into(),
                    name: "Mock chat (development)".into(),
                    capability: "chat".into(),
                    enabled: true,
                    input_ceiling: 8192,
                    output_ceiling: 2048,
                    provider_input: 100_000_000,
                    provider_output: 200_000_000,
                    markup_bps: 2000,
                    customer_input: None,
                    customer_output: None,
                },
            )
            .await
            .map_err(|_| anyhow::anyhow!("mock model seed failed"))?;
        }
    }
    Ok(())
}
