//! Operator-funded, invite-only hardware test. No commercial model, price or wallet rows.
//! Protocol v1 binds the exact trial profile below through the signed router image.
use super::*;
use crate::{auth::Identity, inference::ChatSend};
use axum::{
    http::HeaderMap,
    response::{sse::Event, IntoResponse, Response, Sse},
    Json,
};
use serde_json::json;
use sha2::{Digest, Sha256};
use sqlx::{Row, SqlitePool};

pub(super) const PROTOCOL: &str = "3apes-invite-qwen-beta-v1";
const MODEL: &str = "qwen/qwen-2.5-7b-instruct";
const FP: &str = "d9e603c9523b16bdaf2576eaaaefab5eb6cbf916e99982a07974e59615c2b512";
const ALIAS: &str = "qwen-beta";

const CLAIMS: [&str; 4] = [
    "tee_attested=hardware_proven",
    "tcb_up_to_date=hardware_proven",
    "no_unattested_accelerators=hardware_proven",
    "os_known_good=verifier_derived",
];
static ACTIVE: Mutex<()> = Mutex::const_new(());
pub(super) fn valid_policy(p: &Policy) -> bool {
    p.protocol == PROTOCOL
        && p.models.is_empty()
        && p.session_ids.is_empty()
        && p.not_before > 0
        && p.not_after > p.not_before
        && p.not_after - p.not_before <= 604800
        && p.compose_hash == "9eb88e1681f6e177beb1fb61835f5d1bc4511970f5450798902df42082e057c6"
        && p.app_id == "6d86f66284694c6aa0db98edcf538248aeb3f10f"
        && p.kms_root == "026f8ca0d039b0b110583a126420fbc738c5bea4870175a2247f8ea22044635bee"
}
fn operator(a: &Identity) -> bool {
    a.admin && a.key.is_none()
}
fn gate(s: &App, p: &Provider, a: &Identity) -> Result<()> {
    if !(operator(a) || a.key.is_some() || a.user.starts_with("guest-"))
        || s.cfg.mock
        || s.cfg.signup
        || !valid_policy(&p.policy)
        || !p.policy.current()
        || !s.security.as_ref().is_some_and(|r| r.valid())
    {
        return Err(Error::denied());
    }
    Ok(())
}
async fn catalog(s: &App, fresh: bool) -> Result<()> {
    crate::catalog::refresh(s, fresh).await?;
    if crate::catalog::fingerprint(s, MODEL).await? != FP {
        return Err(Error::conflict("Trial catalog changed"));
    }
    Ok(())
}
pub(crate) async fn list(s: &App, p: &Provider, a: &Identity) -> Result<Json<Value>> {
    if !crate::beta::member(&s.db, &a.user).await? {
        return Ok(Json(json!({"data":[]})));
    }
    gate(s, p, a)?;
    catalog(s, false).await?;
    let on = crate::beta::enabled(&s.db).await?;
    Ok(Json(
        json!({"data":[{"id":ALIAS,"name":"Qwen 2.5 7B · Private beta · synthetic text only","capability":"chat","object":"model","created":0,"owned_by":"3apes","enabled":on,"status":if on{"available"}else{"paused"},"input_ceiling":8192,"output_ceiling":512,"customer_input":0,"customer_output":0}]}),
    ))
}
fn trial_target() -> SessionTarget {
    SessionTarget {
        upstream_name: "phala-416".into(),
        app_id: "12af0aa4f9c0a4ec8564cdbca7479cbf04c5ea97".into(),
        compose_hash: "ea25055fa7490359fcc2e067fc5a8a6ce464a465a5dcf66511ab30d7fa989eb4".into(),
        os_image_hash: "e6cd2f2dad00b90830f6e4b647d98056e580590adbf70b3449830c6e69de7ca5".into(),
        devices: 1,
    }
}
#[cfg(test)]
fn pin(v: &Value, t: i64) -> Result<(String, i64)> {
    check_pin(v, t, MODEL, &trial_target())
}
async fn session(p: &Provider) -> Result<(String, i64)> {
    resolve(p, MODEL, &trial_target()).await
}
fn check_pin(v: &Value, t: i64, model: &str, target: &SessionTarget) -> Result<(String, i64)> {
    let [row] = v["sessions"].as_array().ok_or_else(blocked)?.as_slice() else {
        return Err(blocked());
    };
    let r = &row["record"];
    let x = &r["claims"]["extra"];
    let gpu = &x["gpu_boot_attestation"];
    let id = row["session_id"].as_str().ok_or_else(blocked)?;
    let end = r["expires_at"].as_i64().ok_or_else(blocked)?;
    let start = r["established_at"].as_i64().ok_or_else(blocked)?;
    if !lower_hex(id, 64)
        || row["accepted"] != true
        || row["integrity_ok"] != true
        || row["unmet_claims"] != json!([])
        || start <= 0
        || start > t
        || end <= t + 120
        || end - start > 3600
        || r["verifier_id"] != "private-ai-verifier/phala-direct/v1"
        || r["upstream_name"] != target.upstream_name
        || x["canonical_model_id"] != model
        || x["tcb_status"] != "UpToDate"
        || x["tdx_debug_mode"] != false
        || x["compose_hash_verified"] != true
        || x["hotplug_off"] != true
        || x["app_id"] != target.app_id
        || x["compose_hash"] != target.compose_hash
        || x["os_image_hash"] != target.os_image_hash
        || gpu["cc_mode"] != "on"
        || gpu["devtools"] != false
        || gpu["devices"] != target.devices
        || gpu["secboot"] != true
        || gpu["dbgstat"] != "disabled"
    {
        return Err(blocked());
    }
    Ok((id.to_owned(), end))
}
pub(super) async fn resolve(
    p: &Provider,
    model: &str,
    target: &SessionTarget,
) -> Result<(String, i64)> {
    let mut cmd = Command::new(PAP);
    cmd.env_clear()
        .args(["sessions", "--json", HOST])
        .args(p.policy.args())
        .args(["--model", model])
        .kill_on_drop(true);
    for c in CLAIMS {
        cmd.args(["--require-claim", c]);
    }
    let out = tokio::time::timeout(Duration::from_secs(45), cmd.output())
        .await
        .map_err(|_| blocked())?
        .map_err(|_| blocked())?;
    if !out.status.success() || out.stdout.len() > 2_000_000 {
        return Err(blocked());
    }
    check_pin(
        &serde_json::from_slice(&out.stdout).map_err(|_| blocked())?,
        now(),
        model,
        target,
    )
}
// Count even ambiguous failures. No automatic resubmission or reset on chat deletion.
async fn reserve(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    user: &str,
    chat: Option<&str>,
    idem: &str,
    sid: &str,
    key: Option<&str>,
) -> Result<String> {
    let id = crate::id();
    let source = if chat.is_some() {
        "chat"
    } else if key.is_some() {
        "api"
    } else {
        "playground"
    };
    let n=sqlx::query("INSERT OR IGNORE INTO beta_attempts(id,owner,chat,idem,sid,key_id,source) SELECT ?,?,?,?,?,?,? FROM users u JOIN beta_scope b ON b.slot=1 WHERE u.id=? AND b.enabled=1 AND (u.role='admin' OR (u.id=b.guest AND ?='chat' AND (SELECT count(*) FROM beta_attempts WHERE owner=u.id)<b.allowance))")
 .bind(&id).bind(user).bind(chat).bind(idem).bind(sid).bind(key).bind(source).bind(user).bind(source).execute(&mut **tx).await?.rows_affected();
    if n != 1 {
        return Err(Error::conflict(
            "Check invitation, remaining attempts, model status or duplicate request",
        ));
    }
    Ok(id)
}
async fn claim(
    db: &SqlitePool,
    user: &str,
    chat: &str,
    idem: &str,
    sid: &str,
) -> Result<(String, Vec<Value>)> {
    let mut tx = db.begin().await?;
    let id = reserve(&mut tx, user, Some(chat), idem, sid, None).await?;
    let ok = sqlx::query_scalar::<_, i64>(
        "SELECT count(*) FROM chats WHERE id=? AND user_id=? AND busy IS NULL",
    )
    .bind(chat)
    .bind(user)
    .fetch_one(&mut *tx)
    .await?;
    if ok != 1 {
        return Err(Error::conflict(
            "Check chat ownership, duplicate request or trial limit",
        ));
    }
    let rows=sqlx::query("SELECT m.role,m.content,t.receipt FROM messages m LEFT JOIN beta_attempts t ON t.id=m.request_id AND t.chat=m.chat_id WHERE m.chat_id=? ORDER BY m.seq LIMIT 41").bind(chat).fetch_all(&mut *tx).await?;
    let mut msgs = Vec::new();
    for row in rows {
        if row.get::<Option<String>, _>("receipt").is_none() {
            return Err(Error::bad("Start a new trial chat"));
        }
        msgs.push(
            json!({"role":row.get::<String,_>("role"),"content":row.get::<String,_>("content")}),
        );
    }
    tx.commit().await?;
    Ok((id, msgs))
}
fn response(v: &Value, max: i64) -> Result<&str> {
    let u = &v["usage"];
    let i = u["prompt_tokens"].as_i64().ok_or_else(blocked)?;
    let o = u["completion_tokens"].as_i64().ok_or_else(blocked)?;
    let [c] = v["choices"].as_array().ok_or_else(blocked)?.as_slice() else {
        return Err(blocked());
    };
    let text = c["message"]["content"].as_str().ok_or_else(blocked)?;
    if v["model"] != MODEL
        || !(1..=8192).contains(&i)
        || !(1..=max).contains(&o)
        || u["total_tokens"] != i + o
        || c["message"]["role"] != "assistant"
        || !c["message"]["tool_calls"].is_null()
        || text.trim().is_empty()
        || text.len() > 65536
        || !matches!(c["finish_reason"].as_str(), Some("stop" | "length"))
    {
        return Err(blocked());
    }
    Ok(text)
}
fn request(msgs: &[Value], max: i64, sid: &str) -> Value {
    json!({"model":MODEL,"messages":msgs,"stream":false,"max_tokens":max,"provider":{"aci_verified":true,"zdr":true,"aci_session_ids":[sid]}})
}
async fn infer(
    p: &Provider,
    msgs: &[Value],
    max: i64,
    sid: &str,
) -> Result<(String, String, i64, i64, String)> {
    let key = Zeroizing::new(p.key().await.map_err(|_| blocked())?);
    let body = request(msgs, max, sid);
    let mut res = p
        .http
        .post(format!("{PROXY}/v1/chat/completions"))
        .timeout(Duration::from_secs(55))
        .bearer_auth(key.as_str())
        .json(&body)
        .send()
        .await
        .map_err(|_| blocked())?;
    if res.status() != StatusCode::OK || res.headers().get_all("x-receipt-id").iter().count() != 1 {
        return Err(blocked());
    }
    let receipt = res.headers()["x-receipt-id"]
        .to_str()
        .map_err(|_| blocked())?
        .to_owned();
    if !receipt_id(&receipt) {
        return Err(blocked());
    }
    let mut buf = Vec::new();
    while let Some(b) = res.chunk().await.map_err(|_| blocked())? {
        if buf.len() + b.len() > 262144 {
            return Err(blocked());
        }
        buf.extend_from_slice(&b);
    }
    let v: Value = serde_json::from_slice(&buf).map_err(|_| blocked())?;
    let answer = response(&v, max)?.to_owned();
    tokio::time::sleep(Duration::from_secs(2)).await;
    p.receipt(&receipt, key.as_str()).await?;
    Ok((
        receipt,
        answer,
        v["usage"]["prompt_tokens"].as_i64().ok_or_else(blocked)?,
        v["usage"]["completion_tokens"]
            .as_i64()
            .ok_or_else(blocked)?,
        v["choices"][0]["finish_reason"]
            .as_str()
            .ok_or_else(blocked)?
            .into(),
    ))
}
pub(crate) async fn chat(
    s: &App,
    p: &Provider,
    a: &Identity,
    h: &HeaderMap,
    c: &str,
    b: ChatSend,
) -> Result<Response> {
    gate(s, p, a)?;
    if a.key.is_some() {
        return Err(Error::denied());
    }
    if b.model != ALIAS || b.content.len() > 2048 || b.content.trim().is_empty() {
        return Err(Error::bad(
            "Use Qwen trial with 1–2048 bytes of synthetic text",
        ));
    }
    let max = b.max_tokens.unwrap_or(512);
    if !(1..=512).contains(&max) {
        return Err(Error::bad("Use 1–512 output tokens"));
    }
    let idem = h
        .get("idempotency-key")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| uuid::Uuid::parse_str(s).ok())
        .ok_or_else(|| Error::bad("Missing request ID"))?;
    let _guard = ACTIVE
        .try_lock()
        .map_err(|_| Error::conflict("Trial already busy"))?;
    catalog(s, true).await?;
    let (sid, end) = session(p).await?;
    gate(s, p, a)?;
    let (id, mut msgs) = claim(&s.db, &a.user, c, &idem.to_string(), &sid).await?;
    let seq = msgs.len() as i64;
    msgs.push(json!({"role":"user","content":b.content}));
    if serde_json::to_vec(&msgs).map_err(|_| blocked())?.len() > 8192 {
        return Err(Error::bad("Start a new chat for shorter context"));
    }
    if now() + 100 >= end {
        return Err(blocked());
    }
    let (receipt, text, i, o, finish) = infer(p, &msgs, max, &sid).await?;
    gate(s, p, a)?;
    if now() >= end {
        return Err(blocked());
    }
    persist(&s.db, c, &id, seq, &b.content, &text, &receipt, i, o).await?;
    Ok(render(&id, text, i, o, finish, true))
}
fn render(id: &str, text: String, i: i64, o: i64, finish: String, stream: bool) -> Response {
    let mut result = json!({"id":format!("chatcmpl-{id}"),"created":now(),"model":ALIAS,"object":"chat.completion","usage":{"prompt_tokens":i,"completion_tokens":o,"total_tokens":i+o},"choices":[{"index":0,"message":{"role":"assistant","content":text},"finish_reason":finish}]});
    if !stream {
        return Json(result).into_response();
    }
    result["object"] = json!("chat.completion.chunk");
    result["choices"] =
        json!([{"index":0,"delta":{"role":"assistant","content":text},"finish_reason":null}]);
    let mut last = result.clone();
    result.as_object_mut().unwrap().remove("usage");
    last["choices"] = json!([{"index":0,"delta":{},"finish_reason":finish}]);
    let events = [result.to_string(), last.to_string(), "[DONE]".to_owned()]
        .map(|v| Ok::<_, std::convert::Infallible>(Event::default().data(v)));
    Sse::new(tokio_stream::iter(events)).into_response()
}
pub(crate) async fn stateless(
    s: &App,
    p: &Provider,
    a: &Identity,
    model: &str,
    v: &Value,
    stream: bool,
    idem: String,
) -> Result<Response> {
    gate(s, p, a)?;
    if !operator(a) && a.key.is_none() {
        return Err(Error::denied());
    }
    if model != ALIAS
        || v.as_object().ok_or_else(blocked)?.keys().any(|k| {
            !matches!(
                k.as_str(),
                "model" | "messages" | "stream" | "max_tokens" | "max_completion_tokens"
            )
        })
    {
        return Err(Error::bad(
            "Beta supports text messages, stream and a token limit only",
        ));
    }
    let msgs = v["messages"].as_array().ok_or_else(blocked)?;
    let max = v
        .get("max_tokens")
        .or_else(|| v.get("max_completion_tokens"))
        .map_or(512, |n| n.as_i64().unwrap_or(0));
    if msgs.is_empty()
        || !(1..=512).contains(&max)
        || serde_json::to_vec(msgs).map_err(|_| blocked())?.len() > 8192
        || msgs.iter().any(|m| {
            !matches!(m["role"].as_str(), Some("user" | "system" | "assistant"))
                || !m["content"].is_string()
                || m.as_object().map_or(0, |o| o.len()) != 2
        })
    {
        return Err(Error::bad(
            "Use text only, 8192 bytes of context and 1–512 output tokens",
        ));
    }
    let _guard = ACTIVE
        .try_lock()
        .map_err(|_| Error::conflict("Beta busy"))?;
    catalog(s, true).await?;
    let (sid, end) = session(p).await?;
    gate(s, p, a)?;
    let mut tx = s.db.begin().await?;
    let id = reserve(&mut tx, &a.user, None, &idem, &sid, a.key.as_deref()).await?;
    tx.commit().await?;
    let (receipt, text, i, o, finish) = infer(p, msgs, max, &sid).await?;
    gate(s, p, a)?;
    if now() >= end {
        return Err(blocked());
    }
    let n =
        sqlx::query("UPDATE beta_attempts SET receipt=?,i=?,o=? WHERE id=? AND receipt IS NULL")
            .bind(hex::encode(Sha256::digest(receipt)))
            .bind(i)
            .bind(o)
            .bind(&id)
            .execute(&s.db)
            .await?
            .rows_affected();
    if n != 1 {
        return Err(blocked());
    }
    Ok(render(&id, text, i, o, finish, stream))
}
async fn persist(
    db: &SqlitePool,
    c: &str,
    id: &str,
    seq: i64,
    user: &str,
    text: &str,
    receipt: &str,
    i: i64,
    o: i64,
) -> Result<()> {
    let mut tx = db.begin().await?;
    if sqlx::query(
        "UPDATE beta_attempts SET receipt=?,i=?,o=? WHERE id=? AND chat=? AND receipt IS NULL AND EXISTS(SELECT 1 FROM users u JOIN beta_scope b ON b.slot=1 WHERE u.id=beta_attempts.owner AND (u.role='admin' OR u.id=b.guest))",
    )
    .bind(hex::encode(Sha256::digest(receipt)))
    .bind(i).bind(o).bind(id)
    .bind(c)
    .execute(&mut *tx)
    .await?
    .rows_affected()
        != 1
    {
        return Err(blocked());
    }
    for (n, role, content) in [(1, "user", user), (2, "assistant", text)] {
        sqlx::query("INSERT INTO messages VALUES(?,?,?,?,?,'complete',?)")
            .bind(crate::id())
            .bind(c)
            .bind(&id)
            .bind(role)
            .bind(content)
            .bind(seq + n)
            .execute(&mut *tx)
            .await?;
    }
    sqlx::query("UPDATE chats SET updated_at=unixepoch() WHERE id=?")
        .bind(c)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn rows() -> Value {
        let r:Value=serde_json::from_str(r#"{"claims": {"extra": {"canonical_model_id": "qwen/qwen-2.5-7b-instruct", "tcb_status": "UpToDate", "tdx_debug_mode": false, "compose_hash_verified": true, "hotplug_off": true, "app_id": "12af0aa4f9c0a4ec8564cdbca7479cbf04c5ea97", "compose_hash": "ea25055fa7490359fcc2e067fc5a8a6ce464a465a5dcf66511ab30d7fa989eb4", "os_image_hash": "e6cd2f2dad00b90830f6e4b647d98056e580590adbf70b3449830c6e69de7ca5", "gpu_boot_attestation": {"cc_mode": "on", "dbgstat": "disabled", "devices": 1, "devtools": false, "evidence_sha256": "4dc099ca0f6825dd30e94eaa41d584d0509a06c9aecbf0f39e026da1ae6d7252", "secboot": true}}}, "verifier_id": "private-ai-verifier/phala-direct/v1", "upstream_name": "phala-416", "established_at": 1000, "expires_at": 4600}"#).unwrap();
        json!({"sessions":[{"record":r,"accepted":true,"integrity_ok":true,"unmet_claims":[],"session_id":"a".repeat(64)}]})
    }
    #[test]
    fn signed_target_is_specific_to_model_hardware_and_workload() {
        let mut expected = trial_target();
        assert!(check_pin(&rows(), 2000, "other/model", &expected).is_err());
        expected.devices = 2;
        assert!(check_pin(&rows(), 2000, MODEL, &expected).is_err());
        expected.devices = 1;
        expected.upstream_name = "other".into();
        assert!(check_pin(&rows(), 2000, MODEL, &expected).is_err());
    }
    #[test]
    fn rotation_preserves_explicit_pins() {
        let mut v = rows();
        for tag in ["a", "b"] {
            v["sessions"][0]["session_id"] = json!(tag.repeat(64));
            let (id, _) = pin(&v, 2000).unwrap();
            let body = request(&[], 64, &id);
            assert_eq!(
                body["provider"],
                json!({"aci_verified":true,"zdr":true,"aci_session_ids":[tag.repeat(64)]})
            );
            assert_eq!(body["stream"], false);
        }
        assert!(pin(&v, 900).is_err());
        assert!(pin(&v, 4480).is_err());
        assert!(pin(&v, 4601).is_err());
    }
    #[test]
    fn rejects_session_drift() {
        for path in [
            "/accepted",
            "/integrity_ok",
            "/unmet_claims",
            "/record/claims/extra/compose_hash",
            "/record/claims/extra/app_id",
            "/record/claims/extra/gpu_boot_attestation/cc_mode",
            "/record/claims/extra/tdx_debug_mode",
            "/record/claims/extra/canonical_model_id",
            "/record/claims/extra/tcb_status",
        ] {
            let mut v = rows();
            *v.pointer_mut(&format!("/sessions/0{path}")).unwrap() = Value::Null;
            assert!(pin(&v, 2000).is_err(), "{path}");
        }
        let r = rows()["sessions"][0].clone();
        assert!(pin(&json!({"sessions":[r,r]}), 2000).is_err());
    }
    #[test]
    fn identity_and_scope() {
        let mut a = Identity {
            user: "a".into(),
            key: None,
            admin: false,
        };
        assert!(!operator(&a));
        a.admin = true;
        assert!(operator(&a));
        a.key = Some("api".into());
        assert!(!operator(&a));
        let mut p:Policy=serde_json::from_str(r#"{"protocol": "3apes-invite-qwen-beta-v1", "models": {}, "session_ids": [], "not_before": 1, "not_after": 600, "app_id": "6d86f66284694c6aa0db98edcf538248aeb3f10f", "kms_root": "026f8ca0d039b0b110583a126420fbc738c5bea4870175a2247f8ea22044635bee", "compose_hash": "9eb88e1681f6e177beb1fb61835f5d1bc4511970f5450798902df42082e057c6"}"#).unwrap();
        assert!(valid_policy(&p));
        p.session_ids.push("a".repeat(64));
        assert!(!valid_policy(&p));
        p.session_ids.clear();
        p.kms_root.clear();
        assert!(!valid_policy(&p));
    }
    #[test]
    fn reject_wrong_response_or_usage() {
        let v = json!({"model":MODEL,"choices":[{"message":{"role":"assistant","content":"OK"},"finish_reason":"stop"}],"usage":{"prompt_tokens":34,"completion_tokens":2,"total_tokens":36}});
        assert_eq!(response(&v, 8).unwrap(), "OK");
        assert!(response(&v, 1).is_err());
        for path in [
            "/model",
            "/choices/0/finish_reason",
            "/usage/total_tokens",
            "/choices/0/message/content",
        ] {
            let mut bad = v.clone();
            *bad.pointer_mut(path).unwrap() = Value::Null;
            assert!(response(&bad, 8).is_err());
        }
    }
    #[tokio::test]
    async fn quota_duplicate_ownership_and_wallet_isolation() {
        let db = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        sqlx::migrate!().run(&db).await.unwrap();
        crate::beta::init(&db).await.unwrap();
        for (u, role) in [("a", "admin"), ("b", "user")] {
            sqlx::query("INSERT INTO users(id,email,password_hash,role) VALUES(?,?,'fake',?)")
                .bind(u)
                .bind(format!("{u}@example.com"))
                .bind(role)
                .execute(&db)
                .await
                .unwrap();
            sqlx::query("INSERT INTO chats(id,user_id,title) VALUES(?,?,'test')")
                .bind(u)
                .bind(u)
                .execute(&db)
                .await
                .unwrap();
        }
        assert!(claim(&db, "a", "b", "bad", "s").await.is_err());
        assert!(claim(&db, "b", "b", "bad", "s").await.is_err());
        let (id, msgs) = claim(&db, "a", "a", "first", "s").await.unwrap();
        assert!(msgs.is_empty());
        assert!(claim(&db, "a", "a", "first", "s").await.is_err());
        persist(&db, "a", &id, 0, "hi", "OK", "proof", 34, 2)
            .await
            .unwrap();
        let (id, msgs) = claim(&db, "a", "a", "second", "s").await.unwrap();
        assert_eq!(msgs.len(), 2);
        assert!(persist(&db, "a", &id, 2, "hi", "OK", "proof", 34, 2)
            .await
            .is_err());
        sqlx::query("UPDATE beta_scope SET guest='b',allowance=1")
            .execute(&db)
            .await
            .unwrap();
        assert!(claim(&db, "b", "a", "foreign", "s").await.is_err());
        claim(&db, "b", "b", "test", "s").await.unwrap();
        assert!(claim(&db, "b", "b", "extra", "s").await.is_err());
        let mut tx = db.begin().await.unwrap();
        assert!(reserve(&mut tx, "b", None, "api", "s", Some("key"))
            .await
            .is_err());
        tx.rollback().await.unwrap();
        for i in 2..22 {
            claim(&db, "a", "a", &i.to_string(), "s").await.unwrap();
        }
        sqlx::query("UPDATE beta_scope SET enabled=0")
            .execute(&db)
            .await
            .unwrap();
        assert!(claim(&db, "a", "a", "paused", "s").await.is_err());
        for (table, n) in [
            ("messages", 2),
            ("executions", 0),
            ("prices", 0),
            ("wallets", 0),
            ("beta_attempts", 23),
        ] {
            assert_eq!(
                sqlx::query_scalar::<_, i64>(&format!("SELECT count(*) FROM {table}"))
                    .fetch_one(&db)
                    .await
                    .unwrap(),
                n
            );
        }
    }
}
