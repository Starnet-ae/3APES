# 3apes Next — Architecture Q&A Implementation Audit

**Date:** 27 November 2026
**Basis:** `3apes_architecture_QA.md` (65 reconstructed decisions) cross-checked against **the uploaded** `3apes-next-source.zip` (not the current working Mac/GitHub checkout).
**Verification:** All five included Python/SQLite invariant tests passed in this review environment. Rust toolchain and installed frontend dependencies were unavailable, so `cargo test`, `cargo check`, `npm build`, integration tests, hardware attestation and deployment could **not** be independently verified.

## Status key

- **In source:** implementation present in archive; this **does not** certify compilation, integration correctness, security audit or deployment.
- **Partial:** important decision elements implemented but other requirements are missing or not validated.
- **Missing:** implementation required by the Q&A absent from archive.
- **Decision only:** architecture/risk/release policy, not a feature demonstrably operational in this archive.

## Summary

| Status | Number of Q&A items |
|---|---:|
| In source | 22 |
| Partial | 25 |
| Missing | 13 |
| Decision only | 5 |

**Interpret these counts as document coverage, not a percentage of production readiness.** A missing cryptographic prerequisite can block the whole release even when many unrelated features are written.

## Detailed Q&A checklist

### 01. Purpose, product scope and boundaries

| Q | Question | Status | Implementation evidence / caveat | Source |
|---|---|---|---|---|
| Q01 | What exactly is 3apes? | **Partial** | Router, website and APIs exist as source; confidential claims not implemented. | `backend/src/main.rs; frontend/src/App.tsx` |
| Q02 | Are Chat and the Developer API separate products? | **In source** | Chat persistence and stateless Developer API both associate with one wallet. | `backend/src/inference.rs; backend/migrations/0001_init.sql` |
| Q03 | Will 3apes itself run autonomous agents, tools, MCP servers or workflows? | **In source** | Tool-call payloads can pass through; no agent, MCP or tool execution engine. | `backend/src/inference.rs` |
| Q04 | Should the product expose Phala’s internal model identifiers? | **Partial** | Hashed public aliases exist, but discovery initially sets display_name to the raw provider ID; a renamed provider ID generates a different alias. | `backend/src/models.rs:86-90` |
| Q05 | What is the intended navigation? | **In source** | Navigation tabs and admin visibility are in React; role is also checked server-side. | `frontend/src/App.tsx; backend/src/auth.rs` |

### 02. Deployment topology and databases

| Q | Question | Status | Implementation evidence / caveat | Source |
|---|---|---|---|---|
| Q06 | Where should the frontend be hosted? | **Partial** | React/Vite frontend and Cloudflare Pages runbook exist; live hosting is not verified. | `frontend/; docs/DEPLOYMENT.md` |
| Q07 | Where does the backend run? | **Partial** | Single router and Phala Compose file exist with image placeholder; hardware deployment has not been evidenced. | `deploy/compose.yaml; backend/src/main.rs` |
| Q08 | Do we need PostgreSQL or a managed external database? | **In source** | SQLite pool, WAL, foreign keys, persistent volume and initial SQLx migration. | `backend/src/main.rs:20-26; backend/migrations/0001_init.sql` |
| Q09 | Does a persistent Docker volume count as a backup? | **Decision only** | Persistent volume is configured, no backup or restore implementation; acknowledged data-loss risk. | `deploy/compose.yaml; docs/OPERATIONS.md` |
| Q10 | How do schema changes and rollback work? | **Partial** | Initial migration exists; no proven MVP-to-next upgrade or old-binary rollback/recovery test. | `backend/migrations/0001_init.sql; docs/DEPLOYMENT.md` |

### 03. Account identity, permissions and administration

