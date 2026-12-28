//! Live transport candidate. PAP is a pinned, separately audited upstream verifier.
//! A signed cost policy is a contractual approval, not proof that a provider enforces it.
use crate::{envval, models::Model, now, App, Error, Result};
use axum::http::StatusCode;
use ed25519_dalek::Signature;
use futures_util::StreamExt;
use serde::Deserialize;
use serde_json::Value;
use std::{
    collections::HashMap,
    process::Stdio,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::{
    process::{Child, Command},
    sync::Mutex,
};
use zeroize::Zeroizing;
const HOST: &str = "https://inference.phala.com";
const PROXY: &str = "http://127.0.0.1:4180";
const CONTROL: &str = "http://127.0.0.1:4183";
const PAP: &str = "/usr/local/bin/pap";
fn blocked() -> Error {
    Error(
        StatusCode::SERVICE_UNAVAILABLE,
        "provider_verification_required",
        "Provider verification or signed metering policy unavailable",
    )
}
fn lower_hex(s: &str, n: usize) -> bool {
    s.len() == n
        && s.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Policy {
    protocol: String,
    not_before: i64,
    not_after: i64,
    compose_hash: String,
    app_id: String,
    kms_root: String,
    session_ids: Vec<String>,
    models: HashMap<String, Bound>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Bound {
    capability: String,
    pub input_ceiling: i64,
    pub output_ceiling: i64,
    pub provider_input: i64,
    pub provider_output: i64,
    evidence_ref: String,
    all_billable_units_covered: bool,
    catalog_sha256: String,
    session_ids: Vec<String>,
}
struct Runtime {
    child: Child,
    verified_at: Option<Instant>,
}
pub struct Provider {
    policy: Policy,
    runtime: Mutex<Runtime>,
    http: reqwest::Client,
}
impl Policy {
    fn current(&self) -> bool {
        self.not_before <= now() && now() < self.not_after
    }
    fn args(&self) -> Vec<String> {
        vec![
            "--accept-compose".into(),
            self.compose_hash.clone(),
            "--accept-subject".into(),
            format!("app-id:0x{}", self.app_id),
            "--accept-dstack-kms-root-public-key".into(),
            self.kms_root.clone(),
        ]
    }
}
impl Provider {
    pub async fn load() -> anyhow::Result<Arc<Self>> {
        let raw = std::fs::read(envval(
            "PROVIDER_POLICY",
            "/run/release/provider-policy.json",
        ))?;
        let signature = std::fs::read(envval(
            "PROVIDER_POLICY_SIGNATURE",
            "/run/release/provider-policy.sig",
        ))?;
        anyhow::ensure!(
            raw.len() <= 4 * 1024 * 1024 && signature.len() == 64,
            "invalid provider policy size"
        );
        crate::security::release_key()?.verify_strict(&raw, &Signature::from_slice(&signature)?)?;
        let policy: Policy = serde_json::from_slice(&raw)?;
        anyhow::ensure!(
            policy.protocol == "3apes-provider-policy-v2"
                && policy.current()
                && lower_hex(&policy.compose_hash, 64)
                && lower_hex(&policy.app_id, 40)
                && lower_hex(&policy.kms_root, 66)
                && (policy.models.is_empty() || !policy.session_ids.is_empty())
                && policy.session_ids.len() <= 1024
                && policy.session_ids.iter().all(|x| lower_hex(x, 64))
                && policy.models.values().all(|b| b.capability == "chat"
                    && (1..=2_000_000).contains(&b.input_ceiling)
                    && (1..=100_000).contains(&b.output_ceiling)
                    && (0..=1_000_000_000_000).contains(&b.provider_input)
                    && (0..=1_000_000_000_000).contains(&b.provider_output)
                    && b.all_billable_units_covered
                    && !b.evidence_ref.trim().is_empty()
                    && lower_hex(&b.catalog_sha256, 64)
                    && !b.session_ids.is_empty()
                    && b.session_ids.iter().all(|x| policy.session_ids.contains(x))),
            "invalid provider policy"
        );
        let mut cmd = Command::new(PAP);
        cmd.arg("serve").arg(HOST).args(policy.args());
        for session in &policy.session_ids {
            cmd.arg("--session").arg(session);
        }
        cmd.stdout(Stdio::null())
            .stderr(Stdio::null())
            .stdin(Stdio::null())
            .kill_on_drop(true)
            .env_remove("HTTP_PROXY")
            .env_remove("HTTPS_PROXY")
            .env_remove("ALL_PROXY")
            .env_remove("http_proxy")
            .env_remove("https_proxy")
            .env_remove("all_proxy");
        let mut child = cmd.spawn()?;
        let mut ready = false;
        for _ in 0..100 {
            anyhow::ensure!(
                child.try_wait()?.is_none(),
                "PAP failed closed during startup"
            );
            if tokio::net::TcpStream::connect("127.0.0.1:4180")
                .await
                .is_ok()
                && tokio::net::TcpStream::connect("127.0.0.1:4183")
                    .await
                    .is_ok()
            {
                ready = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
        anyhow::ensure!(ready, "PAP not ready");
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .build()?;
        let out = Arc::new(Self {
            policy,
            runtime: Mutex::new(Runtime {
                child,
                verified_at: None,
            }),
            http,
        });
        out.ensure().await?;
        Ok(out)
    }
    pub async fn key(&self) -> anyhow::Result<String> {
        crate::read_secret("PHALA_API_KEY_FILE")
    }
    /// All user-selected routing and billing configuration must match the signed approval.
    pub fn approved(&self, pid: &str, input: i64, output: i64, ir: i64, or: i64) -> bool {
        self.policy.current()
            && self.policy.models.get(pid).is_some_and(|b| {
                b.all_billable_units_covered
                    && b.input_ceiling == input
                    && output > 0
                    && output <= b.output_ceiling
                    && b.provider_input == ir
                    && b.provider_output == or
            })
    }
    pub(crate) fn catalog_bound(&self, pid: &str, fp: &str) -> Option<&Bound> {
        if !self.policy.current() {
            return None;
        }
        self.policy
            .models
            .get(pid)
            .filter(|b| b.catalog_sha256 == fp && b.all_billable_units_covered)
    }
    pub(crate) fn catalog_approved(&self, pid: &str, fp: &str) -> bool {
        self.catalog_bound(pid, fp).is_some()
    }
    pub fn model(&self, m: &Model) -> Result<()> {
        if !self.approved(
            &m.provider_id,
            m.input_ceiling,
            m.output_ceiling,
            m.provider_input,
            m.provider_output,
        ) {
            return Err(blocked());
        }
        Ok(())
    }
    pub async fn ensure(&self) -> Result<()> {
        if !self.policy.current() {
            return Err(blocked());
        }
        let mut r = self.runtime.lock().await;
        if r.child.try_wait().map_err(|_| blocked())?.is_some() {
            r.verified_at = None;
            return Err(blocked());
        }
        if r.verified_at
            .is_some_and(|t| t.elapsed() < Duration::from_secs(86400))
        {
            return Ok(());
        }
        r.verified_at = None;
        let mut cmd = Command::new(PAP);
        cmd.arg("verify")
            .arg(HOST)
            .args(self.policy.args())
            .kill_on_drop(true)
            .env_remove("HTTP_PROXY")
            .env_remove("HTTPS_PROXY")
            .env_remove("ALL_PROXY")
            .env_remove("http_proxy")
            .env_remove("https_proxy")
            .env_remove("all_proxy");
        let out = tokio::time::timeout(Duration::from_secs(40), cmd.output())
            .await
            .map_err(|_| blocked())?
            .map_err(|_| blocked())?;
        if !out.status.success() || out.stdout.len() > 262144 || out.stderr.len() > 262144 {
            return Err(blocked());
        }
        let transcript = format!(
            "{}\n{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        if !strict_transcript(&transcript) {
            return Err(blocked());
        }
        r.verified_at = Some(Instant::now());
        Ok(())
    }
    pub async fn discovery(&self) -> Result<Vec<Value>> {
        self.ensure().await?;
        let key = Zeroizing::new(self.key().await.map_err(|_| blocked())?);
        let r = self
            .http
            .get(format!("{PROXY}/v1/models"))
            .query(&[("tee", "true"), ("zdr", "true")])
            .bearer_auth(key.as_str())
            .timeout(Duration::from_secs(20))
            .send()
            .await
            .map_err(|_| blocked())?;
        if !r.status().is_success() {
            return Err(blocked());
        }
        let mut bytes = Vec::new();
        let mut chunks = r.bytes_stream();
        while let Some(chunk) = chunks.next().await {
            let chunk = chunk.map_err(|_| blocked())?;
            if bytes.len().saturating_add(chunk.len()) > 16 * 1024 * 1024 {
                return Err(blocked());
            }
            bytes.extend_from_slice(&chunk);
        }
        let v: Value = serde_json::from_slice(&bytes).map_err(|_| blocked())?;
        v["data"].as_array().cloned().ok_or_else(blocked)
    }
    pub async fn send(&self, mut body: Value) -> Result<(reqwest::Response, Zeroizing<String>)> {
        self.ensure().await?;
        let key = Zeroizing::new(self.key().await.map_err(|_| blocked())?);
        let pid = body["model"].as_str().ok_or_else(blocked)?;
        let bound = self.policy.models.get(pid).ok_or_else(blocked)?;
        body["provider"] =
            serde_json::json!({"aci_verified":true,"zdr":true,"aci_session_ids":bound.session_ids});
        let response = self
            .http
            .post(format!("{PROXY}/v1/chat/completions"))
            .bearer_auth(key.as_str())
            .json(&body)
            .send()
            .await
            .map_err(|_| {
                Error(
                    StatusCode::BAD_GATEWAY,
                    "provider_error",
                    "Provider connection failed",
                )
            })?;
        Ok((response, key))
    }
    /// Accept only an affirmative verdict with all required receipt checks. Unknown schemas fail closed.
    pub async fn receipt(&self, id: &str, key: &str) -> Result<()> {
        if !receipt_id(id) {
            return Err(blocked());
        }
        let response = self
            .http
            .post(format!("{CONTROL}/receipts/{id}/verify"))
            .bearer_auth(key)
            .timeout(Duration::from_secs(35))
            .send()
            .await
            .map_err(|_| blocked())?;
        if !response.status().is_success() {
            return Err(blocked());
        }
        let v: Value = response.json().await.map_err(|_| blocked())?;
        if !receipt_verdict(&v) {
            return Err(blocked());
        }
        Ok(())
    }
}
fn strict_transcript(s: &str) -> bool {
    if s.lines()
        .any(|l| matches!(l.split_whitespace().next(), Some("FAIL" | "SKIP")))
    {
        return false;
    }
    let mut all = true;
    for i in 1..=6 {
        let id = format!("id-{i}");
        all &= s.lines().any(|l| {
            let mut a = l.split_whitespace();
            a.next() == Some("PASS")
                && a.next() == Some(id.as_str())
                && (i != 1 || l.contains("TCB status UpToDate"))
        });
    }
    all && s
        .lines()
        .any(|l| l.trim_start().starts_with("VERIFIED (6 pass"))
}
pub fn receipt_id(v: &str) -> bool {
    !v.is_empty()
        && v.len() <= 160
        && v.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}
fn receipt_verdict(v: &Value) -> bool {
    let verdict = v
        .get("verdict")
        .and_then(Value::as_str)
        .or_else(|| v.pointer("/verdict/line").and_then(Value::as_str));
    if !verdict.is_some_and(|s| s == "VERIFIED" || s.starts_with("VERIFIED (")) {
        return false;
    }
    let Some(lines) = v.get("lines").and_then(Value::as_array) else {
        return false;
    };
    [
        "receipt-1",
        "receipt-2",
        "receipt-3",
        "receipt-4",
        "upstream-1",
        "upstream-2",
    ]
    .iter()
    .all(|id| {
        lines
            .iter()
            .any(|l| l["id"].as_str() == Some(*id) && l["status"].as_str() == Some("PASS"))
    })
}
pub async fn ready(s: &App, m: &Model) -> Result<()> {
    if s.cfg.mock {
        return Ok(());
    }
    let p = s.provider.as_ref().ok_or_else(blocked)?;
    p.model(m)?;
    crate::catalog::require(s, m).await?;
    p.ensure().await
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_partial_and_weak_tcb() {
        assert!(!strict_transcript("VERIFIED (6 pass)"));
        assert!(!receipt_verdict(&serde_json::json!({"verdict":"VERIFIED"})));
        assert!(!receipt_id("../test"));
    }
}
