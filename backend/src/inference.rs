//! Validate inference, reserve funds, dispatch mock/PAP and stream results.
use crate::{
    auth,
    billing::{self, Reservation},
    id, models, App, Error, Result,
};
use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{
        sse::{Event, Sse},
        IntoResponse, Response,
    },
    Json,
};
use futures_util::StreamExt;
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::convert::Infallible;
use tokio::sync::mpsc;
use tokio::sync::oneshot;
use tokio_stream::wrappers::ReceiverStream;

#[derive(Deserialize)]
pub struct ChatSend {
    pub(crate) model: String,
    pub(crate) content: String,
    pub(crate) max_tokens: Option<i64>,
}
fn idem(h: &HeaderMap) -> Result<String> {
    match h.get("idempotency-key") {
        Some(v) => {
            let raw = v
                .to_str()
                .map_err(|_| Error::bad("Invalid idempotency key"))?;
            if raw.is_empty() || raw.len() > 128 {
                return Err(Error::bad("Invalid idempotency key"));
            }
            Ok(hex::encode(Sha256::digest(raw.as_bytes())))
        }
        None => Ok(id()),
    }
}
fn request_body(mut v: Value, r: &Reservation, stream: bool) -> Value {
    v["model"] = json!(r.model.provider_id);
    v["max_tokens"] = json!(r.output);
    v["stream"] = json!(stream);
    v["provider"] = json!({"aci_verified":true,"zdr":true});
    if stream {
        v["stream_options"] = json!({"include_usage":true});
    }
    v
}
fn validate(v: &Value) -> Result<(&str, i64, bool)> {
    let o = v
        .as_object()
        .ok_or_else(|| Error::bad("JSON object required"))?;
    for k in o.keys() {
        if !matches!(
            k.as_str(),
            "model"
                | "messages"
                | "stream"
                | "max_tokens"
                | "max_completion_tokens"
                | "temperature"
                | "top_p"
                | "stop"
                | "tools"
                | "tool_choice"
                | "parallel_tool_calls"
                | "response_format"
                | "seed"
                | "frequency_penalty"
                | "presence_penalty"
        ) {
            return Err(Error::bad("Unsupported parameter"));
        }
    }
    let model = v["model"]
        .as_str()
        .ok_or_else(|| Error::bad("model required"))?;
    let msgs = v["messages"]
        .as_array()
        .filter(|a| !a.is_empty() && a.len() <= 256)
        .ok_or_else(|| Error::bad("messages must be a non-empty array"))?;
    for m in msgs {
        let role = m["role"].as_str().unwrap_or("");
        if !matches!(role, "user" | "assistant" | "system" | "developer" | "tool") {
            return Err(Error::bad("Unsupported role"));
        }
        if !m["content"].is_string()
            && !(role == "assistant" && m["content"].is_null() && m["tool_calls"].is_array())
        {
            return Err(Error::bad(
                "Text messages only; tool calls may be structured",
            ));
        }
        if m.as_object().is_some_and(|m| {
            m.keys().any(|k| {
                !matches!(
                    k.as_str(),
                    "role" | "content" | "name" | "tool_calls" | "tool_call_id"
                )
            })
        }) {
            return Err(Error::bad("Unsupported message field"));
        }
    }
    if o.contains_key("max_tokens") && o.contains_key("max_completion_tokens") {
        return Err(Error::bad("Specify one output budget"));
    }
    let max = match o
        .get("max_tokens")
        .or_else(|| o.get("max_completion_tokens"))
    {
        Some(v) => v
            .as_i64()
            .ok_or_else(|| Error::bad("Invalid output budget"))?,
        None => 2048,
    };
    let stream = match o.get("stream") {
        Some(v) => v
            .as_bool()
            .ok_or_else(|| Error::bad("Invalid stream flag"))?,
        None => false,
    };
    Ok((model, max, stream))
}
fn prompt_size(v: &Value) -> usize {
    v.get("messages").map(|m| m.to_string().len()).unwrap_or(0)
        + v.get("tools").map(|m| m.to_string().len()).unwrap_or(0)
}
fn live_block(s: &App) -> Result<()> {
    if !s.cfg.mock && s.provider.is_none() {
        return Err(Error(
            StatusCode::SERVICE_UNAVAILABLE,
            "verification_required",
            "Live inference requires the signed provider policy and verified proxy",
        ));
    }
    Ok(())
}
pub async fn developer(
    State(s): State<App>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> Result<Response> {
    let a = auth::api(&s, &h).await?;
    run_api(s, a, h, v).await
}
pub async fn playground(
    State(s): State<App>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> Result<Response> {
    let a = auth::web(&s, &h).await?;
    run_api(s, a, h, v).await
}
async fn run_api(s: App, a: auth::Identity, h: HeaderMap, mut v: Value) -> Result<Response> {
    live_block(&s)?;
    if let Some(p) = s.provider.as_ref().filter(|p| p.trial()) {
        let (model, _, stream) = validate(&v)?;
        return crate::provider::trial::stateless(&s, p, &a, model, &v, stream, idem(&h)?).await;
    }
    let (alias, max, stream) = validate(&v)?;
    let m = models::selected(&s, alias).await?;
    crate::provider::ready(&s, &m).await?;
    if prompt_size(&v) > m.input_ceiling as usize {
        return Err(Error::bad(
            "Context exceeds conservative development byte limit",
        ));
    }
    v.as_object_mut().unwrap().remove("max_completion_tokens");
    let (r, _) = billing::reserve(&s, &a, m, max, idem(&h)?, None).await?;
    start(s, r, v, stream).await
}
pub async fn chat_send(
    State(s): State<App>,
    h: HeaderMap,
    Path(c): Path<String>,
    Json(b): Json<ChatSend>,
) -> Result<Response> {
    let a = auth::web(&s, &h).await?;
    live_block(&s)?;
    if b.content.trim().is_empty() || b.content.len() > 65536 {
        return Err(Error::bad("Invalid message"));
    }
    if let Some(p) = s.provider.as_ref().filter(|p| p.trial()) {
        return crate::provider::trial::chat(&s, p, &a, &h, &c, b).await;
    }
    let m = models::selected(&s, &b.model).await?;
    crate::provider::ready(&s, &m).await?;
    let max = b.max_tokens.unwrap_or(2048).min(m.output_ceiling);
    let (r, context) = billing::reserve(&s, &a, m, max, idem(&h)?, Some((&c, &b.content))).await?;
    let v = json!({"messages":context});
    if prompt_size(&v) > r.model.input_ceiling as usize {
        billing::release(&s.db, &r.id).await?;
        return Err(Error::bad(
            "Conversation exceeds conservative development byte limit",
        ));
    }
    start(s, r, v, true).await
}
fn error_payload() -> Value {
    json!({"error":{"code":"incomplete_inference","message":"Inference incomplete; check usage for settlement status","type":"incomplete_inference"}})
}
async fn start(s: App, r: Reservation, v: Value, stream: bool) -> Result<Response> {
    if !s.cfg.mock {
        return start_live(s, r, v, stream).await;
    }
    if stream {
        let (tx, rx) = mpsc::channel::<std::result::Result<Event, Infallible>>(32);
        tokio::spawn(async move {
            let result = execute_stream(&s, &r, v, &tx).await;
            if result.is_err() {
                let _ = billing::uncertain(&s.db, &r.id, None).await;
                let _ = billing::release(&s.db, &r.id).await;
                let _ = tx
                    .send(Ok(Event::default().data(error_payload().to_string())))
                    .await;
            }
        });
        Ok(Sse::new(ReceiverStream::new(rx)).into_response())
    } else {
        let task = tokio::spawn(async move {
            let result = execute_json(&s, &r, v).await;
            if result.is_err() {
                let _ = billing::uncertain(&s.db, &r.id, None).await;
                let _ = billing::release(&s.db, &r.id).await;
            }
            result
        });
        let v = task.await.map_err(|_| Error::internal())??;
        Ok(Json(v).into_response())
    }
}
fn usage(v: &Value) -> Option<(i64, i64)> {
    let i = v["usage"]["prompt_tokens"].as_i64()?;
    let o = v["usage"]["completion_tokens"].as_i64()?;
    if i < 0
        || o < 0
        || i.checked_add(o).is_none()
        || v["usage"]
            .get("total_tokens")
            .is_some_and(|t| t.as_i64() != i.checked_add(o))
    {
        return None;
    }
    Some((i, o))
}
fn chunk(r: &Reservation, delta: Value, finish: Value) -> Value {
    json!({"id":format!("chatcmpl-{}",r.id),"object":"chat.completion.chunk","created":crate::now(),"model":r.model.alias,"choices":[{"index":0,"delta":delta,"finish_reason":finish}]})
}
fn mock_text(v: &Value) -> String {
    if v["tools"].as_array().is_some_and(|x| !x.is_empty()) {
        "Mock mode: tool definitions received; no tools executed.".into()
    } else {
        "This is a simulated 3apes response. No prompt was sent to an external model.".into()
    }
}
fn mock_usage(r: &Reservation, v: &Value, text: &str) -> (i64, i64) {
    (
        (prompt_size(v) as i64).min(r.model.input_ceiling),
        (text.split_whitespace().count() as i64).min(r.output),
    )
}
fn mock_output(r: &Reservation, v: &Value) -> String {
    mock_text(v)
        .split_whitespace()
        .take(r.output as usize)
        .collect::<Vec<_>>()
        .join(" ")
}
async fn execute_json(s: &App, r: &Reservation, v: Value) -> Result<Value> {
    billing::dispatch(&s.db, &r.id).await?;
    if !s.cfg.mock {
        return Err(Error::internal());
    }
    let text = mock_output(r, &v);
    let (i, o) = mock_usage(r, &v, &text);
    billing::settle(&s.db, &r.id, i, o, None, true, None, "mock simulated usage").await?;
    Ok(
        json!({"id":format!("chatcmpl-{}",r.id),"object":"chat.completion","created":crate::now(),"model":r.model.alias,"choices":[{"index":0,"message":{"role":"assistant","content":text},"finish_reason":"stop"}],"usage":{"prompt_tokens":i,"completion_tokens":o,"total_tokens":i+o}}),
    )
}
async fn emit(tx: &mpsc::Sender<std::result::Result<Event, Infallible>>, v: Value) -> Result<()> {
    tx.send(Ok(Event::default().data(v.to_string())))
        .await
        .map_err(|_| Error::conflict("Client disconnected"))
}
async fn execute_stream(
    s: &App,
    r: &Reservation,
    v: Value,
    tx: &mpsc::Sender<std::result::Result<Event, Infallible>>,
) -> Result<()> {
    billing::dispatch(&s.db, &r.id).await?;
    if !s.cfg.mock {
        return Err(Error::internal());
    }
    let text = mock_output(r, &v);
    let (i, o) = mock_usage(r, &v, &text);
    emit(tx, chunk(r, json!({"role":"assistant"}), Value::Null)).await?;
    let mut partial = String::new();
    for word in text.split_inclusive(' ') {
        partial.push_str(word);
        billing::partial(&s.db, r, &partial).await?;
        emit(tx, chunk(r, json!({"content":word}), Value::Null)).await?;
        tokio::time::sleep(std::time::Duration::from_millis(18)).await;
    }
    billing::settle(&s.db, &r.id, i, o, None, true, None, "mock simulated usage").await?;
    emit(tx, chunk(r, json!({}), json!("stop"))).await?;
    emit(tx,json!({"id":format!("chatcmpl-{}",r.id),"object":"chat.completion.chunk","created":crate::now(),"model":r.model.alias,"choices":[],"usage":{"prompt_tokens":i,"completion_tokens":o,"total_tokens":i+o}})).await?;
    let _ = tx.send(Ok(Event::default().data("[DONE]"))).await;
    Ok(())
}
// Incremental SSE decoder: bounded event buffer, CRLF and multi-line data support.
#[derive(Default)]
pub struct Decoder {
    buf: Vec<u8>,
    data: Vec<String>,
}
impl Decoder {
    pub fn push(&mut self, bytes: &[u8]) -> Result<Vec<String>> {
        self.buf.extend_from_slice(bytes);
        if self.buf.len() > 2 * 1024 * 1024 {
            return Err(Error::bad("Provider SSE buffer exceeded"));
        }
        let mut events = Vec::new();
        while let Some(n) = self.buf.iter().position(|b| *b == b'\n') {
            let line = self.buf.drain(..=n).collect::<Vec<_>>();
            let line = std::str::from_utf8(&line)
                .map_err(|_| Error::bad("Invalid SSE UTF-8"))?
                .trim_end_matches(['\r', '\n']);
            if line.is_empty() {
                if !self.data.is_empty() {
                    events.push(self.data.join("\n"));
                    self.data.clear();
                }
            } else if let Some(d) = line.strip_prefix("data:") {
                self.data.push(d.strip_prefix(' ').unwrap_or(d).to_owned());
                if self.data.iter().map(String::len).sum::<usize>() > 2 * 1024 * 1024 {
                    return Err(Error::bad("SSE event exceeded"));
                }
            }
        }
        Ok(events)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn model_identity_and_usage() {
        assert!(same_model(Some(&json!("approved")), "approved", false));
        assert!(!same_model(Some(&json!("other")), "approved", true));
        assert!(!same_model(None, "approved", false));
        assert_eq!(
            usage(&json!({"usage":{"prompt_tokens":34,"completion_tokens":2,"total_tokens":36}})),
            Some((34, 2))
        );
        assert_eq!(
            usage(&json!({"usage":{"prompt_tokens":34,"completion_tokens":2,"total_tokens":37}})),
            None
        );
        assert_eq!(
            usage(
                &json!({"usage":{"prompt_tokens":34,"completion_tokens":2,"total_tokens":"unknown"}})
            ),
            None
        );
    }
    #[test]
    fn split_sse() {
        let mut d = Decoder::default();
        assert!(d.push(b"data: {\"a\":").unwrap().is_empty());
        assert_eq!(
            d.push(b"1}\r\n\r\ndata: [DONE]\n\n").unwrap(),
            vec!["{\"a\":1}", "[DONE]"]
        );
    }
    #[test]
    fn rejects_provider_override() {
        assert!(validate(
            &json!({"model":"m","messages":[{"role":"user","content":"x"}],"provider":{}})
        )
        .is_err());
    }
}

fn provider_error() -> Error {
    Error(
        StatusCode::BAD_GATEWAY,
        "provider_response_invalid",
        "Provider response incomplete or unverified; check execution usage",
    )
}
fn provider_http_error(up: &reqwest::Response, r: &Reservation) -> Response {
    let st = up.status();
    let status = if st.is_client_error() || st.is_server_error() {
        st
    } else {
        StatusCode::BAD_GATEWAY
    };
    let mut res=(status,Json(json!({"error":{"code":"provider_error","type":"provider_error","message":"Provider rejected or failed the request; check usage for settlement status"},"execution_id":r.id}))).into_response();
    if let Some(h) = up.headers().get(axum::http::header::RETRY_AFTER) {
        res.headers_mut()
            .insert(axum::http::header::RETRY_AFTER, h.clone());
    }
    res
}
async fn fail_execution(s: &App, r: &Reservation) {
    let _ = billing::uncertain(&s.db, &r.id, None).await;
    let _ = billing::release(&s.db, &r.id).await;
}
async fn start_live(s: App, r: Reservation, v: Value, stream: bool) -> Result<Response> {
    let (mut response_tx, response_rx) = oneshot::channel::<Response>();
    tokio::spawn(async move {
        let p = match s.provider.as_ref() {
            Some(p) => p.clone(),
            None => {
                fail_execution(&s, &r).await;
                let _ = response_tx.send(provider_error().into_response());
                return;
            }
        };
        if let Err(e) = crate::provider::ready(&s, &r.model).await {
            fail_execution(&s, &r).await;
            let _ = response_tx.send(e.into_response());
            return;
        }
        // Session selection is local to PAP. Failure here incurs no model charge.
        let sessions = match p.selected_sessions(&r.model.provider_id).await {
            Ok(ids) => ids,
            Err(e) => {
                let _ = billing::release(&s.db, &r.id).await;
                let _ = response_tx.send(e.into_response());
                return;
            }
        };
        if response_tx.is_closed() || !s.security.as_ref().is_some_and(|sec| sec.valid()) {
            let _ = billing::release(&s.db, &r.id).await;
            return;
        }
        if let Err(e) = billing::dispatch(&s.db, &r.id).await {
            fail_execution(&s, &r).await;
            let _ = response_tx.send(e.into_response());
            return;
        }
        let upstream = tokio::select! {r=p.send(request_body(v,&r,stream),sessions)=>r,_=response_tx.closed()=>{fail_execution(&s,&r).await;return}};
        let (upstream, credential) = match upstream {
            Ok(up) => up,
            Err(e) => {
                fail_execution(&s, &r).await;
                let _ = response_tx.send(e.into_response());
                return;
            }
        };
        if upstream.status() != StatusCode::OK {
            let res = provider_http_error(&upstream, &r);
            fail_execution(&s, &r).await;
            let _ = response_tx.send(res);
            return;
        }
        if upstream.headers().get_all("x-receipt-id").iter().count() != 1 {
            fail_execution(&s, &r).await;
            let _ = response_tx.send(provider_error().into_response());
            return;
        }
        let receipt = match upstream
            .headers()
            .get("x-receipt-id")
            .and_then(|v| v.to_str().ok())
            .filter(|v| crate::provider::receipt_id(v))
        {
            Some(v) => v.to_owned(),
            None => {
                fail_execution(&s, &r).await;
                let _ = response_tx.send(provider_error().into_response());
                return;
            }
        };
        if let Err(e) = billing::note_receipt(&s.db, &r.id, &receipt).await {
            fail_execution(&s, &r).await;
            let _ = response_tx.send(e.into_response());
            return;
        }
        if stream {
            let (tx, rx) = mpsc::channel::<std::result::Result<Event, Infallible>>(32);
            let res = Sse::new(ReceiverStream::new(rx)).into_response();
            if response_tx.send(res).is_err() {
                fail_execution(&s, &r).await;
                return;
            }
            if live_stream(&s, &r, upstream, &receipt, credential.as_str(), &tx)
                .await
                .is_err()
            {
                fail_execution(&s, &r).await;
                let _ = tx
                    .send(Ok(Event::default().data(error_payload().to_string())))
                    .await;
            }
        } else {
            let result = tokio::select! {r=live_json(&s,&r,upstream,&receipt,credential.as_str())=>r,_=response_tx.closed()=>{fail_execution(&s,&r).await;return}};
            match result {
                Ok(v) => {
                    let _ = response_tx.send(Json(v).into_response());
                }
                Err(e) => {
                    fail_execution(&s, &r).await;
                    let _ = response_tx.send(e.into_response());
                }
            }
        }
    });
    response_rx.await.map_err(|_| Error::internal())
}
fn same_model(value: Option<&Value>, expected: &str, stream: bool) -> bool {
    match value {
        None => stream, // A final usage-only event may omit the model.
        Some(v) => v.as_str() == Some(expected),
    }
}
fn sanitize(mut v: Value, r: &Reservation, stream: bool) -> Result<Value> {
    let obj = v.as_object_mut().ok_or_else(provider_error)?;
    if obj.contains_key("error") || !same_model(obj.get("model"), &r.model.provider_id, stream) {
        return Err(provider_error());
    }
    let choices = obj
        .get("choices")
        .and_then(Value::as_array)
        .ok_or_else(provider_error)?;
    if choices.len() > 1 || choices.iter().any(|c| c["index"].as_i64() != Some(0)) {
        return Err(provider_error());
    }
    let allowed = [
        "id",
        "object",
        "created",
        "model",
        "choices",
        "usage",
        "system_fingerprint",
    ];
    obj.retain(|k, _| allowed.contains(&k.as_str()));
    obj.insert("id".into(), json!(format!("chatcmpl-{}", r.id)));
    obj.insert("model".into(), json!(r.model.alias));
    obj.insert(
        "object".into(),
        json!(if stream {
            "chat.completion.chunk"
        } else {
            "chat.completion"
        }),
    );
    obj.entry("created".to_string())
        .or_insert(json!(crate::now()));
    Ok(v)
}
async fn settle_verified(
    s: &App,
    r: &Reservation,
    receipt: &str,
    credential: &str,
    chat_reply: Option<&str>,
    (i, o): (i64, i64),
) -> Result<()> {
    if i > r.model.input_ceiling || o > r.output {
        billing::metering_incident(&s.db, r, i, o).await?;
        return Err(Error::conflict(
            "Provider exceeded approved billing ceiling; model suspended",
        ));
    }
    let p = s.provider.as_ref().ok_or_else(provider_error)?;
    let mut valid = false;
    for _ in 0..3 {
        if p.receipt(receipt, credential).await.is_ok() {
            valid = true;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
    }
    if !valid
        || !s.security.as_ref().is_some_and(|sec| sec.valid())
        || !p.approved(
            &r.model.provider_id,
            r.model.input_ceiling,
            r.model.output_ceiling,
            r.model.provider_input,
            r.model.provider_output,
        )
    {
        return Err(provider_error());
    }
    if let Some(text) = chat_reply {
        billing::partial(&s.db, r, text).await?;
    }
    billing::settle(
        &s.db,
        &r.id,
        i,
        o,
        Some(receipt),
        true,
        None,
        "verified provider receipt and reported token usage",
    )
    .await
}
async fn live_json(
    s: &App,
    r: &Reservation,
    up: reqwest::Response,
    receipt: &str,
    credential: &str,
) -> Result<Value> {
    let mut bytes = Vec::new();
    let mut stream = up.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|_| provider_error())?;
        if bytes.len().saturating_add(chunk.len()) > 32 * 1024 * 1024 {
            return Err(provider_error());
        }
        bytes.extend_from_slice(&chunk);
    }
    let raw: Value = serde_json::from_slice(&bytes).map_err(|_| provider_error())?;
    let counts = usage(&raw).ok_or_else(provider_error)?;
    let v = sanitize(raw, r, false)?;
    let choice = v["choices"]
        .as_array()
        .and_then(|a| a.first())
        .ok_or_else(provider_error)?;
    if !choice["finish_reason"].is_string() || !choice["message"].is_object() {
        return Err(provider_error());
    }
    settle_verified(s, r, receipt, credential, None, counts).await?;
    Ok(v)
}
async fn live_stream(
    s: &App,
    r: &Reservation,
    up: reqwest::Response,
    receipt: &str,
    credential: &str,
    tx: &mpsc::Sender<std::result::Result<Event, Infallible>>,
) -> Result<()> {
    if !up
        .headers()
        .get(axum::http::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("text/event-stream"))
    {
        return Err(provider_error());
    }
    let mut decoder = Decoder::default();
    let mut bytes = up.bytes_stream();
    let mut counts: Option<(i64, i64)> = None;
    let mut done = false;
    let mut finished = false;
    let mut partial = String::new();
    // Hold every provider frame until receipt, metering and settlement succeed.
    let mut pending = Vec::new();
    let mut size: usize = 0;
    loop {
        let next = tokio::select! {n=bytes.next()=>n,_=tx.closed()=>return Err(Error::conflict("Client disconnected"))};
        let Some(chunk) = next else { break };
        let chunk = chunk.map_err(|_| provider_error())?;
        size = size.saturating_add(chunk.len());
        if size > 16 * 1024 * 1024 {
            return Err(provider_error());
        }
        for frame in decoder.push(&chunk)? {
            if pending.len() >= 32768 {
                return Err(provider_error());
            }
            if done {
                return Err(provider_error());
            }
            if frame == "[DONE]" {
                done = true;
                continue;
            }
            let v: Value = serde_json::from_str(&frame).map_err(|_| provider_error())?;
            if !v["usage"].is_null() {
                let n = usage(&v).ok_or_else(provider_error)?;
                if counts.is_some() {
                    return Err(provider_error());
                }
                counts = Some(n)
            }
            if v["choices"].as_array().is_some_and(|c| !c.is_empty())
                && (finished || v["model"].as_str() != Some(&r.model.provider_id))
            {
                return Err(provider_error());
            }
            let v = sanitize(v, r, true)?;
            if let Some(c) = v["choices"].as_array().and_then(|a| a.first()) {
                if c["finish_reason"].is_string() {
                    if finished {
                        return Err(provider_error());
                    }
                    finished = true
                }
                if let Some(content) = c["delta"]["content"].as_str() {
                    if r.chat.is_some() {
                        if partial.len().saturating_add(content.len()) > 16 * 1024 * 1024 {
                            return Err(provider_error());
                        }
                        partial.push_str(content);
                    }
                }
            }
            pending.push(v);
        }
    }
    if !done || !finished || !decoder.buf.is_empty() || !decoder.data.is_empty() {
        return Err(provider_error());
    }
    settle_verified(
        s,
        r,
        receipt,
        credential,
        r.chat.as_ref().map(|_| partial.as_str()),
        counts.ok_or_else(provider_error)?,
    )
    .await?;
    for frame in pending {
        emit(tx, frame).await?;
    }
    let _ = tx.send(Ok(Event::default().data("[DONE]"))).await;
    Ok(())
}