| Q | Question | Status | Implementation evidence / caveat | Source |
|---|---|---|---|---|
| Q11 | How does a customer join 3apes? | **In source** | Registration, salted Argon2 passwords, sessions, wallets. Login abuse resistance not addressed here. | `backend/src/auth.rs` |
| Q12 | What is the difference between a website session and a Developer API key? | **In source** | Separate require_session and require_api_key with distinct principals. | `backend/src/auth.rs:36-55` |
| Q13 | Why did we decide to split authorization paths? | **In source** | The old token-kind privilege escalation is addressed by separate authentication paths. Negative integration tests still missing. | `backend/src/auth.rs; backend/src/main.rs` |
| Q14 | How many API keys may a user create? | **In source** | Multiple high-entropy hashed API keys, expiry, revocation and one-time disclosure. | `backend/src/auth.rs:90-115` |
| Q15 | Can an API key grant money, create another key, read private chats or change account settings? | **In source** | Developer keys rejected by management/admin endpoints; admin requires session plus SQLite role. | `backend/src/auth.rs; backend/src/main.rs` |
| Q16 | Who can issue credits before online payments are working? | **In source** | Backend admin authorization, bootstrap and idempotent credit grant endpoint/dashboard. | `backend/src/auth.rs; backend/src/billing.rs; frontend/src/App.tsx` |
| Q17 | Did we require MFA at launch? | **Partial** | No mandatory MFA (as agreed), but login abuse prevention and production PoP sessions are absent. | `backend/src/auth.rs; frontend/src/api.ts` |

### 04. Router attestation and browser confidentiality

| Q | Question | Status | Implementation evidence / caveat | Source |
|---|---|---|---|---|
| Q18 | Is HTTPS alone sufficient to claim confidential AI? | **Missing** | Only HTTPS/HTTP adapter; no end-to-end proof that plaintext reaches an approved router TEE. | `backend/src/main.rs:39` |
| Q19 | Who verifies the router’s TDX attestation? | **Missing** | No browser Intel DCAP quote verification or TCB/debug policy. | `frontend/src/api.ts; backend/src/main.rs:39` |
| Q20 | How do we authorize which TDX measurements are trusted? | **Missing** | No offline-signed release manifest or pinned signer verification. | `docs/SECURITY_AND_ATTESTATION.md` |
| Q21 | How is a router encryption key tied to an attested TDX workload? | **Missing** | No fresh browser challenge bound to ephemeral router encryption key in a quote. | `backend/src/; frontend/src/` |
| Q22 | What encryption did we choose for browser-to-router application traffic? | **Missing** | No HPKE, AES-GCM frames, directional keys, or replay defense. | `backend/src/; frontend/src/` |
| Q23 | How should streaming be protected? | **Missing** | SSE exists, but frames are not protected by application-layer authenticated encryption/end markers. | `backend/src/inference.rs:150-235` |
| Q24 | Do browser tabs share one encrypted channel? | **Missing** | No per-tab encrypted channel or proof-of-possession resume. | `frontend/src/api.ts` |
| Q25 | How long may the website’s authenticated security session remain valid? | **Missing** | 12-hour sessionStorage bearer token, not 24-hour PoP secure-session protocol. | `backend/src/auth.rs:75-83; frontend/src/api.ts` |
| Q26 | What happens when the quote, signature or policy check fails? | **Missing** | Inference defaults off; security verification cannot fail closed because the verification protocol does not exist. Env toggle bypasses guard. | `backend/src/main.rs:39; backend/src/inference.rs:99-101` |
| Q27 | Does browser code delivery create a trust assumption? | **Decision only** | Cloudflare JavaScript delivery risk acknowledged in documentation; independent delivered-code protection not implemented. | `docs/SECURITY_AND_ATTESTATION.md` |

### 05. Phala provider trust and inference execution

| Q | Question | Status | Implementation evidence / caveat | Source |
|---|---|---|---|---|
| Q28 | Where do the models actually run? | **Partial** | Phala-compatible HTTP inference adapter exists, but no attested upstream identity or confidential-route proof. | `backend/src/inference.rs:121-145` |
| Q29 | How often should 3apes verify the downstream environment? | **Missing** | No initial/24-hour downstream TEE verification or expiry-based routing block. | `backend/src/; docs/SECURITY_AND_ATTESTATION.md` |
| Q30 | Are provider flags such as aci_verified and zdr sufficient? | **Missing** | No independent verification of aci_verified/zdr and no evidenced no-retention policy; current model schema lacks those flags. | `backend/migrations/0001_init.sql; backend/src/models.rs` |
| Q31 | Should 3apes impose its own inference timeout or retry failed provider calls? | **Partial** | No total inference timeout or automatic retry; connect timeout; best-effort streaming disconnect via channel closure. | `backend/src/main.rs:34-35; backend/src/inference.rs:169-179` |
| Q32 | What if the provider stream stops midway? | **Partial** | Interrupted chat response saved as partial; missing usage holds funds. No authenticated stream and insufficient integration tests. | `backend/src/inference.rs:198-235` |

