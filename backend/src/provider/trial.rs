//! Operator-funded hardware test. No commercial model, price or wallet rows.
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

pub(super) const PROTOCOL: &str = "3apes-admin-qwen-trial-v1";
const MODEL: &str = "qwen/qwen-2.5-7b-instruct";
const FP: &str = "d9e603c9523b16bdaf2576eaaaefab5eb6cbf916e99982a07974e59615c2b512";
const ALIAS: &str = "qwen-admin-trial";
const LIMIT: i64 = 20;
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
    if !operator(a)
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
    if !a.admin {
        return Ok(Json(json!({"data":[]})));
    }
    gate(s, p, a)?;
    catalog(s, false).await?;
    Ok(Json(
        json!({"data":[{"id":ALIAS,"name":"Qwen 2.5 7B · Admin trial · synthetic text only","capability":"chat","enabled":true,"status":"available","input_ceiling":8192,"output_ceiling":512,"customer_input":0,"customer_output":0}]}),
    ))
}
fn pin(v: &Value, t: i64) -> Result<(String, i64)> {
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
        || r["upstream_name"] != "phala-416"
        || x["canonical_model_id"] != MODEL
        || x["tcb_status"] != "UpToDate"
        || x["tdx_debug_mode"] != false
        || x["compose_hash_verified"] != true
        || x["hotplug_off"] != true
        || x["app_id"] != "12af0aa4f9c0a4ec8564cdbca7479cbf04c5ea97"
        || x["compose_hash"] != "ea25055fa7490359fcc2e067fc5a8a6ce464a465a5dcf66511ab30d7fa989eb4"
        || x["os_image_hash"] != "e6cd2f2dad00b90830f6e4b647d98056e580590adbf70b3449830c6e69de7ca5"
        || gpu["cc_mode"] != "on"
        || gpu["devtools"] != false
        || gpu["devices"] != 1
        || gpu["secboot"] != true
        || gpu["dbgstat"] != "disabled"
    {
        return Err(blocked());
    }
    Ok((id.to_owned(), end))
}
async fn session(p: &Provider) -> Result<(String, i64)> {
    let mut cmd = Command::new(PAP);
    cmd.env_clear()
        .args(["sessions", "--json", HOST])
        .args(p.policy.args())
        .args(["--model", MODEL])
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
    pin(
        &serde_json::from_slice(&out.stdout).map_err(|_| blocked())?,
        now(),
    )
}
// Count even ambiguous failures. No automatic resubmission or reset on chat deletion.
async fn claim(
    db: &SqlitePool,
    user: &str,
    chat: &str,
    idem: &str,
    sid: &str,
) -> Result<(String, Vec<Value>)> {
    let mut tx = db.begin().await?;
    sqlx::query("CREATE TABLE IF NOT EXISTS qwen_trial_attempts(id TEXT PRIMARY KEY,chat TEXT NOT NULL,idem TEXT NOT NULL UNIQUE,sid TEXT NOT NULL,ts INTEGER NOT NULL DEFAULT(unixepoch()),receipt TEXT UNIQUE)").execute(&mut *tx).await?;
    let id = crate::id();
    let ok=sqlx::query("INSERT OR IGNORE INTO qwen_trial_attempts(id,chat,idem,sid) SELECT ?,?,?,? WHERE (SELECT count(*) FROM qwen_trial_attempts) < ? AND EXISTS(SELECT 1 FROM chats c JOIN users u ON u.id=c.user_id WHERE c.id=? AND u.id=? AND u.role='admin' AND c.busy IS NULL)")
 .bind(&id).bind(chat).bind(idem).bind(sid).bind(LIMIT).bind(chat).bind(user).execute(&mut *tx).await?.rows_affected();
    if ok != 1 {
        return Err(Error::conflict(
            "Check chat ownership, duplicate request or trial limit",
        ));
    }
    let rows=sqlx::query("SELECT m.role,m.content,t.receipt FROM messages m LEFT JOIN qwen_trial_attempts t ON t.id=m.request_id AND t.chat=m.chat_id WHERE m.chat_id=? ORDER BY m.seq LIMIT 41").bind(chat).fetch_all(&mut *tx).await?;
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
async fn infer(p: &Provider, msgs: &[Value], max: i64, sid: &str) -> Result<(String, String)> {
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
    Ok((receipt, answer))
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
    let (receipt, text) = infer(p, &msgs, max, &sid).await?;
    gate(s, p, a)?;
    if now() >= end {
        return Err(blocked());
    }
    persist(&s.db, c, &id, seq, &b.content, &text, &receipt).await?;
    let delta = json!({"choices":[{"index":0,"delta":{"role":"assistant","content":text}}]});
    let events = [delta.to_string(), "[DONE]".to_owned()]
        .map(|v| Ok::<_, std::convert::Infallible>(Event::default().data(v)));
    Ok(Sse::new(tokio_stream::iter(events)).into_response())
}
async fn persist(
    db: &SqlitePool,
    c: &str,
    id: &str,
    seq: i64,
    user: &str,
    text: &str,
    receipt: &str,
) -> Result<()> {
    let mut tx = db.begin().await?;
    if sqlx::query(
        "UPDATE qwen_trial_attempts SET receipt=? WHERE id=? AND chat=? AND receipt IS NULL",
    )
    .bind(hex::encode(Sha256::digest(receipt)))
    .bind(id)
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
        let mut p:Policy=serde_json::from_str(r#"{"protocol": "3apes-admin-qwen-trial-v1", "models": {}, "session_ids": [], "not_before": 1, "not_after": 600, "app_id": "6d86f66284694c6aa0db98edcf538248aeb3f10f", "kms_root": "026f8ca0d039b0b110583a126420fbc738c5bea4870175a2247f8ea22044635bee", "compose_hash": "9eb88e1681f6e177beb1fb61835f5d1bc4511970f5450798902df42082e057c6"}"#).unwrap();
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
        persist(&db, "a", &id, 0, "hi", "OK", "proof")
            .await
            .unwrap();
        let (id, msgs) = claim(&db, "a", "a", "second", "s").await.unwrap();
        assert_eq!(msgs.len(), 2);
        assert!(persist(&db, "a", &id, 2, "hi", "OK", "proof")
            .await
            .is_err());
        for i in 2..LIMIT {
            claim(&db, "a", "a", &i.to_string(), "s").await.unwrap();
        }
        assert!(claim(&db, "a", "a", "extra", "s").await.is_err());
        for (table, n) in [
            ("messages", 2),
            ("executions", 0),
            ("prices", 0),
            ("wallets", 0),
            ("qwen_trial_attempts", LIMIT),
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
