use crate::{auth,core::{self,AppError,Result,State},models::{Model,Price}};
use axum::{extract::{Path,State as AxState},http::HeaderMap,Json};
use serde::Deserialize;
use serde_json::{json,Value};
use sqlx::SqlitePool;

pub struct Reserved {
    pub id:String,pub user_id:String,pub model:Model,pub output_limit:i64,
    pub reserved_units:i64,
}
#[derive(Deserialize)]
pub struct GrantInput {pub user_id:String,pub amount_units:i64,pub reason:String,pub idempotency_key:String}

pub async fn wallet(AxState(s):AxState<State>,h:HeaderMap)->Result<Json<Value>> {
    let u=auth::require_session(&s,&h).await?;
    let (balance,reserved):(i64,i64)=sqlx::query_as("SELECT balance_units,reserved_units FROM wallets WHERE user_id=?")
        .bind(&u.id).fetch_one(&s.db).await?;
    Ok(Json(json!({"balance_units":balance,"reserved_units":reserved,"available_units":balance-reserved,"unit":"nanodollar"})))
}
pub async fn ledger(AxState(s):AxState<State>,h:HeaderMap)->Result<Json<Value>> {
    let u=auth::require_session(&s,&h).await?;
    let entries=sqlx::query_as::<_,(String,String,i64,String,i64)>("SELECT id,kind,amount_units,reason,created_at FROM credit_ledger WHERE user_id=? ORDER BY created_at DESC LIMIT 200")
        .bind(&u.id).fetch_all(&s.db).await?;
    Ok(Json(json!({"entries":entries.into_iter().map(|(id,kind,amount,reason,created_at)|json!({"id":id,"kind":kind,"amount_units":amount,"reason":reason,"created_at":created_at})).collect::<Vec<_>>()})))
}
pub async fn usage_api(AxState(s):AxState<State>,h:HeaderMap)->Result<Json<Value>>{
    let p=auth::require_api_key(&s,&h).await?;
    let entries=sqlx::query_as::<_,(String,String,String,i64,Option<i64>,Option<i64>,Option<i64>)>(
        "SELECT id,model_id,status,created_at,customer_charge_units,input_tokens,output_tokens FROM inference_requests WHERE user_id=? AND api_key_id=? ORDER BY created_at DESC LIMIT 100")
        .bind(p.user.id).bind(p.key_id).fetch_all(&s.db).await?;
    Ok(Json(json!({"data":entries.into_iter().map(|(id,model,status,created,charge,input,output)|json!({"id":id,"model":model,"status":status,"created_at":created,"charge_units":charge,"input_tokens":input,"output_tokens":output})).collect::<Vec<_>>()})))
}
pub async fn usage_account(AxState(s):AxState<State>,h:HeaderMap)->Result<Json<Value>>{
    let u=auth::require_session(&s,&h).await?;
    let entries=sqlx::query_as::<_,(String,String,String,i64,Option<i64>,Option<i64>,Option<i64>)>(
        "SELECT id,model_id,status,created_at,customer_charge_units,input_tokens,output_tokens FROM inference_requests WHERE user_id=? ORDER BY created_at DESC LIMIT 100")
        .bind(u.id).fetch_all(&s.db).await?;
    Ok(Json(json!({"data":entries.into_iter().map(|(id,model,status,created,charge,input,output)|json!({"id":id,"model":model,"status":status,"created_at":created,"charge_units":charge,"input_tokens":input,"output_tokens":output})).collect::<Vec<_>>()})))
}
pub async fn admin_users(AxState(s):AxState<State>,h:HeaderMap)->Result<Json<Value>>{
    let admin=auth::require_session(&s,&h).await?;auth::require_admin(&admin)?;
    let users=sqlx::query_as::<_,(String,String,String,i64,i64,i64)>("SELECT u.id,u.email,u.role,u.disabled,w.balance_units,w.reserved_units FROM users u JOIN wallets w ON w.user_id=u.id ORDER BY u.created_at DESC LIMIT 250")
        .fetch_all(&s.db).await?;
    Ok(Json(json!({"users":users.into_iter().map(|(id,email,role,disabled,balance,reserved)|json!({"id":id,"email":email,"role":role,"disabled":disabled!=0,"balance_units":balance,"reserved_units":reserved})).collect::<Vec<_>>()})))
}
pub async fn admin_grant(AxState(s):AxState<State>,h:HeaderMap,Json(i):Json<GrantInput>)->Result<Json<Value>>{
    let admin=auth::require_session(&s,&h).await?;auth::require_admin(&admin)?;
    if i.amount_units<=0||i.reason.trim().is_empty()||i.reason.len()>300||i.idempotency_key.len()<8||i.idempotency_key.len()>200 {return Err(AppError::bad())}
    let mut tx=s.db.begin().await?;
    let n=sqlx::query("UPDATE wallets SET balance_units=balance_units+? WHERE user_id=? AND balance_units<=? ")
        .bind(i.amount_units).bind(&i.user_id).bind(i64::MAX-i.amount_units)
        .execute(&mut *tx).await?.rows_affected();
    if n!=1{return Err(AppError::not_found())}
    let inserted=sqlx::query("INSERT INTO credit_ledger(id,user_id,kind,amount_units,actor_user_id,reason,idempotency_key,created_at) VALUES(?,?,'grant',?,?,?,?,?)")
        .bind(core::id()).bind(&i.user_id).bind(i.amount_units).bind(admin.id).bind(i.reason).bind(i.idempotency_key).bind(core::now()).execute(&mut *tx).await;
    if let Err(e)=inserted {
        return Err(if let sqlx::Error::Database(ref d)=e {if d.is_unique_violation(){AppError::conflict()}else{e.into()}}else{e.into()});
    }
    tx.commit().await?;
    Ok(Json(json!({"granted":true})))
}