### 06. Model discovery, aliases and pricing catalog

| Q | Question | Status | Implementation evidence / caveat | Source |
|---|---|---|---|---|
| Q33 | When should the model list update? | **Partial** | Live /models fetch on page load/Models tab/API listing, aliases stored in DB; no mapping migration or robust discovery validation. | `backend/src/models.rs:39-94; frontend/src/App.tsx` |
| Q34 | Should every listed model appear in Chat? | **Partial** | Chat filter exists; broader catalog has only manually assigned capability and no embeddings/image/audio routes. | `frontend/src/App.tsx; backend/src/models.rs` |
| Q35 | Can the live /models response be used directly as trustworthy billing metadata? | **Partial** | A manual provider_caps_verified flag gates inference, but cap and billing assertions are not independently verified. | `backend/src/models.rs:95-103; backend/src/billing.rs:62-91` |
| Q36 | How does the user see pricing? | **In source** | User-facing customer rates, model aliases, pricing versions; override API exists though UI editor lacks override input. | `backend/src/models.rs:104-127; frontend/src/App.tsx` |

### 07. Developer API behavior and privacy

| Q | Question | Status | Implementation evidence / caveat | Source |
|---|---|---|---|---|
| Q37 | Will Developer API calls remember previous messages? | **In source** | Stateless /v1/chat/completions request, with user/chat content saved only for website chat. | `backend/src/inference.rs:80-99; backend/migrations/0001_init.sql` |
| Q38 | What interface should developers use? | **Partial** | /v1/models, /v1/chat/completions, /v1/usage; basic SSE, parameters and tool calls. Full SDK compatibility and multimodal routes untested/missing. | `backend/src/main.rs:60-62; backend/src/inference.rs` |
| Q39 | Will 3apes execute function calls returned by a model? | **In source** | Passes through tools/tool_choice/tool-call delta JSON; does not execute them. | `backend/src/inference.rs:67-78,190-202` |
| Q40 | What data is retained for API calls? | **Partial** | No raw developer prompt/response persisted by code, but request metadata is indefinite; no 30-day purge or daily summaries. | `backend/migrations/0001_init.sql; docs/OPERATIONS.md` |
| Q41 | What happens if the provider returns 429, 5xx or incomplete SSE? | **Partial** | Streaming errors and reconciliation exist; upstream HTTP errors become generic 502; Retry-After and nuanced finish/error mapping missing. | `backend/src/inference.rs:126-145,222-232` |
| Q42 | Will 3apes throttle inference calls? | **Partial** | No general inference rate limiter (agreed); login/registration abuse protection absent. | `backend/src/auth.rs; backend/src/main.rs` |

### 08. Shared USD credits, admin grants and markup

