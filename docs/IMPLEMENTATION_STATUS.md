# V3 implementation and acceptance status

This is a **source candidate, not a completed production release**. It extends the V2 archive, not the inaccessible live GitHub checkout. There are three different states: source written, independent tests passed, and deployment acceptance passed. Do not equate them.

## December 14 local baseline and refactor

The user reported passing Rust compilation and all nine unit tests, six standalone schema/policy/protocol suites, mock HTTP integration, React build, the 16 UI acceptance checks and usage-attribution regression and UI checks before restructuring. Migration 0004 adds immutable source attribution, durable per-key totals and legacy unknown classification. The latest uploaded source includes those changes and the patched HPKE dependency. The new refactor is a separate candidate; standalone Python/Node tests passed here, but fresh Rust/React compilation and UI checks are pending. Hardware tests and production blockers below remain binding. Read [code map](CODE_MAP.md) and [local regression](LOCAL_REGRESSION.md).

## V3 delta — December 11, 2026

- User selected Phala Confidential AI through PAP, all models, and the existing CVM. Development is now mock-only; no direct Phala fallback. Full filtered confidential catalog snapshots with deterministic aliases, presence tracking, metadata fingerprints and on-demand freshness (five minutes maximum for cached admission; selector/catalog explicitly refresh).
- Signed provider policy v2 binds each chat model's full catalog metadata fingerprint and approved session subset, with an explicit capability. A discovery-only signed gateway policy may contain no model approvals. New routes cannot execute until signed, registered and enabled. Removed or changed entries fail closed at selection and are checked again before dispatch. The full row hash is intentionally conservative and may require review even for cosmetic provider metadata changes.
- Admin catalog export and explicit atomic bulk activation with user-entered markup. Existing disabled models and price revisions are preserved. Non-chat endpoints remain deferred per the Q&A; non-chat and unreviewed models are catalog-only unless a chat-compatible route is explicitly approved.
- Additive 0003 migration; isolated existing-CVM compose with a separate disposable volume, read-only deployment preflight, offline provider-policy validation and signer. No existing VM/database access or changes performed.
- Executed tests: SQLite snapshot rollback/removal and price drift, preserved aliases and existing disabled pricing/wallet data, original V1/V2 SQL and concurrency tests, offline Ed25519 provider-policy signature/tamper tests, Python→Node AES-GCM format test, TypeScript syntax, YAML/JSON/TOML parsing and shell syntax. Rust and full frontend builds remain unexecuted. No live catalog was retrieved with the user's key.

## What changed since V1

- Browser-side DCAP quote verification and Ed25519 manifest/revocation checks; attestation binds fresh challenge, X25519 public key, channel identifier and manifest digest. The frontend pins the signer at build time; the backend independently pins the same signer at build time.
- HPKE X25519/HKDF-SHA256/AES-256-GCM request encryption, separate exported AES-GCM response key, authenticated ordered response frames and terminal marker. Cookie plus persistent nonextractable browser ECDSA PoP key. Protected browser requests enter the application in process, not over public plaintext management endpoints.
- PAP-based live transport candidate, static ACI session IDs, 24-hour independent gateway verification cache, signed model approval, streaming/nonstreaming, error handling, cancellation by dropping the stream, receipt-aware settlement and conservative reconciliation holds.
- Persistent login/reset throttling, atomic pricing-revision recheck, durable receipt claim deduplication, immutable refund and correction evidence, accounting health and metering incident suspension. Additive V1→V2 migration.
- Manual hardware-test build and deployment templates, signer and PAP hash pinning, guest secret-file interface. No automatic production deployment.

## Executed checks

- SQLite migration/schema, wallet concurrency (12 competing writers, five accepted), constraints, immutable ledger/prices, foreign keys and integrity.
- V1→V2 additive migration, persistent throttle counters, durable receipt uniqueness, immutable adjustments.
- Python AES-GCM → Node WebCrypto test of frame data and wrong kind, request identity and sequence rejection. This tests the protocol frame format, not the Rust/browser implementation or HPKE interoperability.
- TypeScript syntax parser, Python syntax, configuration parse and ZIP integrity. No full TypeScript dependency/type build.

## Acceptance blockers (do not remove the production gate)

1. Rust and npm toolchains/dependency resolution in a network-enabled build environment: cargo test, full TypeScript type checking and Vite build, mock HTTP integration, dependency/security review and committed lockfiles. Rust compiler, Docker and npm network access were unavailable during source authoring.
2. Real Phala TDX quote format, dstack socket permissions, exact measurement offsets and collateral endpoint, browser DCAP API/status behavior, certificate/CRL checks and negative fixtures, exact HPKE API and Rust↔browser interoperability, PoP persistence and terminal/replay tests. The implemented protocol requires independent cryptographic review. A locally verified quote does not protect against malicious frontend JavaScript served from the trusted origin.
3. PAP version and binary review, exact CLI and receipt schema integration fixtures, and per-upstream confidential evidence validation. Gateway attestation and static session pins are not by themselves a full independent attestation of each downstream LLM. Establish the actual upstream provider policy and audit evidence. Receipt verification is conservative; do not assume it authenticates the reported billable counters until tested/documented against selected route. No unverified provider route may be enabled for paying users.
4. Real metering contract: provider-enforced ceilings, inclusion of all billed units (hidden/reasoning/cache/tool tokens), actual price and supported parameters for each model, receipt-linked billing evidence, over-ceiling incident procedure. The signed model policy is approval metadata, not proof of enforcement. In the candidate, reserved exposure uses the full approved input ceiling and requested output ceiling; it does not use a validated per-model tokenizer to minimize the reservation. Uncertain charges stay held; admin reconciliation remains evidence-dependent. No fabricated token usage or automatic uncertain refunds.
5. Attestation-gated dstack secret release and encrypted/sealed SQLite volume, rotation, measured in-TEE TLS ingress for developer API, release key handling and real hardware deployment/rollback. The template consumes guest secret files, but cannot establish their provisioning provenance. Developer API is disabled by default in hardware-test. Direct TLS developer clients have a different trust path from the website HPKE client; don't claim independently verified client-side developer attestation until that path is tested.
6. Complete adversarial concurrency, crash, partial stream, revocation, CORS, session, provider failure, key rotation and real hardware tests. Monitoring currently exposes safe aggregate admin accounting state, not a comprehensive external incident/alert stack. No external automatic backup as previously agreed; catastrophic data loss is an accepted risk, to revisit separately.

The 65-row [Q&A acceptance matrix](QA_ACCEPTANCE.md) maps agreed decisions to source and remaining verification. APP_MODE=production is intentionally rejected. Hardware-test only allows synthetic test data and disposable credit. No real customer funds, no sensitive prompts, no claim of audit or production completeness.
