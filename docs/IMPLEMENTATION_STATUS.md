# Source Implementation Status — Read Before Deployment

**Evidence standard:** "In source" does not mean "compiled, tested, proven correct or deployed". A Rust compiler and package registries were not accessible in the generator runtime, so the included Rust/React code has **not** passed `cargo check`/`npm build` here. Python SQLite invariant tests are included and runnable locally.

| Decision / feature | Source implementation | Additional work required |
|---|---|---|
| Rust/Axum server, SQLite + migrations | **In source** | Build test, migration review; don't overwrite existing DB |
| Website account, password hashes, sessions | **In source** | Login abuse protection, session renewal, secure PoP design |
| Multiple hashed/revocable API keys with expiry | **In source** | Scopes/usage policy and richer key administration |
| Strict key/session role isolation and admin role | **In source** | Authorization integration tests |
| One USD credit balance per user | **In source** | Financial audit, backups/loss recovery policy |
| Admin manual credit grants with idempotency | **In source** | Operational approvals, audit logs/anti-abuse |
| Immutable price versions, markup + fixed override | **In source** | Automatic Phala price-change sync, provider price verification, UI override editing |
| Stable aliased provider model IDs | **In source** | Alias transfer policy/advanced capability descriptors |
| Live catalog fetch on selector/call | **In source** | Provider API shape validation, caching behavior under load |
| Prepaid reservations and conditional wallet UPDATE | **In source** | Concurrency/load tests, verified cost ceilings |
| Usage-based settlement + separate provider cost | **In source** | Real provider usage support verification, invoice reconciliation |
| Crash recovery for undispatched requests | **In source** | Prove crash-window semantics against hardware/provider |
| Dispatched/unknown usage reconciliation state | **In source** | Provider usage lookup + audited admin resolution procedure |
| Website Chat SSE, partial persistence | **In source** | SSE parser robustness and terminal semantics tests |
| Stateless text Developer API with tool schemas | **In source** | OpenAI SDK compatibility and adversarial tool-call tests |
| Developer API audio/image/embeddings endpoints | **Not implemented** | Provider adapters, typed accounting, integration tests |
| 30-day request metadata and long-term daily aggregates | **Policy documented only** | Scheduled aggregation & retention jobs |
| Browser-signed manifest verification + DCAP quote | **Not implemented** | Trusted code, Intel collateral/TCB validation, browser verifier |
| HPKE encryption + directional sequence/counter frames | **Not implemented** | Audited crypto implementation and browser/backend integration |
| 24h PoP session, per-tab encryption, resume | **Not implemented** | Secure cookie/session key management and negative tests |
| Phala downstream TEE attestation every 24h | **Not implemented** | Independent verifier and fail-closed routing |
| Phala secret release KMS/sealing/rotation | **Not implemented** | Trusted KMS integration, verified workload identity |
| Offline signed release manifest + emergency revocation | **Protocol documented only** | Signing/verifier implementation and release ops |
| Production privacy-safe monitoring and alerts | **Partial code, policy only** | Dashboards/alerts and logging audit |
| GitHub workflow, container, Phala/Cloudflare config | **In source** | Immutable action pins, lock files, full tests, deployment validation |

## Explicit release blockers

1. Rust and frontend code must compile, pass CI, and pass integration/concurrency security tests. Generated source has not been run end-to-end.
2. Browser cryptography and TDX attestation, signed release manifests and downstream verification must be implemented and tested to make 3apes's confidential claim true.
3. Strict prepaid bounds require a validated provider model ceiling and metering behavior. Admin flag `provider_caps_verified=1` is only a manual assertion, not proof.
4. Provider usage reconciliation, charged-run failure handling, customer refunds and long-term accounting evidence need an approved process before commercial credits are sold.
5. Secure session PoP and secret management, login throttling, and revocation operational controls must be hardened.
6. Multimodal endpoint support and retention jobs are outstanding if the product promises those functions.

The initial application can run as a **non-sensitive controlled integration sandbox**, with the known risks disclosed. Do not interpret `INFERENCE_ENABLED=true` as proof of confidentiality or billing safety.
