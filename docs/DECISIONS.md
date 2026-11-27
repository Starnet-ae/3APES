# Accepted 3apes Architecture Decisions

This is the record of our architecture decisions through Point 1.19 and subsequent Rust review. It is not a claim of implementation.

| Area | Decision |
|---|---|
| Accounts | Email/password account owns one wallet; multiple Developer API keys |
| Billing | Manually granted USD-denominated credits until online payments; Chat and API debit same balance |
| Spending | Point 1.10: **A**, strict prepaid, atomic reservations, no overspending |
| Pricing | Point 1.11: configurable customer price per model, track Phala cost separately, immutable snapshot per request |
| Pricing strategy | Point 1.15: Phala cost + per-model markup, optional fixed-price override, every change versioned |
| Reservation | Point 1.19: **A**, dynamic per-request budget, enforceable spending bound and concurrent usage, no arbitrary inference timeout |
| Database | SQLite in single TDX VM on persistent volume, forward-compatible migrations; no external automated backups was accepted risk |
| Website auth | Website-only session credentials and PoP cookie/resume once confidential-browser design implemented |
| Developer API auth | Key-only inference/model/usage routes; API keys can't manipulate account, chat history or other keys |
| Admin | Initial single admin, stored role, backend role enforcement; admin manually grants credits and configures prices/models |
| Developer API | Stateless request context, OpenAI-style text/tool calling/streaming, no agent/tool/MCP execution in 3apes |
| Models | Stable 3apes aliases, hide provider IDs in public interfaces, live catalog on demand, full capability catalog, chat selector only chat models |
| Privacy | Browser-to-TDX app-layer HPKE encryption above TLS, client-side quote verification against signed approved manifest; PoP session maximum 24h |
| Provider | Phala confidential inference, independently recheck environment each 24h; no heartbeat, avoid implying per-request quote; no retries and best-effort cancel |
| Telemetry | No API prompt/response storage, per-request metadata 30d, daily summaries longer term; privacy-safe logs |
| Release | Direct production after extensive automated/hardware testing; manually selected digest, offline signed manifest, post-deploy quote verify; CI has no deploy secrets |
| Secrets | Phala verified sealed/KMS release, overlapping rotation, emergency revoke |
| Browser | React on Cloudflare Pages at `3apes.ai`; Rust API at `api.3apes.ai`; single Phala TDX router + SQLite |
| Data recovery | Chat partial message persists and marked incomplete; interrupted requests billed only from provider usage, else reconciliation |

## Design caveat not yet resolved by this repository

The initial selected *dynamic* reservation algorithm needs a proven upper bound before dispatch. Until a conservative tokenizer estimate can be formally justified for each provider/model, the implementation reserves the model's **entire verified input-cap cost** plus requested max output cost. This is still request-dependent but may be prohibitively large. It is an engineering compromise, not a change to the agreement. A formally justified tighter bound is future work.