// This maximum is conservative: reserve the full validated provider input-token ceiling,
// not an estimated tokenizer count. This is intentionally expensive for high-context models.
pub fn maximum_reservation(model:&Model,price:&Price,output_limit:i64)->Result<i64>{
    if model.provider_caps_verified!=1||model.max_input_tokens<=0||output_limit<=0||output_limit>model.max_output_tokens {return Err(AppError::bad())}
    let n=core::total_cost(model.max_input_tokens,output_limit,price.customer_input_rate,price.customer_output_rate)?;
    if n<=0{return Err(AppError::unavailable())}
    Ok(n)
}
pub async fn reserve(db:&SqlitePool,user_id:&str,key_id:Option<&str>,chat_id:Option<&str>,model:Model,price:Price,output_limit:i64,idem:Option<&str>)->Result<Reserved>{
    if idem.is_some_and(|x|x.is_empty()||x.len()>180){return Err(AppError::bad())}
    let amount=maximum_reservation(&model,&price,output_limit)?;
    let req_id=core::id();let now=core::now();
    let mut tx=db.begin().await?;
    // Conditional UPDATE enforces the prepaid limit even for concurrent API clients.
    let n=sqlx::query("UPDATE wallets SET reserved_units=reserved_units+? WHERE user_id=? AND balance_units-reserved_units>=?")
        .bind(amount).bind(user_id).bind(amount).execute(&mut *tx).await?.rows_affected();
    if n!=1 {return Err(AppError::payment())}
    let inserted=sqlx::query("INSERT INTO inference_requests(id,user_id,api_key_id,chat_id,model_id,price_id,input_rate_snapshot,output_rate_snapshot,provider_input_rate_snapshot,provider_output_rate_snapshot,reserved_units,status,created_at,idempotency_scope) VALUES(?,?,?,?,?,?,?,?,?,?,?,'reserved',?,?)")
        .bind(&req_id).bind(user_id).bind(key_id).bind(chat_id).bind(&model.id).bind(&price.id)
        .bind(price.customer_input_rate).bind(price.customer_output_rate)
        .bind(price.provider_input_rate).bind(price.provider_output_rate)
        .bind(amount).bind(now).bind(idem).execute(&mut *tx).await;
    if let Err(e)=inserted {
        return Err(if let sqlx::Error::Database(ref d)=e {if d.is_unique_violation(){AppError::conflict()}else{e.into()}}else{e.into()});
    }
    sqlx::query("INSERT INTO credit_reservations(request_id,user_id,amount_units,status,created_at,updated_at) VALUES(?,?,?,'reserved',?,?)")
        .bind(&req_id).bind(user_id).bind(amount).bind(now).bind(now).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(Reserved{id:req_id,user_id:user_id.into(),model,output_limit,reserved_units:amount})
}
// Set dispatched *before* any external request, so restart recovery never refunds
// a request that might have reached the provider.
pub async fn mark_dispatched(db:&SqlitePool,request_id:&str)->Result<()>{
    let n=sqlx::query("UPDATE inference_requests SET status='running',provider_dispatched=1 WHERE id=? AND status='reserved'")
        .bind(request_id).execute(db).await?.rows_affected();
    if n!=1{return Err(AppError::conflict())} Ok(())
}
// Release credit only if a provider dispatch was definitively never attempted.
pub async fn release_undispatched(db:&SqlitePool,request_id:&str)->Result<()> {
    let mut tx=db.begin().await?;
    let row:Option<(String,i64)>=sqlx::query_as("SELECT user_id,reserved_units FROM inference_requests WHERE id=? AND status='reserved' AND provider_dispatched=0")
        .bind(request_id).fetch_optional(&mut *tx).await?;
    let (user,amount)=row.ok_or_else(AppError::conflict)?;
    let changed=sqlx::query("UPDATE inference_requests SET status='closed_no_charge',completed_at=? WHERE id=? AND status='reserved' AND provider_dispatched=0")
        .bind(core::now()).bind(request_id).execute(&mut *tx).await?.rows_affected();
    if changed!=1{return Err(AppError::conflict())}
    let changed=sqlx::query("UPDATE wallets SET reserved_units=reserved_units-? WHERE user_id=? AND reserved_units>=?")
        .bind(amount).bind(user).bind(amount).execute(&mut *tx).await?.rows_affected();
    if changed!=1{return Err(AppError::conflict())}
    let changed=sqlx::query("UPDATE credit_reservations SET status='released',updated_at=? WHERE request_id=? AND status='reserved'")
        .bind(core::now()).bind(request_id).execute(&mut *tx).await?.rows_affected();
    if changed!=1{return Err(AppError::conflict())}
    tx.commit().await?;
    Ok(())
}
// Exactly-once settlement. All wallet, reservation, request and ledger changes
// are committed together; no external network call occurs during this transaction.
pub async fn settle(db:&SqlitePool,request_id:&str,input_tokens:i64,output_tokens:i64,finish:&str)->Result<i64>{
    if input_tokens<0||output_tokens<0||finish.len()>100 {return Err(AppError::bad())}
    let mut tx=db.begin().await?;
    let row:Option<(String,i64,i64,i64,i64,i64,String)>=sqlx::query_as("SELECT user_id,reserved_units,input_rate_snapshot,output_rate_snapshot,provider_input_rate_snapshot,provider_output_rate_snapshot,status FROM inference_requests WHERE id=?")
        .bind(request_id).fetch_optional(&mut *tx).await?;
    let (user,reserved,in_rate,out_rate,p_in,p_out,status)=row.ok_or_else(AppError::not_found)?;
    if status!="running" {return Err(AppError::conflict())}
    let charge=core::total_cost(input_tokens,output_tokens,in_rate,out_rate)?;
    let provider=core::total_cost(input_tokens,output_tokens,p_in,p_out)?;
    if charge>reserved {return Err(AppError::new(axum::http::StatusCode::CONFLICT,"metering_exceeds_reservation","Usage exceeds reserved credit; reconcile manually"))}
    let changed=sqlx::query("UPDATE inference_requests SET status='settled',customer_charge_units=?,provider_cost_units=?,input_tokens=?,output_tokens=?,finish_reason=?,completed_at=? WHERE id=? AND status='running'")
        .bind(charge).bind(provider).bind(input_tokens).bind(output_tokens).bind(finish).bind(core::now()).bind(request_id)
        .execute(&mut *tx).await?.rows_affected();
    if changed!=1 {return Err(AppError::conflict())}
    let changed=sqlx::query("UPDATE wallets SET balance_units=balance_units-?,reserved_units=reserved_units-? WHERE user_id=? AND reserved_units>=? AND balance_units>=?")
        .bind(charge).bind(reserved).bind(&user).bind(reserved).bind(charge).execute(&mut *tx).await?.rows_affected();
    if changed!=1 {return Err(AppError::conflict())}
    let changed=sqlx::query("UPDATE credit_reservations SET status='settled',updated_at=? WHERE request_id=? AND status='reserved'")
        .bind(core::now()).bind(request_id).execute(&mut *tx).await?.rows_affected();
    if changed!=1{return Err(AppError::conflict())}
    if charge>0 {
        sqlx::query("INSERT INTO credit_ledger(id,user_id,kind,amount_units,related_request_id,reason,idempotency_key,created_at) VALUES(?,?,'charge',?,?,'inference',?,?)")
            .bind(core::id()).bind(&user).bind(-charge).bind(request_id).bind(format!("charge:{request_id}")).bind(core::now())
            .execute(&mut *tx).await?;
    }
    tx.commit().await?;
    Ok(charge)
}
pub async fn reconcile(db:&SqlitePool,request_id:&str)->Result<()> {
    let mut tx=db.begin().await?;
    sqlx::query("UPDATE inference_requests SET status='needs_reconciliation',completed_at=? WHERE id=? AND status IN ('reserved','running')")
        .bind(core::now()).bind(request_id).execute(&mut *tx).await?;
    sqlx::query("UPDATE credit_reservations SET status='needs_reconciliation',updated_at=? WHERE request_id=? AND status='reserved'")
        .bind(core::now()).bind(request_id).execute(&mut *tx).await?;
    tx.commit().await?;Ok(())
}
// Only refund requests with durable evidence they were NEVER dispatched.
pub async fn recover_on_start(db:&SqlitePool)->Result<()> {
    let undispatched=sqlx::query_as::<_,(String,String,i64)>("SELECT id,user_id,reserved_units FROM inference_requests WHERE status='reserved' AND provider_dispatched=0")
        .fetch_all(db).await?;
    for (id,user,amount) in undispatched {
        let mut tx=db.begin().await?;
        let n=sqlx::query("UPDATE inference_requests SET status='closed_no_charge',completed_at=? WHERE id=? AND status='reserved' AND provider_dispatched=0")
            .bind(core::now()).bind(&id).execute(&mut *tx).await?.rows_affected();
        if n==1 {
            sqlx::query("UPDATE wallets SET reserved_units=reserved_units-? WHERE user_id=? AND reserved_units>=?")
                .bind(amount).bind(&user).bind(amount).execute(&mut *tx).await?;
            sqlx::query("UPDATE credit_reservations SET status='released',updated_at=? WHERE request_id=?")
                .bind(core::now()).bind(&id).execute(&mut *tx).await?;
        }
        tx.commit().await?;
    }
    // Once dispatched, no automatic refund: the provider may have charged us.
    let dispatched=sqlx::query_as::<_,(String,)>("SELECT id FROM inference_requests WHERE status IN ('reserved','running') AND provider_dispatched=1")
        .fetch_all(db).await?;
    for (id,) in &dispatched {reconcile(db,id).await?}
    if !dispatched.is_empty() {tracing::warn!(count=dispatched.len(),"unresolved provider executions require reconciliation")}
    Ok(())
}
pub async fn admin_unresolved(AxState(s):AxState<State>,h:HeaderMap)->Result<Json<Value>>{
    let a=auth::require_session(&s,&h).await?;auth::require_admin(&a)?;
    let rows=sqlx::query_as::<_,(String,String,i64,i64)>("SELECT id,model_id,reserved_units,created_at FROM inference_requests WHERE status='needs_reconciliation' ORDER BY created_at LIMIT 250")
        .fetch_all(&s.db).await?;
    Ok(Json(json!({"requests":rows.into_iter().map(|(id,model,amount,created)|json!({"id":id,"model":model,"reserved_units":amount,"created_at":created})).collect::<Vec<_>>()})))
}
// A separate provider-metering reconciliation procedure must be implemented
// before moving unresolved reservations. No automatic admin 'release all'.
#[allow(dead_code)]pub async fn request_meta(AxState(s):AxState<State>,h:HeaderMap,Path(id):Path<String>)->Result<Json<Value>>{
    let u=auth::require_session(&s,&h).await?;
    let row:Option<(String,i64,Option<i64>)>=sqlx::query_as("SELECT status,reserved_units,customer_charge_units FROM inference_requests WHERE id=? AND user_id=?")
        .bind(id).bind(u.id).fetch_optional(&s.db).await?;
    let (status,reserved,charge)=row.ok_or_else(AppError::not_found)?;
    Ok(Json(json!({"status":status,"reserved_units":reserved,"charge_units":charge})))
}
