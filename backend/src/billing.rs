//! Wallet reservation, settlement, reconciliation and administrative accounting.
mod reporting;
use reporting::exec_json;
pub use reporting::{api_usage, web_usage};

use crate::{auth, id, models::Model, App, Error, Result};
use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    Json,
};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::{Row, Sqlite, SqlitePool, Transaction};
// All rates: integer nanodollars per million tokens. Round combined charge up once.
pub fn cost(i: i64, o: i64, ir: i64, or: i64) -> Result<i64> {
    if [i, o, ir, or].iter().any(|v| *v < 0) {
        return Err(Error::bad("Negative usage or rate"));
    }
    let n = i128::from(i)
        .checked_mul(i128::from(ir))
        .and_then(|v| v.checked_add(i128::from(o) * i128::from(or)))
        .ok_or_else(Error::internal)?;
    i64::try_from((n + 999999) / 1_000_000).map_err(|_| Error::bad("Charge overflow"))
}
#[derive(Clone, Debug)]
pub struct Reservation {
    pub id: String,
    pub chat: Option<String>,
    pub model: Model,
    pub output: i64,
}
pub async fn reserve(
    s: &App,
    a: &auth::Identity,
    m: Model,
    output: i64,
    idem: String,
    chat: Option<(&str, &str)>,
) -> Result<(Reservation, Vec<Value>)> {
    if output < 1 || output > m.output_ceiling || idem.is_empty() || idem.len() > 128 {
        return Err(Error::bad("Invalid output budget or idempotency key"));
    }
    let amount = cost(m.input_ceiling, output, m.customer_input, m.customer_output)?;
    let r = id();
    let mut tx = s.db.begin().await?;
    // First statement is a conditional write: obtains SQLite write lock before any read.
    let n = sqlx::query(
        "UPDATE wallets SET reserved=reserved+? WHERE user_id=? AND balance-reserved>=?",
    )
    .bind(amount)
    .bind(&a.user)
    .bind(amount)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if n != 1 {
        return Err(Error(
            StatusCode::PAYMENT_REQUIRED,
            "insufficient_credit",
            "Insufficient available credit",
        ));
    }
    let current:i64=sqlx::query_scalar("SELECT COUNT(*) FROM models WHERE alias=? AND enabled=1 AND price_revision=? AND input_ceiling=? AND output_ceiling>=? AND NOT EXISTS(SELECT 1 FROM provider_incidents WHERE alias=models.alias AND cleared_at IS NULL)").bind(&m.alias).bind(&m.price_id).bind(m.input_ceiling).bind(output).fetch_one(&mut *tx).await?;
    if current != 1 {
        return Err(Error::conflict("Model policy changed; refresh catalog"));
    }
    // Reject old key and active replay even after metadata retention.
    let tomb: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM request_tombstones WHERE user_id=? AND idem=?")
            .bind(&a.user)
            .bind(&idem)
            .fetch_one(&mut *tx)
            .await?;
    if tomb > 0 {
        return Err(Error::conflict("Idempotency key already used"));
    }
    let n=sqlx::query("INSERT INTO executions(id,user_id,key_id,chat_id,idem,alias,price_id,reserved,input_ceiling,output_ceiling,status,source) VALUES(?,?,?,?,?,?,?,?,?,?,'reserved',?) ON CONFLICT(user_id,idem) DO NOTHING").bind(&r).bind(&a.user).bind(&a.key).bind(chat.map(|c|c.0)).bind(idem).bind(&m.alias).bind(&m.price_id).bind(amount).bind(m.input_ceiling).bind(output).bind(if chat.is_some() { "chat" } else if a.key.is_some() { "api" } else { "playground" }).execute(&mut *tx).await?.rows_affected();
    if n != 1 {
        return Err(Error::conflict("Idempotency key already used"));
    }
    let mut context = Vec::new();
    if let Some((c, text)) = chat {
        let n=sqlx::query("UPDATE chats SET busy=?,updated_at=unixepoch() WHERE id=? AND user_id=? AND busy IS NULL").bind(&r).bind(c).bind(&a.user).execute(&mut *tx).await?.rows_affected();
        if n != 1 {
            return Err(Error::conflict("Chat unavailable or busy"));
        }
        let rows = sqlx::query(
            "SELECT role,content FROM messages WHERE chat_id=? AND status='complete' ORDER BY seq",
        )
        .bind(c)
        .fetch_all(&mut *tx)
        .await?;
        for row in rows {
            context.push(json!({"role":row.get::<String,_>("role"),"content":row.get::<String,_>("content")}));
        }
        context.push(json!({"role":"user","content":text}));
        let seq: i64 =
            sqlx::query_scalar("SELECT COALESCE(MAX(seq),0) FROM messages WHERE chat_id=?")
                .bind(c)
                .fetch_one(&mut *tx)
                .await?;
        for (role, content, offset) in [("user", text, 1), ("assistant", "", 2)] {
            sqlx::query("INSERT INTO messages VALUES(?,?,?,?,?,'pending',?)")
                .bind(id())
                .bind(c)
                .bind(&r)
                .bind(role)
                .bind(content)
                .bind(seq + offset)
                .execute(&mut *tx)
                .await?;
        }
    }
    tx.commit().await?;
    Ok((
        Reservation {
            id: r,
            chat: chat.map(|c| c.0.to_string()),
            model: m,
            output,
        },
        context,
    ))
}
pub async fn dispatch(db: &SqlitePool, r: &str) -> Result<()> {
    let n =
        sqlx::query("UPDATE executions SET status='dispatched' WHERE id=? AND status='reserved'")
            .bind(r)
            .execute(db)
            .await?
            .rows_affected();
    if n != 1 {
        return Err(Error::conflict("Request already dispatched"));
    }
    Ok(())
}
pub async fn partial(db: &SqlitePool, r: &Reservation, text: &str) -> Result<()> {
    if r.chat.is_some() {
        sqlx::query("UPDATE messages SET content=? WHERE request_id=? AND role='assistant' AND status='pending'").bind(text).bind(&r.id).execute(db).await?;
    }
    Ok(())
}
async fn end_chat(tx: &mut Transaction<'_, Sqlite>, r: &str, complete: bool) -> Result<()> {
    sqlx::query("UPDATE messages SET status=? WHERE request_id=? AND status='pending'")
        .bind(if complete { "complete" } else { "incomplete" })
        .bind(r)
        .execute(&mut **tx)
        .await?;
    sqlx::query("UPDATE chats SET busy=NULL,updated_at=unixepoch() WHERE busy=?")
        .bind(r)
        .execute(&mut **tx)
        .await?;
    Ok(())
}
pub async fn uncertain(db: &SqlitePool, r: &str, receipt: Option<&str>) -> Result<()> {
    let mut tx = db.begin().await?;
    let n=sqlx::query("UPDATE executions SET status='needs_reconciliation',receipt=COALESCE(?,receipt),finished_at=unixepoch() WHERE id=? AND status='dispatched'").bind(receipt).bind(r).execute(&mut *tx).await?.rows_affected();
    if n == 1 {
        end_chat(&mut tx, r, false).await?;
    }
    tx.commit().await?;
    Ok(())
}
pub async fn release(db: &SqlitePool, r: &str) -> Result<()> {
    let mut tx = db.begin().await?;
    let row=sqlx::query("UPDATE executions SET status='released',finished_at=unixepoch() WHERE id=? AND status='reserved' RETURNING user_id,reserved").bind(r).fetch_optional(&mut *tx).await?;
    if let Some(row) = row {
        sqlx::query("UPDATE wallets SET reserved=reserved-? WHERE user_id=?")
            .bind(row.get::<i64, _>("reserved"))
            .bind(row.get::<String, _>("user_id"))
            .execute(&mut *tx)
            .await?;
        end_chat(&mut tx, r, false).await?;
    }
    tx.commit().await?;
    Ok(())
}
pub async fn settle(
    db: &SqlitePool,
    r: &str,
    i: i64,
    o: i64,
    receipt: Option<&str>,
    complete: bool,
    actor: Option<&str>,
    reason: &str,
) -> Result<()> {
    let mut tx = db.begin().await?;
    let row=sqlx::query("UPDATE executions SET status='settled' WHERE id=? AND status IN('dispatched','needs_reconciliation') RETURNING user_id,reserved,price_id,input_ceiling,output_ceiling,alias,created_at").bind(r).fetch_optional(&mut *tx).await?.ok_or_else(||Error::conflict("Already finalized or unknown request"))?;
    let reserved: i64 = row.get("reserved");
    if i < 0
        || o < 0
        || i > row.get::<i64, _>("input_ceiling")
        || o > row.get::<i64, _>("output_ceiling")
    {
        return Err(Error::conflict(
            "Usage exceeds approved ceiling; manual review required",
        ));
    }
    let p = sqlx::query("SELECT * FROM prices WHERE id=?")
        .bind(row.get::<String, _>("price_id"))
        .fetch_one(&mut *tx)
        .await?;
    let charge = cost(i, o, p.get("customer_input"), p.get("customer_output"))?;
    let provider = cost(i, o, p.get("provider_input"), p.get("provider_output"))?;
    if charge > reserved {
        return Err(Error::conflict("Charge exceeds reserve"));
    }
    let u: String = row.get("user_id");
    let n=sqlx::query("UPDATE wallets SET balance=balance-?,reserved=reserved-? WHERE user_id=? AND reserved>=? AND balance>=?").bind(charge).bind(reserved).bind(&u).bind(reserved).bind(charge).execute(&mut *tx).await?.rows_affected();
    if n != 1 {
        return Err(Error::internal());
    }
    sqlx::query("INSERT INTO ledger(id,user_id,kind,amount,actor,reason,reference) VALUES(?,?,'charge',?,?,?,?)").bind(id()).bind(&u).bind(-charge).bind(actor).bind(reason).bind(format!("charge:{r}")).execute(&mut *tx).await?;
    sqlx::query("UPDATE executions SET input_tokens=?,output_tokens=?,charge=?,provider_cost=?,receipt=COALESCE(?,receipt),finished_at=unixepoch() WHERE id=?").bind(i).bind(o).bind(charge).bind(provider).bind(receipt).bind(r).execute(&mut *tx).await?;
    sqlx::query("INSERT INTO daily_usage VALUES(?,date(?,'unixepoch'),?,1,?,?,?) ON CONFLICT(user_id,day,alias) DO UPDATE SET requests=requests+1,input_tokens=input_tokens+excluded.input_tokens,output_tokens=output_tokens+excluded.output_tokens,charge=charge+excluded.charge").bind(&u).bind(row.get::<i64,_>("created_at")).bind(row.get::<String,_>("alias")).bind(i).bind(o).bind(charge).execute(&mut *tx).await?;
    end_chat(&mut tx, r, complete).await?;
    tx.commit().await?;
    Ok(())
}
pub async fn recover(db: &SqlitePool) -> Result<()> {
    let rows =
        sqlx::query("SELECT id,status FROM executions WHERE status IN('reserved','dispatched')")
            .fetch_all(db)
            .await?;
    for row in rows {
        let r: String = row.get("id");
        if row.get::<String, _>("status") == "reserved" {
            release(db, &r).await?;
        } else {
            uncertain(db, &r, None).await?;
        }
    }
    Ok(())
}
pub async fn prune(db: &SqlitePool) -> Result<()> {
    let mut tx = db.begin().await?;
    sqlx::query("INSERT OR IGNORE INTO request_tombstones SELECT user_id,idem FROM executions WHERE status IN('settled','released') AND finished_at<unixepoch()-2592000").execute(&mut *tx).await?;
    sqlx::query("DELETE FROM executions WHERE status IN('settled','released') AND finished_at<unixepoch()-2592000").execute(&mut *tx).await?;
    sqlx::query("DELETE FROM sessions WHERE expires<=unixepoch()")
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM auth_windows WHERE window<unixepoch()/300-2")
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM reset_tokens WHERE expires<=unixepoch()")
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}
pub async fn users(State(s): State<App>, h: HeaderMap) -> Result<Json<Value>> {
    auth::admin(&s, &h).await?;
    let rows=sqlx::query("SELECT u.id,u.email,u.role,w.balance,w.reserved FROM users u JOIN wallets w ON u.id=w.user_id ORDER BY u.created_at DESC LIMIT 500").fetch_all(&s.db).await?;
    Ok(Json(json!(rows.iter().map(|r|json!({"id":r.get::<String,_>("id"),"email":r.get::<String,_>("email"),"role":r.get::<String,_>("role"),"balance":r.get::<i64,_>("balance"),"reserved":r.get::<i64,_>("reserved")})).collect::<Vec<_>>() )))
}
#[derive(Deserialize)]
pub struct Grant {
    user_id: String,
    amount: i64,
    reason: String,
    reference: String,
}
pub async fn grant(
    State(s): State<App>,
    h: HeaderMap,
    Json(b): Json<Grant>,
) -> Result<Json<Value>> {
    let a = auth::admin(&s, &h).await?;
    if !(1..=1_000_000_000_000_000).contains(&b.amount)
        || b.reason.trim().is_empty()
        || b.reason.len() > 500
        || b.reference.is_empty()
        || b.reference.len() > 128
    {
        return Err(Error::bad("Invalid grant"));
    }
    let mut tx = s.db.begin().await?;
    let reference = format!("grant:{}", b.reference);
    let n=sqlx::query("INSERT INTO ledger(id,user_id,kind,amount,actor,reason,reference) VALUES(?,?,'grant',?,?,?,?) ON CONFLICT(reference) DO NOTHING").bind(id()).bind(&b.user_id).bind(b.amount).bind(a.user).bind(&b.reason).bind(reference).execute(&mut *tx).await?.rows_affected();
    if n != 1 {
        return Err(Error::conflict("Grant reference already used"));
    }
    let n = sqlx::query(
        "UPDATE wallets SET balance=balance+? WHERE user_id=? AND balance<=9000000000000000-?",
    )
    .bind(b.amount)
    .bind(b.user_id)
    .bind(b.amount)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if n != 1 {
        return Err(Error::bad("Unknown wallet or wallet limit exceeded"));
    }
    tx.commit().await?;
    Ok(Json(json!({"ok":true})))
}
pub async fn reconciliation(State(s): State<App>, h: HeaderMap) -> Result<Json<Value>> {
    auth::admin(&s, &h).await?;
    let rows=sqlx::query("SELECT * FROM executions WHERE status='needs_reconciliation' ORDER BY created_at LIMIT 200").fetch_all(&s.db).await?;
    Ok(Json(json!(rows
        .iter()
        .map(|r| {
            let mut v = exec_json(r);
            v["user_id"] = json!(r.get::<String, _>("user_id"));
            v
        })
        .collect::<Vec<_>>())))
}
#[derive(Deserialize)]
pub struct Reconcile {
    input_tokens: i64,
    output_tokens: i64,
    reason: String,
    evidence_ref: String,
}
pub async fn reconcile(
    State(s): State<App>,
    h: HeaderMap,
    Path(r): Path<String>,
    Json(b): Json<Reconcile>,
) -> Result<Json<Value>> {
    let a = auth::admin(&s, &h).await?;
    if b.reason.trim().is_empty()
        || b.reason.len() > 400
        || b.evidence_ref.trim().is_empty()
        || b.evidence_ref.len() > 200
    {
        return Err(Error::bad("Reason and evidence reference required"));
    }
    let status: Option<String> = sqlx::query_scalar("SELECT status FROM executions WHERE id=?")
        .bind(&r)
        .fetch_optional(&s.db)
        .await?;
    if status.as_deref() != Some("needs_reconciliation") {
        return Err(Error::conflict("Request is not awaiting reconciliation"));
    }
    let reason = format!("{}; evidence: {}", b.reason, b.evidence_ref);
    settle(
        &s.db,
        &r,
        b.input_tokens,
        b.output_tokens,
        None,
        false,
        Some(&a.user),
        &reason,
    )
    .await?;
    Ok(Json(json!({"ok":true})))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn integer_rounding() {
        assert_eq!(cost(1, 0, 1, 0).unwrap(), 1);
        assert_eq!(cost(1000000, 1000000, 100, 200).unwrap(), 300);
        assert!(cost(-1, 0, 1, 0).is_err());
    }
}