| Q | Question | Status | Implementation evidence / caveat | Source |
|---|---|---|---|---|
| Q43 | What is the account billing model? | **In source** | One USD nanodollar wallet shared by Chat and Developer API. | `backend/migrations/0001_init.sql; backend/src/billing.rs` |
| Q44 | How do customers get credits initially? | **In source** | Admin-only credit grant UI/API, reason/actor/idempotency recorded. No online payment system (intentionally deferred). | `backend/src/billing.rs:47-64; frontend/src/App.tsx` |
| Q45 | Why USD value rather than raw token credits? | **In source** | USD fixed-precision customer billing rather than token-unit wallets. | `backend/src/core.rs:79-89` |
| Q46 | Point 1.10: Did we allow negative balances? | **In source** | Strict prepaid reservation, nonnegative CHECK constraints, conditional atomic UPDATE. SQLite invariant test passes. | `backend/src/billing.rs:63-92; tests/test_sqlite_invariants.py` |
| Q47 | Point 1.11: Does 3apes simply pass through Phala cost? | **In source** | Customer rate and provider cost kept separately, both snapshotted per request. | `backend/src/models.rs; backend/src/billing.rs:80-84` |
| Q48 | Point 1.15: How does 3apes calculate markup? | **In source** | Markup formula, fixed-price override accepted by backend, immutable price versions; admin UI lacks override controls. | `backend/src/models.rs:104-127` |
| Q49 | Point 1.19: How much money does each request reserve? | **Partial** | Reserves full configured input-token cap + requested output; no independently proven cap enforcement/token counting; may make models unusable. | `backend/src/billing.rs:62-91; backend/src/inference.rs:104-111` |
| Q50 | How are dollar amounts represented in SQLite? | **In source** | Integer nanodollars and i128 intermediate cost math with basic Rust unit test in source. | `backend/src/core.rs:79-98` |
| Q51 | What is the difference between balance and reserved funds? | **In source** | Balance/reserved/available invariant enforced in SQL and atomic reservation. | `backend/migrations/0001_init.sql; backend/src/billing.rs` |
| Q52 | What happens at final settlement? | **Partial** | Transactional one-time settlement uses provider-reported token usage; independent usage evidence and real runtime tests absent. | `backend/src/billing.rs:120-146; backend/src/inference.rs:135-146` |

### 09. Failures, crash recovery, idempotency and audit

| Q | Question | Status | Implementation evidence / caveat | Source |
|---|---|---|---|---|
| Q53 | How do we avoid double spending with many agents? | **In source** | Short SQL transaction and conditional reserve UPDATE; SQLite two-thread concurrency test passed. | `backend/src/billing.rs:71-92; tests/test_sqlite_invariants.py` |
| Q54 | Does exactly-once billing mean the provider cannot execute twice? | **Partial** | Ledger unique settlement reference and unique idempotency scope, but repeat client idempotency key yields conflict, not response replay. | `backend/src/billing.rs:80-86,120-146` |
| Q55 | What if a user disconnects before the provider returns usage? | **Partial** | Stream-close cancellation and needs_reconciliation hold exist; no provider usage lookup or audited resolution. | `backend/src/inference.rs:169-233; backend/src/billing.rs:148-186` |
| Q56 | What if the TDX VM restarts with requests in flight? | **Partial** | Startup recovery releases clearly undispatched holds and preserves dispatched holds; crash-window/hardware testing absent. | `backend/src/billing.rs:157-177` |
| Q57 | How do audit and financial corrections work? | **Partial** | Append-only grant/charge ledger; refund/correction and reconciliation-resolution workflows absent. | `backend/src/billing.rs; backend/migrations/0001_init.sql` |
| Q58 | Is preserving SQLite on a volume enough for production finance? | **Decision only** | Acknowledged no automatic external backup; no restore/DR exercise demonstrated. | `docs/OPERATIONS.md; deploy/compose.yaml` |

### 10. Releases, secrets, verification and launch readiness

| Q | Question | Status | Implementation evidence / caveat | Source |
|---|---|---|---|---|
| Q59 | Should GitHub Actions deploy automatically to the production TDX VM? | **Partial** | Build/test/push workflow exists and deployment is manual; workflow listens only to main pushes or manual dispatch, action pins/locks absent. | `.github/workflows/router-image.yml` |
| Q60 | What must be included in an approved release? | **Missing** | No signed release manifest, measured-image approval, quote binding or secret-release gate. | `docs/SECURITY_AND_ATTESTATION.md; deploy/compose.yaml` |
| Q61 | How are provider credentials stored and rotated? | **Missing** | Provider secret passed as env var; no verified sealed KMS, overlap rotation or emergency revoke. | `backend/src/core.rs:49-57; deploy/compose.yaml` |
| Q62 | Will there be a separate staging environment? | **Decision only** | Direct-production choice documented; no evidence that the next build passed production/hardware acceptance. | `docs/DEPLOYMENT.md` |
| Q63 | Which tests are mandatory? | **Partial** | Five Python SQLite invariant tests passed here; Rust/React build not verified; attestation, HPKE, billing E2E and hardware tests absent. | `tests/test_sqlite_invariants.py; backend/src/*; frontend/src/*` |
| Q64 | How should operational monitoring work without compromising privacy? | **Partial** | HTTP TraceLayer and high-level privacy logging policy, but no monitoring dashboards/alerts or 30-day retention enforcement. | `backend/src/main.rs:63; docs/OPERATIONS.md` |
| Q65 | Is the new code package already verified as a confidential production release? | **Decision only** | Correctly disclosed as NOT VERIFIED; production release/security acceptance has not occurred. | `backend/src/main.rs:39; docs/IMPLEMENTATION_STATUS.md` |

