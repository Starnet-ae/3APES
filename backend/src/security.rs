//! Encrypted browser transport. Only public endpoints are exposed in hardware-test mode.
//! Application routes are invoked in-process; no header-based bypass on the public listener.
use crate::{envval, now, App, Error, Result};
use aes_gcm::{
    aead::{Aead, KeyInit, Payload},
    Aes256Gcm, Nonce,
};
use axum::{
    body::{to_bytes, Body},
    extract::{DefaultBodyLimit, State},
    http::{header, HeaderMap, HeaderValue, Method, Request, StatusCode},
    response::Response,
    routing::{get, post},
    Json, Router,
};
use ed25519_dalek::{pkcs8::DecodePublicKey, Signature, VerifyingKey};
use futures_util::StreamExt;
use hpke::{
    aead::AesGcm256, kdf::HkdfSha256, kem::X25519HkdfSha256, Deserializable, Kem, OpModeR,
    Serializable,
};
use p256::ecdsa::{signature::Verifier, Signature as PopSignature, VerifyingKey as PopKey};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256, Sha512};
use std::{
    collections::{HashMap, HashSet},
    sync::{
        atomic::{AtomicI64, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};
use tokio::sync::{mpsc, Semaphore};
use tokio_stream::wrappers::ReceiverStream;
use tower::ServiceExt;
use tower_http::cors::CorsLayer;
use zeroize::Zeroizing;

type K = X25519HkdfSha256;
type PrivateKey = <K as Kem>::PrivateKey;
const MAX_CHANNELS: usize = 1024;
const MAX_REQUESTS: usize = 8192;
const MAX_FRAME: usize = 64 * 1024;
const COOKIE: &str = "__Host-threeapes";
const POP_HEADER: &str = "x-3apes-verified-pop";
const INFO: &str = "3apes/hpke/request/v2";
const EXPORT: &[u8] = b"3apes/hpke/response/aes256gcm/v2";
fn invalid() -> Error {
    Error(
        StatusCode::BAD_REQUEST,
        "secure_channel_rejected",
        "Secure channel rejected; establish a fresh attested channel",
    )
}
fn unavailable() -> Error {
    Error(
        StatusCode::SERVICE_UNAVAILABLE,
        "security_unavailable",
        "Attested channel unavailable",
    )
}
pub fn release_key() -> anyhow::Result<VerifyingKey> {
    let raw = hex::decode(option_env!("THREEAPES_RELEASE_SIGNER_HEX").unwrap_or(""))?;
    anyhow::ensure!(raw.len() == 44, "release signer not pinned at build time");
    Ok(VerifyingKey::from_public_key_der(&raw)?)
}
#[derive(Deserialize)]
pub struct Manifest {
    #[serde(default)]
    freshness_key: Option<String>,
    #[serde(default)]
    provider_policy_sha256: Option<String>,
    #[serde(default)]
    allow_signup: bool,
    #[serde(default)]
    allow_api: bool,
    protocol: String,
    image_digest: String,
    mrtd: String,
    rtmr0: String,
    rtmr1: String,
    rtmr2: String,
    rtmr3: String,
    not_before: i64,
    not_after: i64,
    debug_allowed: bool,
    tcb_status: String,
    revocation_epoch: i64,
}
fn hex_len(v: &str, n: usize) -> bool {
    v.len() == n * 2
        && v.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}
impl Manifest {
    fn check(&self, min: i64) -> bool {
        (match self.protocol.as_str() {
            "3apes-release-v1" => {
                self.freshness_key.is_none()
                    && self.provider_policy_sha256.is_none()
                    && !self.allow_api
                    && !self.allow_signup
            }
            "3apes-release-v2" => {
                self.freshness_key.as_ref().is_some_and(|k| hex_len(k, 32))
                    && self
                        .provider_policy_sha256
                        .as_ref()
                        .is_some_and(|k| hex_len(k, 32))
                    && self.revocation_epoch > 3
                    && self.not_after.saturating_sub(self.not_before) <= 31 * 86400
            }
            _ => false,
        }) && self
            .image_digest
            .strip_prefix("sha256:")
            .is_some_and(|s| hex_len(s, 32))
            && [
                &self.mrtd,
                &self.rtmr0,
                &self.rtmr1,
                &self.rtmr2,
                &self.rtmr3,
            ]
            .iter()
            .all(|s| hex_len(s, 48))
            && self.not_before <= now()
            && self.not_after > now()
            && !self.debug_allowed
            && self.tcb_status == "UpToDate"
            && self.revocation_epoch >= min
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RevocationEnvelope {
    payload_hex: String,
    signature_hex: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Revocations {
    protocol: String,
    epoch: i64,
    not_before: i64,
    not_after: i64,
    revoked_image_digests: Vec<String>,
}
struct Channel {
    sk: PrivateKey,
    expires: i64,
    used: HashSet<String>,
}
pub struct Security {
    manifest: Vec<u8>,
    signature: Vec<u8>,
    policy: Manifest,
    channels: Mutex<HashMap<String, Channel>>,
    quote_limit: Semaphore,
    revocation_high: AtomicI64,
    fresh_until: AtomicI64,
}
impl Security {
    pub fn load() -> anyhow::Result<Arc<Self>> {
        let manifest = std::fs::read(envval("RELEASE_MANIFEST", "/run/release/manifest.json"))?;
        let signature = std::fs::read(envval("RELEASE_SIGNATURE", "/run/release/manifest.sig"))?;
        anyhow::ensure!(
            manifest.len() <= 32768 && signature.len() == 64,
            "invalid release files"
        );
        let key = release_key()?;
        key.verify_strict(&manifest, &Signature::from_slice(&signature)?)?;
        let policy: Manifest = serde_json::from_slice(&manifest)?;
        let min = envval("MIN_REVOCATION_EPOCH", "0").parse()?;
        anyhow::ensure!(policy.check(min), "invalid release policy");
        Ok(Arc::new(Self {
            manifest,
            signature,
            policy,
            channels: Mutex::new(HashMap::new()),
            quote_limit: Semaphore::new(4),
            revocation_high: AtomicI64::new(min),
            fresh_until: AtomicI64::new(0),
        }))
    }
    pub(crate) fn binds(&self, signup: bool, api: bool, provider_hash: &str) -> bool {
        self.policy.allow_signup == signup
            && self.policy.allow_api == api
            && self.policy.provider_policy_sha256.as_deref() == Some(provider_hash)
    }
    pub(crate) fn delegated(&self) -> bool {
        self.policy.freshness_key.is_some()
    }
    pub(crate) async fn watch(self: &Arc<Self>, db: sqlx::SqlitePool) -> anyhow::Result<()> {
        if !self.delegated() {
            return Ok(());
        }
        sqlx::query("CREATE TABLE IF NOT EXISTS release_floor(slot INTEGER PRIMARY KEY CHECK(slot=1),epoch INTEGER NOT NULL)").execute(&db).await?;
        let high=sqlx::query_scalar::<_,i64>("INSERT INTO release_floor VALUES(1,?) ON CONFLICT(slot) DO UPDATE SET epoch=max(epoch,excluded.epoch) RETURNING epoch")
            .bind(self.policy.revocation_epoch).fetch_one(&db).await?;
        self.revocation_high.store(high, Ordering::SeqCst);
        anyhow::ensure!(high == self.policy.revocation_epoch, "Superseded release");
        let sec = self.clone();
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(12))
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .build()?;
        tokio::spawn(async move {
            loop {
                if sec.refresh(&http, &db).await.is_err() {
                    eprintln!("Release freshness unavailable");
                }
                tokio::time::sleep(Duration::from_secs(120)).await;
            }
        });
        Ok(())
    }
    async fn refresh(&self, http: &reqwest::Client, db: &sqlx::SqlitePool) -> anyhow::Result<()> {
        let mut res = http
            .get("https://3apes.ai/.well-known/3apes-revocations.json")
            .header("Cache-Control", "no-store")
            .send()
            .await?
            .error_for_status()?;
        let mut raw = Vec::new();
        while let Some(b) = res.chunk().await? {
            anyhow::ensure!(raw.len() + b.len() <= 262144, "document too large");
            raw.extend_from_slice(&b);
        }
        let e: RevocationEnvelope = serde_json::from_slice(&raw)?;
        let payload = hex::decode(e.payload_hex)?;
        let sig = Signature::from_slice(&hex::decode(e.signature_hex)?)?;
        // A higher offline-signed epoch permanently supersedes this release.
        if release_key()?.verify_strict(&payload, &sig).is_ok() {
            let r: Revocations = serde_json::from_slice(&payload)?;
            anyhow::ensure!(
                r.protocol == "3apes-revocations-v1"
                    && r.epoch > self.policy.revocation_epoch
                    && r.not_before <= now()
                    && r.not_after > r.not_before
                    && r.not_after.saturating_sub(r.not_before) <= 86400,
                "invalid supersession"
            );
            self.revocation_high.fetch_max(r.epoch, Ordering::SeqCst);
            sqlx::query("UPDATE release_floor SET epoch=max(epoch,?) WHERE slot=1")
                .bind(r.epoch)
                .execute(db)
                .await?;
            return Ok(());
        }
        let key = hex::decode(self.policy.freshness_key.as_ref().unwrap())?;
        let key = VerifyingKey::from_bytes(key.as_slice().try_into()?)?;
        anyhow::ensure!(
            key != release_key()? && !key.is_weak(),
            "invalid freshness key"
        );
        let expiry = check_freshness(&key, &self.manifest, &payload, &sig, now())?;
        self.fresh_until
            .fetch_max(expiry.min(self.policy.not_after), Ordering::SeqCst);
        Ok(())
    }
    pub(crate) fn valid(&self) -> bool {
        self.policy.not_after > now()
            && self.policy.not_before <= now()
            && self.revocations().unwrap_or(false)
    }
    fn revocations(&self) -> anyhow::Result<bool> {
        if self.policy.freshness_key.is_some() {
            return Ok(self.fresh_until.load(Ordering::SeqCst) > now()
                && self.revocation_high.load(Ordering::SeqCst) <= self.policy.revocation_epoch);
        }
        let raw = std::fs::read(envval(
            "RELEASE_REVOCATIONS",
            "/run/release/revocations.json",
        ))?;
        anyhow::ensure!(raw.len() <= 262144, "revocation document too large");
        let e: RevocationEnvelope = serde_json::from_slice(&raw)?;
        let payload = hex::decode(e.payload_hex)?;
        release_key()?.verify_strict(
            &payload,
            &Signature::from_slice(&hex::decode(e.signature_hex)?)?,
        )?;
        let r: Revocations = serde_json::from_slice(&payload)?;
        if r.protocol != "3apes-revocations-v1"
            || r.not_before > now()
            || r.not_after <= now()
            || r.not_after.saturating_sub(r.not_before) > 86400
            || r.epoch < self.policy.revocation_epoch
            || r.revoked_image_digests
                .iter()
                .any(|x| !x.strip_prefix("sha256:").is_some_and(|d| hex_len(d, 32)))
        {
            return Ok(false);
        }
        let old = self.revocation_high.fetch_max(r.epoch, Ordering::SeqCst);
        Ok(r.epoch >= old && !r.revoked_image_digests.contains(&self.policy.image_digest))
    }
}
#[derive(Deserialize)]
pub struct Challenge {
    challenge: String,
}
fn binding(challenge: &[u8], pk: &[u8], channel: &str, manifest: &[u8]) -> [u8; 64] {
    let mut h = Sha512::new();
    h.update(b"3apes/quote/v2\0");
    h.update(challenge);
    h.update(pk);
    h.update(channel.as_bytes());
    h.update(Sha256::digest(manifest));
    h.finalize().into()
}
async fn quote(data: &[u8; 64]) -> Result<Vec<u8>> {
    let mut cmd = tokio::process::Command::new("/usr/bin/curl");
    cmd.args([
        "--fail",
        "--silent",
        "--max-time",
        "12",
        "--max-filesize",
        "1048576",
        "--unix-socket",
        "/var/run/dstack.sock",
        &format!(
            "http://localhost/GetQuote?report_data=0x{}",
            hex::encode(data)
        ),
    ])
    .kill_on_drop(true);
    let output = tokio::time::timeout(Duration::from_secs(15), cmd.output())
        .await
        .map_err(|_| unavailable())?
        .map_err(|_| unavailable())?;
    if !output.status.success() || output.stdout.len() > 1048576 {
        return Err(unavailable());
    }
    let v: Value = serde_json::from_slice(&output.stdout).map_err(|_| unavailable())?;
    let q = v["quote"].as_str().ok_or_else(unavailable)?;
    let q = hex::decode(q.strip_prefix("0x").unwrap_or(q)).map_err(|_| unavailable())?;
    if q.len() < 636 || q.len() > 65536 {
        return Err(unavailable());
    }
    Ok(q)
}
fn check_origin(s: &App, h: &HeaderMap) -> Result<()> {
    if h.get(header::ORIGIN).and_then(|v| v.to_str().ok()) != Some(s.cfg.origin.as_str()) {
        return Err(Error::denied());
    }
    Ok(())
}
async fn attest(
    State(s): State<App>,
    h: HeaderMap,
    Json(b): Json<Challenge>,
) -> Result<Json<Value>> {
    check_origin(&s, &h)?;
    let sec = s.security.as_ref().ok_or_else(unavailable)?;
    if !sec.valid() || !hex_len(&b.challenge, 32) {
        return Err(invalid());
    }
    let _permit = sec.quote_limit.try_acquire().map_err(|_| unavailable())?;
    let challenge = hex::decode(&b.challenge).map_err(|_| invalid())?;
    let (sk, pk) = K::gen_keypair(&mut rand::rngs::OsRng);
    let pk = pk.to_bytes();
    let channel = crate::id();
    let q = quote(&binding(&challenge, &pk, &channel, &sec.manifest)).await?;
    let expires = (now() + 86400).min(sec.policy.not_after);
    let mut channels = sec.channels.lock().map_err(|_| unavailable())?;
    channels.retain(|_, c| c.expires > now());
    if channels.len() >= MAX_CHANNELS {
        return Err(unavailable());
    }
    channels.insert(
        channel.clone(),
        Channel {
            sk,
            expires,
            used: HashSet::new(),
        },
    );
    Ok(Json(
        json!({"channel":channel,"server_key":hex::encode(pk),"quote":hex::encode(q),"manifest":hex::encode(&sec.manifest),"signature":hex::encode(&sec.signature),"expires":expires}),
    ))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Envelope {
    channel: String,
    request_id: String,
    enc: String,
    ciphertext: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Plain {
    method: String,
    path: String,
    body: Option<String>,
    idempotency_key: Option<String>,
    pop_key: String,
    pop_sig: String,
}
fn is_uuid(v: &str) -> bool {
    uuid::Uuid::parse_str(v).is_ok_and(|u| u.to_string() == v)
}
fn req_aad(channel: &str, request: &str) -> String {
    format!("{INFO}/{channel}/{request}")
}
fn pop_message(channel: &str, request: &str, p: &Plain) -> String {
    format!(
        "3apes/pop/v2\n{channel}\n{request}\n{}\n{}\n{}\n{}",
        p.method,
        p.path,
        p.idempotency_key.as_deref().unwrap_or(""),
        hex::encode(Sha256::digest(p.body.as_deref().unwrap_or("").as_bytes()))
    )
}
fn verify_pop(channel: &str, request: &str, p: &Plain) -> Result<()> {
    if !hex_len(&p.pop_key, 65) || !hex_len(&p.pop_sig, 64) {
        return Err(invalid());
    }
    let pk = PopKey::from_sec1_bytes(&hex::decode(&p.pop_key).map_err(|_| invalid())?)
        .map_err(|_| invalid())?;
    let sig = PopSignature::from_slice(&hex::decode(&p.pop_sig).map_err(|_| invalid())?)
        .map_err(|_| invalid())?;
    pk.verify(pop_message(channel, request, p).as_bytes(), &sig)
        .map_err(|_| invalid())
}
fn allowed_path(path: &str) -> bool {
    path.starts_with("/api/")
        && path.len() <= 256
        && path
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'_'))
        && !path.starts_with("/api/security/")
        && !path.contains("//")
}
fn cookie(h: &HeaderMap) -> Option<String> {
    let mut found = None;
    for v in h.get_all(header::COOKIE).iter() {
        for pair in v.to_str().ok()?.split(';') {
            let (k, v) = pair.trim().split_once('=')?;
            if k == COOKIE {
                if found.is_some() || !v.starts_with("ss_") || !hex_len(&v[3..], 32) {
                    return None;
                }
                found = Some(v.to_string())
            }
        }
    }
    found
}
fn response_aad(channel: &str, request: &str, seq: u64, kind: u8) -> String {
    format!("3apes/response/v2/{channel}/{request}/{seq}/{kind}")
}
fn encrypt_frame(
    cipher: &Aes256Gcm,
    channel: &str,
    request: &str,
    seq: u64,
    kind: u8,
    bytes: &[u8],
) -> Result<Vec<u8>> {
    let mut nonce = [0u8; 12];
    nonce[4..].copy_from_slice(&seq.to_be_bytes());
    let aad = response_aad(channel, request, seq, kind);
    let ct = cipher
        .encrypt(
            Nonce::from_slice(&nonce),
            Payload {
                msg: bytes,
                aad: aad.as_bytes(),
            },
        )
        .map_err(|_| Error::internal())?;
    let mut line = serde_json::to_vec(&json!({"seq":seq,"kind":kind,"ct":hex::encode(ct)}))
        .map_err(|_| Error::internal())?;
    line.push(b'\n');
    Ok(line)
}
async fn tunnel(State(s): State<App>, h: HeaderMap, Json(e): Json<Envelope>) -> Result<Response> {
    check_origin(&s, &h)?;
    let sec = s.security.as_ref().ok_or_else(unavailable)?;
    if !sec.valid()
        || !is_uuid(&e.channel)
        || !is_uuid(&e.request_id)
        || !hex_len(&e.enc, 32)
        || e.ciphertext.len() > 4_500_000
    {
        return Err(invalid());
    }
    let enc = <K as Kem>::EncappedKey::from_bytes(&hex::decode(&e.enc).map_err(|_| invalid())?)
        .map_err(|_| invalid())?;
    let ciphertext = hex::decode(&e.ciphertext).map_err(|_| invalid())?;
    let aad = req_aad(&e.channel, &e.request_id);
    let (p, key) = {
        let mut channels = sec.channels.lock().map_err(|_| unavailable())?;
        let ch = channels
            .get_mut(&e.channel)
            .filter(|c| c.expires > now())
            .ok_or_else(invalid)?;
        if ch.used.len() >= MAX_REQUESTS || ch.used.contains(&e.request_id) {
            return Err(invalid());
        }
        let mut ctx = hpke::setup_receiver::<AesGcm256, HkdfSha256, K>(
            &OpModeR::Base,
            &ch.sk,
            &enc,
            aad.as_bytes(),
        )
        .map_err(|_| invalid())?;
        let raw = Zeroizing::new(
            ctx.open(&ciphertext, aad.as_bytes())
                .map_err(|_| invalid())?,
        );
        let p: Plain = serde_json::from_slice(&raw).map_err(|_| invalid())?;
        verify_pop(&e.channel, &e.request_id, &p)?;
        let mut key = Zeroizing::new([0u8; 32]);
        ctx.export(EXPORT, &mut key[..]).map_err(|_| invalid())?;
        ch.used.insert(e.request_id.clone());
        (p, key)
    };
    if !allowed_path(&p.path)
        || !matches!(p.method.as_str(), "GET" | "POST" | "PATCH" | "DELETE")
        || p.idempotency_key.as_ref().is_some_and(|x| !is_uuid(x))
    {
        return Err(invalid());
    }
    let mut req = Request::builder()
        .method(p.method.as_str())
        .uri(p.path.as_str())
        .header(header::CONTENT_TYPE, "application/json")
        .header(POP_HEADER, p.pop_key.as_str());
    if let Some(token) = cookie(&h) {
        req = req.header(header::AUTHORIZATION, format!("Bearer {token}"));
    }
    if let Some(k) = p.idempotency_key {
        req = req.header("idempotency-key", k);
    }
    let req = req
        .body(Body::from(p.body.unwrap_or_default()))
        .map_err(|_| invalid())?;
    let inner = crate::router(s.clone())
        .oneshot(req)
        .await
        .map_err(|_| Error::internal())?;
    let (status, content_type) = (
        inner.status(),
        inner
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("application/octet-stream")
            .to_owned(),
    );
    let mut body = inner.into_body();
    let mut cookie_out = None;
    if status.is_success()
        && p.method == "POST"
        && matches!(p.path.as_str(), "/api/login" | "/api/register")
    {
        let bytes = to_bytes(body, 65536).await.map_err(|_| Error::internal())?;
        let mut v: Value = serde_json::from_slice(&bytes).map_err(|_| Error::internal())?;
        let token = v
            .as_object_mut()
            .and_then(|m| m.remove("token"))
            .and_then(|v| v.as_str().map(str::to_string))
            .ok_or_else(Error::internal)?;
        cookie_out = Some(format!(
            "{COOKIE}={token}; Max-Age=86400; Path=/; Secure; HttpOnly; SameSite=Strict"
        ));
        body = Body::from(v.to_string());
    } else if status.is_success() && p.path == "/api/logout" {
        cookie_out = Some(format!(
            "{COOKIE}=; Max-Age=0; Path=/; Secure; HttpOnly; SameSite=Strict"
        ));
    }
    let cipher = Aes256Gcm::new_from_slice(&key[..]).map_err(|_| Error::internal())?;
    let (tx, rx) = mpsc::channel::<std::result::Result<Vec<u8>, std::io::Error>>(8);
    let channel = e.channel;
    let request = e.request_id;
    tokio::spawn(async move {
        let mut seq = 0u64;
        let meta = json!({"status":status.as_u16(),"content_type":content_type}).to_string();
        if send_frame(
            &tx,
            &cipher,
            &channel,
            &request,
            &mut seq,
            0,
            meta.as_bytes(),
        )
        .await
        .is_err()
        {
            return;
        }
        let mut chunks = body.into_data_stream();
        while let Some(chunk) = chunks.next().await {
            match chunk {
                Ok(bytes) => {
                    for part in bytes.chunks(MAX_FRAME) {
                        if send_frame(&tx, &cipher, &channel, &request, &mut seq, 1, part)
                            .await
                            .is_err()
                        {
                            return;
                        }
                    }
                }
                Err(_) => {
                    let _ = send_frame(
                        &tx,
                        &cipher,
                        &channel,
                        &request,
                        &mut seq,
                        3,
                        b"internal_stream_error",
                    )
                    .await;
                    return;
                }
            }
        }
        let _ = send_frame(&tx, &cipher, &channel, &request, &mut seq, 2, b"").await;
    });
    let mut response = Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "application/x-ndjson")
        .header(header::CACHE_CONTROL, "no-store")
        .header("x-accel-buffering", "no");
    if let Some(c) = cookie_out {
        response = response.header(header::SET_COOKIE, c);
    }
    response
        .body(Body::from_stream(ReceiverStream::new(rx)))
        .map_err(|_| Error::internal())
}
async fn send_frame(
    tx: &mpsc::Sender<std::result::Result<Vec<u8>, std::io::Error>>,
    cipher: &Aes256Gcm,
    channel: &str,
    request: &str,
    seq: &mut u64,
    kind: u8,
    data: &[u8],
) -> Result<()> {
    let frame = encrypt_frame(cipher, channel, request, *seq, kind, data)?;
    *seq = seq.checked_add(1).ok_or_else(Error::internal)?;
    tx.send(Ok(frame))
        .await
        .map_err(|_| Error::conflict("Client disconnected"))
}
pub fn public_router(s: App) -> Router {
    let origin: HeaderValue = s.cfg.origin.parse().expect("valid origin");
    let r = Router::new()
        .route("/healthz", get(crate::routes::health))
        .route("/api/security/status", get(status))
        .route("/api/security/attest", post(attest))
        .route("/api/security/request", post(tunnel));
    let r = if s.cfg.developer_tls {
        r.route("/v1/models", get(crate::models::api_models))
            .route("/v1/chat/completions", post(crate::inference::developer))
            .route("/v1/usage", get(crate::billing::api_usage))
    } else {
        r
    };
    r.layer(DefaultBodyLimit::max(5 * 1024 * 1024))
        .layer(
            CorsLayer::new()
                .allow_origin(origin)
                .allow_credentials(true)
                .allow_methods([Method::GET, Method::POST])
                .allow_headers([header::CONTENT_TYPE]),
        )
        .with_state(s)
}
pub async fn status(State(s): State<App>) -> Json<Value> {
    Json(
        json!({"mode":if s.security.is_some(){"hardware-test"}else{"development"},"release_current":s.security.as_ref().is_some_and(|sec|sec.valid()),"signup_enabled":s.cfg.signup,"password_reset_enabled":!s.cfg.mail_key.is_empty() && !s.cfg.mail_from.is_empty(),"developer_api":s.cfg.developer_tls,"router_attestation_verified":false,"browser_hpke_enabled":s.security.is_some(),"provider_independently_verified":false,"production_ready":false,"mock_provider":s.cfg.mock,"message":"Verification is performed independently by each client. Candidate only; no real customer funds or confidential prompts."}),
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn frame_binds_order_and_identity() {
        let c = Aes256Gcm::new_from_slice(&[7; 32]).unwrap();
        let a = encrypt_frame(&c, "ch", "req", 0, 1, b"hi").unwrap();
        let j: Value = serde_json::from_slice(&a).unwrap();
        let ct = hex::decode(j["ct"].as_str().unwrap()).unwrap();
        let n = [0; 12];
        assert!(c
            .decrypt(
                Nonce::from_slice(&n),
                Payload {
                    msg: &ct,
                    aad: response_aad("ch", "req", 0, 1).as_bytes()
                }
            )
            .is_ok());
        assert!(c
            .decrypt(
                Nonce::from_slice(&n),
                Payload {
                    msg: &ct,
                    aad: response_aad("ch", "req", 0, 2).as_bytes()
                }
            )
            .is_err());
    }
    #[test]
    fn paths() {
        assert!(allowed_path("/api/chats/abc-12/messages"));
        assert!(!allowed_path("/v1/chat/completions"));
        assert!(!allowed_path("/api/security/request"));
        assert!(!allowed_path("/api/../v1/models"));
    }
    #[test]
    fn different_binding() {
        assert_ne!(
            binding(&[0; 32], &[1; 32], "a", b"manifest"),
            binding(&[0; 32], &[1; 32], "b", b"manifest")
        );
    }
}

// Fixed 15-minute intervals. No free-form statements or authority to issue releases.
fn check_freshness(
    key: &VerifyingKey,
    manifest: &[u8],
    payload: &[u8],
    sig: &Signature,
    t: i64,
) -> anyhow::Result<i64> {
    key.verify_strict(payload, sig)?;
    let digest = hex::encode(Sha256::digest(manifest));
    for start in [t / 900 * 900, t / 900 * 900 - 900] {
        let expected = format!("3apes-freshness-v1\n{digest}\n{start}");
        if payload == expected.as_bytes() {
            return Ok(start + 1800);
        }
    }
    anyhow::bail!("Freshness response expired or scoped to another release")
}
#[cfg(test)]
#[test]
fn freshness_is_limited_to_one_exact_manifest_and_two_intervals() {
    use ed25519_dalek::{Signer, SigningKey};
    let sk = SigningKey::from_bytes(&[8u8; 32]);
    let key = sk.verifying_key();
    let msg = format!(
        "3apes-freshness-v1\n{}\n900",
        hex::encode(Sha256::digest(b"release"))
    );
    let data = msg.as_bytes();
    let sig = sk.sign(data);
    assert_eq!(
        check_freshness(&key, b"release", data, &sig, 2699).unwrap(),
        2700
    );
    assert!(check_freshness(&key, b"release", data, &sig, 2700).is_err());
    assert!(check_freshness(&key, b"release", data, &sig, 899).is_err());
    assert!(check_freshness(&key, b"release-2", data, &sig, 901).is_err());
    assert!(check_freshness(&key, b"release", data, &sk.sign(b"wrong"), 901).is_err());
}