pub async fn note_receipt(db: &SqlitePool, r: &str, receipt: &str) -> Result<()> {
    let mut tx = db.begin().await?;
    let claim = sqlx::query(
        "INSERT INTO receipt_claims(receipt,execution_id) VALUES(?,?) ON CONFLICT DO NOTHING",
    )
    .bind(receipt)
    .bind(r)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if claim != 1 {
        return Err(Error::conflict("Receipt already claimed"));
    }
    let n = sqlx::query(
        "UPDATE executions SET receipt=? WHERE id=? AND status='dispatched' AND receipt IS NULL",
    )
    .bind(receipt)
    .bind(r)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if n != 1 {
        return Err(Error::conflict("Receipt cannot be recorded"));
    }
    tx.commit().await?;
    Ok(())
}
pub async fn metering_incident(db: &SqlitePool, r: &Reservation, i: i64, o: i64) -> Result<()> {
    let mut tx = db.begin().await?;
    sqlx::query("INSERT INTO provider_incidents(id,execution_id,alias,code,observed_input,observed_output) VALUES(?,?,?,'usage_over_ceiling',?,?)").bind(id()).bind(&r.id).bind(&r.model.alias).bind(i).bind(o).execute(&mut *tx).await?;
    sqlx::query("UPDATE models SET enabled=0 WHERE alias=?")
        .bind(&r.model.alias)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}
