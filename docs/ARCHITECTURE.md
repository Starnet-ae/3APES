# 3apes Next: Agreed Architecture

This document is the architecture contract; [`IMPLEMENTATION_STATUS.md`](IMPLEMENTATION_STATUS.md) distinguishes implemented code from planned components.

## Product

3apes is a **confidential inference router and chat service**. There are two separate ways to use one funded customer account:

1. **Website Chat** at `https://3apes.ai`: email/password account, chats stored in SQLite, model selector and streaming UI.
2. **Stateless Developer API** at `https://api.3apes.ai/v1`: multiple revocable API keys, OpenAI-compatible request formats where supported, all conversation context supplied by the caller, no 3apes-hosted agents/tools/MCP execution. Developer agents own tool execution and orchestration.

Both debit the **same prepaid USD balance**. Until payments work, only a backend-authorized administrator grants credits. The admin is an explicit SQLite role, initially one bootstrapped account; every admin operation is authorized in Rust, not merely hidden in the UI.

## Deployment topology

```text
Browser -- HTTPS --> Cloudflare Pages: React UI (3apes.ai)
   |                           |
   +-- [PLANNED: locally verified TDX quote, signed manifest, PoP + HPKE] --+
   |                                                                       |
   +--- encrypted app frames over HTTPS --------> Phala TDX CVM: Rust/Axum API
                                                    |          |         |
                                             SQLite volume  billing   auth/keys
                                                    |
                                           Phala Confidential AI LLM
                                            [PLANNED: attestation check
                                             every 24h, no heartbeat]

Developer agent -- HTTPS + API key --> /v1/* API (no browser-quote UX initially)
```

Initial production target: **one Phala TDX VM with Rust router and SQLite on persistent volume**, one Cloudflare Pages frontend at `3apes.ai`; API at `api.3apes.ai`. No PostgreSQL, no independent database service, no second router replica writing its own separate SQLite copy. Initial VM sizing discussed: **8 vCPU, 16 GB RAM, 20 GB storage** (capacity planning depends on actual traffic). External Phala provider uses its separate confidential inference environment.

## Backend decomposition

- **`core.rs`**: configuration, API error responses, IDs and fixed-point accounting helpers.
- **`auth.rs`**: salted Argon2 passwords, website sessions `ss_`, SHA-256 hashed high-entropy Developer API secrets `3a_`, expiry/revocation, backend admin role. Separate credential acceptors avoid privilege escalation.
- **`models.rs`**: query Phala `/models` on demand, stable public `3apes/m-...` alias registry persisted in SQLite, availability, verified token caps, pricing versions, admin override. Do not expose Phala model IDs to normal users.
- **`billing.rs`**: one wallet/user; available = balance - reserved; admin grant ledger; one reservation/execution; provider-reported usage; immutable snapshot and exactly-once settled charge; startup recovery.
- **`inference.rs`**: text Chat and stateless API invocation, SSE parsing and optional tool-call passthrough; does not execute tools; inference execution owns billing lifecycle independent of response delivery task.

The uploaded October 2026 `main.rs` scaffold is not assumed to be the latest live GitHub version. This repository uses a new layout rather than overwriting those uncertain files.

## Model lifecycle

- Stable public aliases and clean display names, even when provider names change. An alias is associated with a *provider ID* and must be deliberately remapped/versioned rather than exposing an upstream change as an apparently identical model.
- Fetch current Phala model list **when the selector or catalog is opened**, not on a permanent polling heartbeat. Provider capabilities, verified max input/output limits and rates must be supplied/validated separately; mere `/models` discovery is not trustworthy billing metadata.
- Normal Chat selector contains chat-compatible models. Full model catalog should show capability metadata and pricing for chat, embeddings, image and audio when supported by Phala. Only chat endpoints are currently coded.
- Prices are provider cost + per-model configurable basis-point markup or admin fixed-price override; versions immutable and per-request rates snapped at authorization.

## Website navigation

`Chat | Models | API keys | Playground | Usage | Docs | Settings` plus `Admin` for administrators. Playground uses in-memory context only, simulates or displays tool calls but never executes them. The model selector and catalog fetch live provider discovery on open. The frontend must never contain Phala provider credentials.

## Developer API scope

API keys may call inference, discover models, and inspect their own usage. They **cannot** create/revoke keys, modify wallet, read Chat history, modify settings or grant credits. Keys support optional expiry and immediate revocation. Keys are shown once on creation and hashed at rest. Usage attributes user, key, model, request status, provider cost and customer charge. **No raw Developer API prompt/answer in backend database or operational logs**. Per-request metadata retained 30 days, aggregated daily metrics long term (retention jobs are not yet implemented).

OpenAI-style `/v1/chat/completions`: support non-stream/stream, tool schema and `tool_calls` deltas, finish reasons, generation parameters, meaningful upstream errors, `Retry-After`, token usage when provider supplies it. No 3apes-level inference rate limits or arbitrary execution timeouts. Best-effort cancellation on client disconnect; no automatic provider retries. Preserve incomplete Chat replies, mark incomplete terminal state, exclude partial/untrusted turns from future model context until explicit treatment.

## Database and disaster boundaries

SQLite within TDX with a persistent Docker volume; use WAL and SQLx migrations. Forward-compatible schema migrations should allow binary rollback without dropping columns. A deliberate earlier decision was **no external automated SQLite backup**; this risks losing credits, chats and accounting data if the volume dies. It does not remove the need to test backup/recovery procedures or maintain independent audit evidence if payment operations are introduced. Do not promise recoverability with only volume persistence.

## Delivery/release

GitHub Actions runs checks/build and publishes immutable-image candidate. **Manual digest-pinned Phala deployment**, no production deploy credentials in CI; offline manifest signing and post-release verified quote must precede privacy claims. Direct production after complete tests was chosen, but no staging is not a waiver of hardware integration, user-account, billing, cryptographic, recovery and authorization tests.