## Additional findings beyond the original Q&A

1. **New Phala ACI capability learned from manual PAP tests:** gateway Intel TDX verification and per-request Ed25519 receipt/upstream-session checks worked externally on the user’s Mac. None of this is called by `3apes-next` Rust. The agreed 24-hour provider check (Q29) was already mandatory; per-request receipts would strengthen it.
2. **Provider verification claims are narrower than full model integrity:** PAP upstream output described `tee_attested` and `gpu_attested`, but `serving_software_known_good` and `model_weights_provenance` were `unknown`. Production marketing must reflect those limits.
3. **Pricing safety limitation:** `provider_caps_verified` is an administrator-controlled boolean, not independent proof of token cap enforcement. The current reservation holds an entire input-token cap, not a tight tokenizer-derived estimate. Customer debit math exists, but actual provider receipts/usage aren’t validated.
4. **Model naming limitation:** provider IDs are hidden from the public *identifier* but can appear as initial `display_name` values. A provider ID change generates a new alias; mappings need a deliberate migration process.
5. **Developer API interoperability limitation:** request errors lose upstream status and `Retry-After`; replay-safe idempotency responses and broader SDK compliance remain missing. Only text chat is routed.
6. **Financial operations limitation:** no audited refund/correction or provider invoice reconciliation, no 30-day metadata job/daily aggregates, and no defined recovery solution for a lost/corrupt SQLite wallet ledger.
7. **Release pipeline limitation:** GitHub Actions listens to `main` pushes by default, whereas the discussed development work was intended for a `next` branch. Workflow has no pull_request trigger and no lockfiles/action digest pins.

## Release blockers — recommended work order

**P0: Security trust chain**
- Build the router quote/nonce/measurement verifier, offline-signed manifests, browser HPKE/PoP and authenticated streaming. Require fail-closed routing; run negative and TDX hardware tests.
- Integrate gateway TDX verification and downstream LLM attestation (initial/24-hour) in Rust; add per-request ACI receipt and upstream-session verification where supported; enforce approved custody/identity policy, actual TLS/connection binding and freshness.
- Use attestation-gated KMS/secret release with rotation and emergency revocation. Do not call `INFERENCE_ENABLED=true` a security mechanism.

**P0: Money correctness**
- Prove provider token ceilings and maximum-cost contracts before dispatch; verify metering and signed usage evidence when supported.
- Implement safe reconciliation/compensating refunds with operator audit and invoice reconciliation; test concurrent spending and crash windows against the actual Rust HTTP handlers.
- Decide and exercise encrypted wallet/ledger backup and recovery before accepting real prepaid customer money.

**P1: Engineering and product completion**
- Run `cargo fmt --check`, `cargo check`, `cargo test`, Clippy, Rust integration tests, and `npm run build` with lockfiles in CI; add negative auth and streaming/tool-call tests.
- Harden login abuse protection, secure session handling and failure-mode propagation, 30-day request metadata retention/daily aggregates, monitoring and alerts.
- Finish catalog capabilities, alias-change policy, per-model pricing override UI, and non-chat endpoints only when product scope demands them.
- Publish immutable digest only after all checks; offline signer authorizes measured release and manual Phala TDX deployment.

## Evidence boundary

This audit is a **static source review** of the supplied ZIP plus the available Python/SQLite tests. It does not establish what code has been merged into the user’s actual GitHub repository, what is currently running in Phala, or that the Rust code compiles. The manual PAP verification is real evidence of Phala’s external interface but is not proof of integration with 3apes.