#[derive(Deserialize)]
pub struct Adjustment {
    user_id: String,
    kind: String,
    amount: i64,
    reason: String,
    reference: String,
    evidence_ref: String,
    execution_id: Option<String>,
}
pub async fn adjust(
    State(s): State<App>,
    h: HeaderMap,
    Json(b): Json<Adjustment>,
) -> Result<Json<Value>> {
    let a = auth::admin(&s, &h).await?;
    if !matches!(b.kind.as_str(), "refund" | "correction")
        || b.amount == 0
        || !(-1_000_000_000_000_000..=1_000_000_000_000_000).contains(&b.amount)
        || b.reason.trim().is_empty()
        || b.reason.len() > 500
        || b.reference.trim().is_empty()
        || b.reference.len() > 128
        || b.evidence_ref.trim().is_empty()
        || b.evidence_ref.len() > 200
        || b.kind == "refund" && (b.amount < 0 || b.execution_id.is_none())
    {
        return Err(Error::bad("Invalid adjustment"));
    }
    let mut tx = s.db.begin().await?;
    let ledger_id = id();
    let reference = format!("adjustment:{}", b.reference);
    let n=sqlx::query("INSERT INTO ledger(id,user_id,kind,amount,actor,reason,reference) VALUES(?,?,?,?,?,?,?) ON CONFLICT(reference) DO NOTHING").bind(&ledger_id).bind(&b.user_id).bind(&b.kind).bind(b.amount).bind(&a.user).bind(&b.reason).bind(reference).execute(&mut *tx).await?.rows_affected();
    if n != 1 {
        return Err(Error::conflict("Adjustment reference already used"));
    }
    if b.kind == "refund" {
        let exec = b
            .execution_id
            .as_deref()
            .ok_or_else(|| Error::bad("Execution required"))?;
        let original: Option<i64> = sqlx::query_scalar(
            "SELECT -amount FROM ledger WHERE reference=? AND user_id=? AND kind='charge'",
        )
        .bind(format!("charge:{exec}"))
        .bind(&b.user_id)
        .fetch_optional(&mut *tx)
        .await?;
        let original = original.ok_or_else(|| Error::bad("Original charge not found"))?;
        let refunded:i64=sqlx::query_scalar("SELECT COALESCE(SUM(l.amount),0) FROM adjustments a JOIN ledger l ON l.id=a.id WHERE a.execution_id=? AND l.kind='refund' AND l.user_id=?").bind(exec).bind(&b.user_id).fetch_one(&mut *tx).await?;
        if b.amount > original - refunded {
            return Err(Error::bad("Refund exceeds original charge"));
        }
    }
    let n=sqlx::query("UPDATE wallets SET balance=balance+? WHERE user_id=? AND balance+? BETWEEN reserved AND 9000000000000000").bind(b.amount).bind(&b.user_id).bind(b.amount).execute(&mut *tx).await?.rows_affected();
    if n != 1 {
        return Err(Error::conflict("Adjustment would violate wallet invariant"));
    }
    sqlx::query("INSERT INTO adjustments(id,execution_id,evidence_ref) VALUES(?,?,?)")
        .bind(&ledger_id)
        .bind(&b.execution_id)
        .bind(&b.evidence_ref)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(Json(json!({"ok":true,"id":ledger_id})))
}
pub async fn admin_health(State(s): State<App>, h: HeaderMap) -> Result<Json<Value>> {
    auth::admin(&s, &h).await?;
    let holds: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM executions WHERE status='needs_reconciliation'")
            .fetch_one(&s.db)
            .await?;
    let amount: i64 = sqlx::query_scalar(
        "SELECT COALESCE(SUM(reserved),0) FROM executions WHERE status='needs_reconciliation'",
    )
    .fetch_one(&s.db)
    .await?;
    let incidents: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM provider_incidents WHERE cleared_at IS NULL")
            .fetch_one(&s.db)
            .await?;
    let broken:i64=sqlx::query_scalar("SELECT COUNT(*) FROM wallets w WHERE w.reserved<>COALESCE((SELECT SUM(e.reserved) FROM executions e WHERE e.user_id=w.user_id AND e.status IN('reserved','dispatched','needs_reconciliation')),0) OR w.balance<>COALESCE((SELECT SUM(l.amount) FROM ledger l WHERE l.user_id=w.user_id),0)").fetch_one(&s.db).await?;
    Ok(Json(
        json!({"reconciliation_count":holds,"held_nanodollars":amount,"open_metering_incidents":incidents,"wallet_invariant_failures":broken}),
    ))
}
#[derive(Deserialize)]
pub struct ClearIncident {
    evidence_ref: String,
}
pub async fn clear_incident(
    State(s): State<App>,
    h: HeaderMap,
    Path(incident): Path<String>,
    Json(b): Json<ClearIncident>,
) -> Result<Json<Value>> {
    let a = auth::admin(&s, &h).await?;
    if b.evidence_ref.trim().is_empty() || b.evidence_ref.len() > 200 {
        return Err(Error::bad("Evidence required"));
    }
    let n=sqlx::query("UPDATE provider_incidents SET cleared_at=unixepoch(),cleared_by=?,clearance_evidence=? WHERE id=? AND cleared_at IS NULL").bind(a.user).bind(b.evidence_ref).bind(incident).execute(&s.db).await?.rows_affected();
    if n != 1 {
        return Err(Error::missing());
    }
    Ok(Json(json!({"ok":true})))
}
pub async fn incidents(State(s): State<App>, h: HeaderMap) -> Result<Json<Value>> {
    auth::admin(&s, &h).await?;
    let rows=sqlx::query("SELECT id,execution_id,alias,code,observed_input,observed_output,created_at,cleared_at FROM provider_incidents ORDER BY created_at DESC LIMIT 200").fetch_all(&s.db).await?;
    Ok(Json(json!(rows.iter().map(|r|json!({"id":r.get::<String,_>("id"),"execution_id":r.get::<String,_>("execution_id"),"model":r.get::<String,_>("alias"),"code":r.get::<String,_>("code"),"observed_input":r.get::<Option<i64>,_>("observed_input"),"observed_output":r.get::<Option<i64>,_>("observed_output"),"created_at":r.get::<i64,_>("created_at"),"cleared_at":r.get::<Option<i64>,_>("cleared_at")})).collect::<Vec<_>>())))
}
