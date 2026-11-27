use crate::{auth,billing,core::{self,AppError,Result,State},models};
use axum::{body::{Body,Bytes},extract::{Path,State as AxState},http::{header,HeaderMap,HeaderValue,StatusCode},response::{IntoResponse,Response},Json};
use futures_util::StreamExt;
use serde::Deserialize;
use serde_json::{json,Value};
use std::convert::Infallible;
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;

#[derive(Deserialize)]
pub struct ChatSend { pub content:String,pub model:String,pub max_tokens:Option<i64> }
#[derive(Deserialize)]
pub struct NewChat { pub title:Option<String> }
#[derive(Deserialize)]
pub struct Completion {
    pub model:String,pub messages:Vec<Value>,pub stream:Option<bool>,
    pub max_tokens:Option<i64>,pub max_completion_tokens:Option<i64>,
    pub temperature:Option<f64>,pub top_p:Option<f64>,
    pub tools:Option<Value>,pub tool_choice:Option<Value>,
    pub response_format:Option<Value>,
}

pub async fn chats(AxState(s):AxState<State>,h:HeaderMap)->Result<Json<Value>>{
    let u=auth::require_session(&s,&h).await?;
    let rows=sqlx::query_as::<_,(String,String,i64)>("SELECT id,title,created_at FROM chats WHERE user_id=? ORDER BY created_at DESC LIMIT 200")
        .bind(u.id).fetch_all(&s.db).await?;
    Ok(Json(json!({"chats":rows.into_iter().map(|(id,title,created_at)|json!({"id":id,"title":title,"created_at":created_at})).collect::<Vec<_>>()})))
}
pub async fn new_chat(AxState(s):AxState<State>,h:HeaderMap,Json(i):Json<NewChat>)->Result<Json<Value>>{
    let u=auth::require_session(&s,&h).await?;
    let title=i.title.unwrap_or_else(||"New chat".to_owned());
    let title:String=title.trim().chars().take(90).collect();
    let title=if title.is_empty(){"New chat".to_owned()}else{title};
    let id=core::id();
    sqlx::query("INSERT INTO chats(id,user_id,title,created_at) VALUES(?,?,?,?)")
        .bind(&id).bind(u.id).bind(&title).bind(core::now()).execute(&s.db).await?;
    Ok(Json(json!({"id":id,"title":title})))
}
pub async fn chat_detail(AxState(s):AxState<State>,h:HeaderMap,Path(id):Path<String>)->Result<Json<Value>>{
    let u=auth::require_session(&s,&h).await?;
    let exists:Option<i64>=sqlx::query_scalar("SELECT 1 FROM chats WHERE id=? AND user_id=?")
        .bind(&id).bind(u.id).fetch_optional(&s.db).await?;
    if exists.is_none(){return Err(AppError::not_found())}
    let msgs=sqlx::query_as::<_,(String,String,String,Option<String>,String,i64)>(
        "SELECT id,role,content,model_id,status,created_at FROM messages WHERE chat_id=? ORDER BY created_at,rowid")
        .bind(id).fetch_all(&s.db).await?;
    Ok(Json(json!({"messages":msgs.into_iter().map(|(id,role,content,model,status,created_at)|json!({"id":id,"role":role,"content":content,"model":model,"status":status,"created_at":created_at})).collect::<Vec<_>>()})))
}
pub async fn delete_chat(AxState(s):AxState<State>,h:HeaderMap,Path(id):Path<String>)->Result<Json<Value>>{
    let u=auth::require_session(&s,&h).await?;
    let n=sqlx::query("DELETE FROM chats WHERE id=? AND user_id=?").bind(id).bind(u.id).execute(&s.db).await?.rows_affected();
    if n!=1{return Err(AppError::not_found())}
    Ok(Json(json!({"deleted":true})))
}
fn validate_messages(messages:&[Value])->Result<()> {
    if messages.is_empty()||messages.len()>128{return Err(AppError::bad())}
    for m in messages {
        let role=m.get("role").and_then(Value::as_str).ok_or_else(AppError::bad)?;
        if !matches!(role,"system"|"developer"|"user"|"assistant"|"tool"){return Err(AppError::bad())}
        // The text-chat path intentionally rejects image/audio multipart content.
        let content=m.get("content");
        if content.is_some_and(|v|!v.is_null()&&!v.is_string()){return Err(AppError::bad())}
        if content.is_none()&&m.get("tool_calls").is_none(){return Err(AppError::bad())}
    }
    Ok(())
}
fn upstream_body(i:&Completion,provider_model:&str,limit:i64)->Result<Value>{
    validate_messages(&i.messages)?;
    if !i.temperature.is_none_or(|x|x.is_finite()&& (0.0..=2.0).contains(&x)) || !i.top_p.is_none_or(|x|x.is_finite()&&(0.0..=1.0).contains(&x)){return Err(AppError::bad())}
    let mut obj=json!({"model":provider_model,"messages":i.messages,"stream":i.stream.unwrap_or(false)});
    if i.max_completion_tokens.is_some() && i.max_tokens.is_none(){obj["max_completion_tokens"]=json!(limit)}else{obj["max_tokens"]=json!(limit)}
    if i.stream.unwrap_or(false) {obj["stream_options"]=json!({"include_usage":true});}
    if let Some(v)=i.temperature{obj["temperature"]=json!(v)}
    if let Some(v)=i.top_p{obj["top_p"]=json!(v)}
    if let Some(v)=&i.tools{obj["tools"]=v.clone()}
    if let Some(v)=&i.tool_choice{obj["tool_choice"]=v.clone()}
    if let Some(v)=&i.response_format{obj["response_format"]=v.clone()}
    Ok(obj)
}
pub async fn send_chat(AxState(s):AxState<State>,h:HeaderMap,Path(chat_id):Path<String>,Json(i):Json<ChatSend>)->Result<Response>{
    let u=auth::require_session(&s,&h).await?;
    let found:Option<i64>=sqlx::query_scalar("SELECT 1 FROM chats WHERE id=? AND user_id=?")
        .bind(&chat_id).bind(&u.id).fetch_optional(&s.db).await?;
    if found.is_none(){return Err(AppError::not_found())}
    if i.content.trim().is_empty()||i.content.len()>32_000{return Err(AppError::bad())}
    let rows=sqlx::query_as::<_,(String,String)>("SELECT role,content FROM (SELECT rowid,role,content FROM messages WHERE chat_id=? AND status='complete' ORDER BY rowid DESC LIMIT 50) ORDER BY rowid")
        .bind(&chat_id).fetch_all(&s.db).await?;
    let mut messages:Vec<Value>=rows.into_iter().map(|(role,content)|json!({"role":role,"content":content})).collect();
    messages.push(json!({"role":"user","content":i.content}));
    let p=Completion{model:i.model,messages,stream:Some(true),max_tokens:i.max_tokens,max_completion_tokens:None,temperature:None,top_p:None,tools:None,tool_choice:None,response_format:None};
    // Only after the credit reservation succeeds do we store the user's new prompt.
    execute(s,&u.id,None,Some(chat_id),p,None).await
}
pub async fn complete_api(AxState(s):AxState<State>,h:HeaderMap,Json(i):Json<Completion>)->Result<Response>{
    let p=auth::require_api_key(&s,&h).await?;
    let idem=h.get("idempotency-key").and_then(|v|v.to_str().ok());
    execute(s,&p.user.id,Some(p.key_id),None,i,idem.map(ToString::to_string)).await
}
async fn execute(s:State,user_id:&str,key_id:Option<String>,chat_id:Option<String>,i:Completion,idem:Option<String>)->Result<Response>{
    if !s.cfg.inference_enabled {return Err(AppError::new(StatusCode::SERVICE_UNAVAILABLE,"inference_disabled","Inference is disabled until deployment security is verified"))}
    if s.cfg.provider_base.is_empty() {return Err(AppError::unavailable())}
    let model=models::get_model(&s.db,&i.model).await?;
    let price=models::latest_price(&s.db,&model.id).await?;
    let max_tokens=i.max_tokens.or(i.max_completion_tokens).unwrap_or(1024.min(model.max_output_tokens));
    if max_tokens<=0 || max_tokens>model.max_output_tokens{return Err(AppError::bad())}
    // Safe maximum billing requires a verified provider token-cap contract.
    // Reserve full configured input cap because exact tokenization is unknown.
    let payload=upstream_body(&i,&model.provider_id,max_tokens)?;
    let raw=serde_json::to_vec(&payload).map_err(|_|AppError::bad())?;
    if raw.len()>512_000{return Err(AppError::bad())}
    let reservation=billing::reserve(&s.db,user_id,key_id.as_deref(),chat_id.as_deref(),model,price,max_tokens,idem.as_deref()).await?;
    if let Some(chat_id)=&chat_id {
        let content=i.messages.last().and_then(|m|m.get("content")).and_then(Value::as_str).unwrap_or("");
        if let Err(e)=sqlx::query("INSERT INTO messages(id,chat_id,role,content,status,created_at) VALUES(?,?,'user',?,'complete',?)")
            .bind(core::id()).bind(chat_id).bind(content).bind(core::now()).execute(&s.db).await {
            tracing::error!(error=%e,"failed to save chat prompt");
            billing::release_undispatched(&s.db,&reservation.id).await?;
            return Err(AppError::internal());
        }
    }
    // Persist possible dispatch BEFORE network I/O; never treat send() errors as unbilled.
    billing::mark_dispatched(&s.db,&reservation.id).await?;
    let url=format!("{}/chat/completions",s.cfg.provider_base.trim_end_matches('/'));
    let mut req=s.http.post(url).header("content-type","application/json").body(raw);
    if !s.cfg.provider_key.is_empty(){req=req.bearer_auth(&s.cfg.provider_key)}
    let upstream=match req.send().await {
        Ok(x)=>x,
        Err(e)=>{billing::reconcile(&s.db,&reservation.id).await?;return Err(e.into())}
    };
    if !upstream.status().is_success(){
        tracing::warn!(status=%upstream.status(),"provider rejected inference");
        billing::reconcile(&s.db,&reservation.id).await?;
        return Err(AppError::new(StatusCode::BAD_GATEWAY,"upstream_error","Provider rejected the request"));
    }
    if !i.stream.unwrap_or(false) {
        let value:Value=match upstream.json().await {
            Ok(v)=>v,Err(e)=>{billing::reconcile(&s.db,&reservation.id).await?;return Err(e.into())}
        };
        let tokens=usage(&value);
        let Some((input,output))=tokens else {billing::reconcile(&s.db,&reservation.id).await?;return Err(AppError::new(StatusCode::BAD_GATEWAY,"usage_missing","Provider usage unavailable; reserved funds require reconciliation"))};
        let reason=value.pointer("/choices/0/finish_reason").and_then(Value::as_str).unwrap_or("unknown");
        if billing::settle(&s.db,&reservation.id,input,output,reason).await.is_err(){
            billing::reconcile(&s.db,&reservation.id).await?;
            return Err(AppError::new(StatusCode::BAD_GATEWAY,"settlement_failed","Inference needs billing reconciliation"));
        }
        return Ok(Json(value).into_response());
    }
    let (tx,rx)=mpsc::channel::<String>(32);
    let is_chat=chat_id.is_some();
    tokio::spawn(async move {stream_worker(s,upstream,reservation.id,chat_id,is_chat,tx).await;});
    let stream=ReceiverStream::new(rx).map(|chunk|Ok::<Bytes,Infallible>(Bytes::from(chunk)));
    let mut response=Response::new(Body::from_stream(stream));
    response.headers_mut().insert(header::CONTENT_TYPE,HeaderValue::from_static("text/event-stream"));
    response.headers_mut().insert(header::CACHE_CONTROL,HeaderValue::from_static("no-cache"));
    response.headers_mut().insert("x-accel-buffering",HeaderValue::from_static("no"));
    Ok(response)
}
fn usage(v:&Value)->Option<(i64,i64)>{
    let u=v.get("usage")?;
    let input=u.get("prompt_tokens").or_else(||u.get("input_tokens"))?.as_i64()?;
    let output=u.get("completion_tokens").or_else(||u.get("output_tokens"))?.as_i64()?;
    if input<0||output<0{return None}Some((input,output))
}
async fn stream_worker(s:State,upstream:reqwest::Response,request_id:String,chat_id:Option<String>,chat:bool,tx:mpsc::Sender<String>){
    let mut bytes=upstream.bytes_stream();
    let mut pending=Vec::<u8>::new();
    let mut text=String::new();
    let mut reported=None::<(i64,i64)>;
    let mut finish=String::from("unknown");
    let mut done=false;
    let mut interrupted=false;
    'read:loop {
        // Explicit disconnection policy: cancel the upstream fetch best-effort.
        let item=tokio::select! {
            _ = tx.closed() => {interrupted=true;break 'read;},
            n = bytes.next() => n,
        };
        let piece=match item {Some(Ok(b))=>b,Some(Err(_))|None=>{interrupted=true;break 'read;}};
        pending.extend_from_slice(&piece);
        if pending.len()>1_000_000 {interrupted=true;break 'read;}
        while let Some(pos)=pending.iter().position(|c|*c==b'\n') {
            let line=pending.drain(..=pos).collect::<Vec<u8>>();
            let line=match std::str::from_utf8(&line){Ok(v)=>v.trim(),Err(_)=>{interrupted=true;break 'read;}};
            let Some(data)=line.strip_prefix("data:") else {continue};
            let data=data.trim();
            if data=="[DONE]" {done=true;break 'read;}
            let v:Value=match serde_json::from_str(data){Ok(v)=>v,Err(_)=>{interrupted=true;break 'read;}};
            if let Some(u)=usage(&v){reported=Some(u)}
            if let Some(reason)=v.pointer("/choices/0/finish_reason").and_then(Value::as_str){finish=reason.to_owned()}
            if chat {
                if let Some(delta)=v.pointer("/choices/0/delta/content").and_then(Value::as_str){
                    if text.len().saturating_add(delta.len())>1_000_000 {interrupted=true;break 'read;}
                    text.push_str(delta);
                    let payload=format!("event: token\ndata: {}\n\n",json!({"text":delta}));
                    if tx.send(payload).await.is_err(){interrupted=true;break 'read;}
                }
            } else {
                // Preserve provider tool-call fragments and other OpenAI-compatible chunks.
                if tx.send(format!("data: {data}\n\n")).await.is_err(){interrupted=true;break 'read;}
            }
        }
    }
    let successful=done&&!interrupted&&reported.is_some();
    let charge_ok=if let (true,Some((input,output)))=(successful,reported) {
        billing::settle(&s.db,&request_id,input,output,&finish).await.is_ok()
    }else{false};
    if !charge_ok {
        if let Err(e)=billing::reconcile(&s.db,&request_id).await {tracing::error!(error=%e,"unable to mark request for reconciliation")}
    }
    if let Some(chat_id)=chat_id {
        let status=if charge_ok{"complete"}else{"partial"};
        if let Err(e)=sqlx::query("INSERT INTO messages(id,chat_id,role,content,model_id,status,created_at) SELECT ?,?,'assistant',?,model_id,?,? FROM inference_requests WHERE id=?")
            .bind(core::id()).bind(chat_id).bind(&text).bind(status).bind(core::now()).bind(&request_id).execute(&s.db).await {
            tracing::error!(error=%e,"assistant persistence failed")
        }
    }
    if charge_ok {
        let message=if chat {format!("event: done\ndata: {}\n\n",json!({"request_id":request_id}))} else {"data: [DONE]\n\n".into()};
        let _=tx.send(message).await;
    }else{
        let message=if chat {format!("event: error\ndata: {}\n\n",json!({"error":"Interrupted or unmetered; reservation awaiting reconciliation","request_id":request_id}))}else{
            format!("event: error\ndata: {}\n\n",json!({"error":{"code":"usage_unavailable","message":"Reservation awaiting reconciliation"},"request_id":request_id}))
        };
        let _=tx.send(message).await;
    }
}
#[cfg(test)]mod tests {
    use super::*;
    #[test]fn token_usage(){assert_eq!(usage(&json!({"usage":{"prompt_tokens":3,"completion_tokens":5}})),Some((3,5)));assert_eq!(usage(&json!({"usage":null})),None);}
    #[test]fn messages_validation(){assert!(validate_messages(&[json!({"role":"user","content":"hi"})]).is_ok());assert!(validate_messages(&[json!({"role":"user","content":["image"]})]).is_err());}
}
