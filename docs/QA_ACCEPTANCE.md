# Q&A acceptance matrix — 65 review checkpoints

Updated with V3 catalog and deployment changes; production acceptance still outstanding. Working mapping to the November 26 architecture agreement (topic summaries, not verbatim questions). Each row identifies candidate code and remaining evidence. No row is a production certification. See IMPLEMENTATION_STATUS.md for the binding release blockers.

| Checkpoint | Requirement | Source candidate | Acceptance still required |
|---|---|---|---|
| Q01 | Rust/Axum TDX router and React | main.rs; App.tsx | Hardware deployment |
| Q02 | Website and stateless developer API | chat.rs; inference.rs | HTTP and privacy integration |
| Q03 | No orchestration/tools execution | inference.rs | Tool-call compatibility tests |
| Q04 | Stable model aliases | models.rs | Catalog/alias review |
| Q05 | Agreed navigation and admin role | App.tsx; auth.rs | Browser UI/authorization tests |
| Q06 | Cloudflare Pages frontend | frontend; README | Actual build and domain configuration |
| Q07 | Single Phala TDX VM | compose.existing-cvm.yaml; preflight script | Existing CVM inventory and measurements pending |
| Q08 | SQLite WAL / SQLx migrations | main.rs; migrations | Runtime build and restart test |
| Q09 | Persistent volume not backup | deploy; BILLING.md | Sealed-volume provisioning; loss risk accepted |
| Q10 | Additive migration / rollback | 0002 migration; test_v2.py | Migration test passed; Rust rollback not run |
| Q11 | Email/password registration | auth.rs | Runtime test |
| Q12 | Argon2 salted hash | auth.rs | Runtime and parameter review |
| Q13 | Website/API permission separation | auth.rs; public_router | Negative HTTP tests |
| Q14 | Multiple hashed API keys | auth.rs | Expiry/revoke integration |
| Q15 | Admin credit role | auth.rs; billing.rs | RBAC tests |
| Q16 | Manual grants | billing.rs | Idempotency integration |
| Q17 | Login abuse; no MFA | auth.rs; auth_windows | Persistent throttle test passed; abuse review |
| Q18 | Independent browser quote verification | attestation.ts | Real quote, library, collateral and negative tests |
| Q19 | Offline signed release manifest | security.rs; manifest.py | Real approved measurements/signing |
| Q20 | Fresh report-data binding | security.rs; attestation.ts | Real TDX and cross-language binding tests |
| Q21 | HPKE suite | security.rs; secure.ts | Full RFC 9180 interoperability and review |
| Q22 | Separate response key / authenticated frames | security.rs; secure.ts | Frame format test passed; full integration needed |
| Q23 | Sequence/replay/terminal checks | security.rs; secure.ts | Adversarial HTTP/browser tests |
| Q24 | Per-tab independent channels | secure.ts | Multi-tab browser tests |
| Q25 | PoP cookie session | auth.rs; secure.ts | Refresh, cookie theft and PoP tests |
| Q26 | 24h expiry, restart, fail closed | security.rs; auth.rs | Expiry/revocation/restart acceptance |
| Q27 | Cloudflare JS trust limitation | SECURITY.md | Independent frontend delivery review |
| Q28 | Downstream independent verification | provider.rs | Provider-specific attestation evidence unresolved |
| Q29 | 24h gateway recheck | provider.rs | Real PAP version and upstream verification |
| Q30 | Flags insufficient | provider.rs; signed policy | Real evidence, not metadata |
| Q31 | No execution timeout/retry | inference.rs; provider.rs | Test actual PAP behavior |
| Q32 | Cancellation / partial chat / holds | inference.rs; billing.rs | Real disconnect and crash tests |
| Q33 | Live discovery | catalog.rs; provider.rs; 0003 | SQL snapshot tests passed; real catalog schema/runtime tests pending |
| Q34 | Stable IDs | catalog.rs; models.rs | Stable alias SQL test passed; actual registry compatibility pending |
| Q35 | Capability filtering | catalog.rs; signed policy v2 | Explicit chat approval and catalog-only states; actual capability contract pending |
| Q36 | Versioned customer prices | catalog.rs; billing.rs; models.rs | Atomic insert-only activation, metadata drift block; actual rate verification pending |
| Q37 | OpenAI-compatible chat and models | inference.rs; models.rs | Client SDK and real provider tests |
| Q38 | Streaming/nonstreaming | inference.rs | Live SSE and JSON tests |
| Q39 | Params and tool-call deltas | inference.rs | Provider support/shape validation |
| Q40 | Stateless API, no raw persistence | inference.rs | Privacy integration and logs audit |
| Q41 | Metadata retention / daily aggregates | billing.rs | Retention and recovery tests |
| Q42 | Error/Retry-After; no general rate limit | inference.rs | Live error tests |
| Q43 | One USD wallet per user | billing.rs; migrations | SQLite invariant tested; HTTP test pending |
| Q44 | Audited manual grants | billing.rs | Duplicate ledger reference test passed |
| Q45 | Strict prepaid atomic hold | billing.rs | SQLite concurrency test passed; runtime test pending |
| Q46 | Enforceable dynamic budget | billing.rs; provider.rs | Real metering ceiling contract unresolved |
| Q47 | Price provider+markup or override | models.rs | Live pricing contract |
| Q48 | Immutable price snapshots | billing.rs; migrations | SQLite immutability test passed |
| Q49 | Fixed-point nanodollars | billing.rs | Rust cost tests pending |
| Q50 | Balance and reserved invariants | migrations; billing.rs | SQLite concurrency/constraints passed |
| Q51 | Verified usage settlement | inference.rs; billing.rs | Receipt and billed usage authenticity unresolved |
| Q52 | Single atomic ledger settlement | billing.rs | Rust transaction/concurrency test pending |
| Q53 | Concurrent reservations | billing.rs; test_schema.py | SQL contention test passed; HTTP pending |
| Q54 | Idempotency not duplicate upstream guarantee | billing.rs | Live ambiguity tests |
| Q55 | Disconnect holds unknown usage | inference.rs; billing.rs | Provider cancellation evidence |
| Q56 | Restart recovery | billing.rs | Runtime crash/recovery tests |
| Q57 | Compensating corrections/refunds | billing.rs; migrations | Immutable evidence tested; HTTP pending |
| Q58 | No automatic external backup | BILLING.md | Accepted risk; review sealed volume |
| Q59 | Manual immutable release | deploy; CI | Actual digest pin/release approval |
| Q60 | Signed manifest/measurements | security.rs; manifest.py | Actual measurements and trusted approval |
| Q61 | Attestation-gated secrets/rotation | read_secret; compose; provider.rs | Guest KMS/secret release not implemented; rotation test |
| Q62 | No permanent staging; hardware tests | RELEASE_CHECKLIST.md | Actual CVM acceptance |
| Q63 | Safe monitoring counters | billing.rs admin health | External alerts and ops incomplete |
| Q64 | Real provider/crypto/billing tests | scripts; Rust test modules | Only listed independent tests run; full suite outstanding |
| Q65 | No unverified production claims | main.rs; status; docs | Production hard gate remains |
