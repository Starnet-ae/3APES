use crate::{auth,core::{self,AppError,Result,State}};
use axum::{extract::{Path,State as AxState},http::HeaderMap,Json};
use serde::{Deserialize,Serialize};
use serde_json::{json,Value};
use sha2::{Digest,Sha256};
use sqlx::FromRow;

#[derive(Debug,Clone,Serialize,FromRow)]
pub struct Model {
    pub id:String, pub provider_id:String, pub display_name:String, pub capability:String,
    pub available:i64,pub enabled:i64,pub max_input_tokens:i64,pub max_output_tokens:i64,
    pub provider_caps_verified:i64,pub last_seen_at:i64,
}
#[derive(Debug,Clone,FromRow)]
pub struct Price {
    pub id:String,pub model_id:String,pub version:i64,
    pub provider_input_rate:i64,pub provider_output_rate:i64,pub markup_bps:i64,
    pub customer_input_rate:i64,pub customer_output_rate:i64,pub override_enabled:i64,
}
#[derive(Deserialize)]
pub struct PriceInput {
    pub provider_input_rate:i64,pub provider_output_rate:i64,pub markup_bps:i64,
    pub customer_input_override:Option<i64>,pub customer_output_override:Option<i64>,
}
#[derive(Deserialize)]
pub struct ModelConfig {
    pub display_name:String,pub capability:String,pub enabled:bool,
    pub max_input_tokens:i64,pub max_output_tokens:i64,
    pub provider_caps_verified:bool,
}
pub async fn get_model(db:&sqlx::SqlitePool,id:&str)->Result<Model>{
    sqlx::query_as::<_,Model>("SELECT * FROM models WHERE id=? AND enabled=1 AND available=1 AND capability='chat' AND provider_caps_verified=1 AND max_input_tokens>0 AND max_output_tokens>0")
        .bind(id).fetch_optional(db).await?.ok_or_else(AppError::not_found)
}
pub async fn latest_price(db:&sqlx::SqlitePool,model_id:&str)->Result<Price>{
    sqlx::query_as::<_,Price>("SELECT id,model_id,version,provider_input_rate,provider_output_rate,markup_bps,customer_input_rate,customer_output_rate,override_enabled FROM model_prices WHERE model_id=? ORDER BY version DESC LIMIT 1")
        .bind(model_id).fetch_optional(db).await?.ok_or_else(AppError::unavailable)
}
pub async fn public_models(AxState(s):AxState<State>,h:HeaderMap)->Result<Json<Value>>{
    auth::require_session(&s,&h).await?;
    refresh_catalog(&s).await?; // Live catalog refresh on selector open.
    public_models_data(&s).await
}
pub async fn public_models_api(AxState(s):AxState<State>,h:HeaderMap)->Result<Json<Value>>{
    auth::require_api_key(&s,&h).await?;
    refresh_catalog(&s).await?; // Live catalog refresh on API lookup.
    let Json(data)=public_models_data(&s).await?;
    let v=data["models"].as_array().cloned().unwrap_or_default();
    Ok(Json(json!({"object":"list","data":v.into_iter().map(|m|json!({"id":m["id"],"object":"model","owned_by":"3apes"})).collect::<Vec<_>>()})))
}
async fn public_models_data(s:&State)->Result<Json<Value>>{
    let rows=sqlx::query_as::<_,(String,String,String,i64,i64)>(
        "SELECT m.id,m.display_name,m.capability,p.customer_input_rate,p.customer_output_rate FROM models m JOIN model_prices p ON p.id=(SELECT id FROM model_prices WHERE model_id=m.id ORDER BY version DESC LIMIT 1) WHERE m.enabled=1 AND m.available=1 AND m.provider_caps_verified=1 ORDER BY m.display_name")
        .fetch_all(&s.db).await?;
    Ok(Json(json!({"models":rows.into_iter().map(|(id,name,capability,input_rate,output_rate)|json!({"id":id,"display_name":name,"capability":capability,"input_rate_nusd_per_million":input_rate,"output_rate_nusd_per_million":output_rate})).collect::<Vec<_>>()})))
}
pub async fn admin_models(AxState(s):AxState<State>,h:HeaderMap)->Result<Json<Value>>{
    let u=auth::require_session(&s,&h).await?;auth::require_admin(&u)?;
    let list=sqlx::query_as::<_,Model>("SELECT * FROM models ORDER BY last_seen_at DESC").fetch_all(&s.db).await?;
    Ok(Json(json!({"models":list})))
}
pub async fn refresh(AxState(s):AxState<State>,h:HeaderMap)->Result<Json<Value>>{
    let u=auth::require_session(&s,&h).await?;auth::require_admin(&u)?;
    let count=refresh_catalog(&s).await?;
    Ok(Json(json!({"refreshed":count})))
}
async fn refresh_catalog(s:&State)->Result<usize>{
    if s.cfg.provider_base.is_empty(){return Err(AppError::unavailable())}
    let url=format!("{}/models",s.cfg.provider_base.trim_end_matches('/'));
    let mut req=s.http.get(url);
    if !s.cfg.provider_key.is_empty(){req=req.bearer_auth(&s.cfg.provider_key)}
    let response=req.send().await?;
    if !response.status().is_success(){return Err(AppError::unavailable())}
    let obj:Value=response.json().await?;
    let list=obj.get("data").and_then(Value::as_array).ok_or_else(AppError::unavailable)?;
    let mut found=Vec::<String>::new();
    for entry in list {
        let id=entry.get("id").and_then(Value::as_str).ok_or_else(AppError::unavailable)?;
        if id.len()>300 || id.is_empty(){return Err(AppError::unavailable())}
        found.push(id.to_owned());
    }
    let mut tx=s.db.begin().await?;
    // A successful empty catalog is accepted; no provider IDs or credentials exposed to normal users.
    sqlx::query("UPDATE models SET available=0").execute(&mut *tx).await?;
    for provider_id in &found {
        let digest=format!("{:x}",Sha256::digest(provider_id.as_bytes()));
        let alias=format!("3apes/m-{}",&digest[..16]);
        sqlx::query("INSERT INTO models(id,provider_id,display_name,capability,last_seen_at) VALUES(?,?,?,?,?) ON CONFLICT(provider_id) DO UPDATE SET available=1,last_seen_at=excluded.last_seen_at")
            .bind(alias).bind(provider_id).bind(provider_id).bind("chat").bind(core::now())
            .execute(&mut *tx).await?;
    }
    tx.commit().await?;
    Ok(found.len())
}
pub async fn configure(AxState(s):AxState<State>,h:HeaderMap,Path(id):Path<String>,Json(i):Json<ModelConfig>)->Result<Json<Value>>{
    let u=auth::require_session(&s,&h).await?;auth::require_admin(&u)?;
    if i.display_name.trim().is_empty()||i.display_name.len()>150||i.max_input_tokens<0||i.max_output_tokens<0||!matches!(i.capability.as_str(),"chat"|"embedding"|"image"|"audio") {return Err(AppError::bad())}
    let n=sqlx::query("UPDATE models SET display_name=?,capability=?,enabled=?,max_input_tokens=?,max_output_tokens=?,provider_caps_verified=? WHERE id=?")
        .bind(i.display_name).bind(i.capability).bind(i.enabled as i64).bind(i.max_input_tokens).bind(i.max_output_tokens).bind(i.provider_caps_verified as i64).bind(id)
        .execute(&s.db).await?.rows_affected();
    if n!=1 {return Err(AppError::not_found())}
    Ok(Json(json!({"ok":true})))
}
fn marked_rate(provider:i64,bps:i64)->Result<i64>{
    if provider<0||bps<0{return Err(AppError::bad())}
    let v=(provider as i128).checked_mul(10_000+bps as i128).ok_or_else(AppError::bad)?;
    i64::try_from((v+9_999)/10_000).map_err(|_|AppError::bad())
}
pub async fn set_price(AxState(s):AxState<State>,h:HeaderMap,Path(id):Path<String>,Json(i):Json<PriceInput>)->Result<Json<Value>>{
    let u=auth::require_session(&s,&h).await?;auth::require_admin(&u)?;
    if i.markup_bps>1_000_000 {return Err(AppError::bad())}
    let override_enabled=i.customer_input_override.is_some()||i.customer_output_override.is_some();
    if i.customer_input_override.is_some()!=i.customer_output_override.is_some(){return Err(AppError::bad())}
    let input=i.customer_input_override.unwrap_or(marked_rate(i.provider_input_rate,i.markup_bps)?);
    let output=i.customer_output_override.unwrap_or(marked_rate(i.provider_output_rate,i.markup_bps)?);
    if input<0||output<0{return Err(AppError::bad())}
    let mut tx=s.db.begin().await?;
    let model_exists:Option<i64>=sqlx::query_scalar("SELECT 1 FROM models WHERE id=?").bind(&id).fetch_optional(&mut *tx).await?;
    if model_exists.is_none(){return Err(AppError::not_found())}
    let version:i64=sqlx::query_scalar("SELECT COALESCE(MAX(version),0)+1 FROM model_prices WHERE model_id=?")
        .bind(&id).fetch_one(&mut *tx).await?;
    sqlx::query("INSERT INTO model_prices(id,model_id,version,provider_input_rate,provider_output_rate,markup_bps,customer_input_rate,customer_output_rate,override_enabled,created_at,actor_user_id) VALUES(?,?,?,?,?,?,?,?,?,?,?)")
        .bind(core::id()).bind(&id).bind(version).bind(i.provider_input_rate).bind(i.provider_output_rate).bind(i.markup_bps).bind(input).bind(output).bind(override_enabled as i64).bind(core::now()).bind(u.id)
        .execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(Json(json!({"version":version,"input_rate":input,"output_rate":output})))
}
#[cfg(test)] mod tests {use super::*;
    #[test] fn markup_math(){assert_eq!(marked_rate(1_000_000_000,2_000).unwrap(),1_200_000_000);}
}
