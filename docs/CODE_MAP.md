# 3apes V3 — code review map

This map follows the five review layers agreed for 3apes. The refactor is a candidate on top of the user's December 14 source archive; it preserves the four existing SQL migrations, pinned dependencies and release gate. It does not create a new deployment or introduce a new billing protocol.

## 1. Rust backend: domain and runtime

| File | Responsibility | Start reading here |
| --- | --- | --- |
| `main.rs` | Composition root, mode checks, DB lock, dependency initialization and HTTP server | `main` |
| `app.rs` | Shared `App` state (pool, HTTP client, `Arc<Config>`, optional security/provider) | `App`, `Config` |
| `config.rs` | Environment values and secret-file loading | `envval`, `flag`, `read_secret` |
| `error.rs` | Stable HTTP error envelope; no raw SQL error details sent to clients | `Error`, `IntoResponse` |
| `auth.rs` | Argon2 authentication, web/API credential separation, admin authorization, password reset, key lifecycle | `web`, `api`, `bootstrap` |
| `chat.rs` | Account-scoped chat CRUD and history | `list`, `create`, `messages` |
| `models.rs`, `catalog.rs` | Model aliases, immutable pricing revisions, discovered versus approved models | `selected`, `refresh`, `require`, `activate` |
| `billing.rs` | Reservation, dispatch, settlement, recovery, corrections, reconciliation and admin actions | `cost`, `reserve`, `settle`, `recover` |
| `inference.rs` | Request validation, identity, reservations, mock or PAP execution, streaming | `chat_send`, `developer`, `playground`, `start` |
| `security.rs` | Attestation challenge, HPKE tunnel, PoP and authenticated frames | `public_router`, `attest`, `tunnel` |
| `provider.rs` | Signed provider policy, PAP transport, evidence and receipt checks | `Provider::load`, `ready` |
| `util.rs` | IDs and Unix timestamps | `id`, `now` |

Rust learning sequence: start with `main` and `App`, trace `State<App>` and `Result<T>`, then follow `chat::list` (simple query), `auth::web` (credential type), `billing::reserve` (transaction), `inference::chat_send` (async stream) and `security::tunnel` (cryptographic boundary). `Arc` shares configuration and optional services, while the SQLx pool manages connections. `async` does not imply a new operating-system thread for every request.

## 2. Backend → database integration

`database.rs` is the connection and migration layer: SQLite WAL, foreign keys, busy timeout, pool of up to eight connections, embedded SQLx migrations. `main` holds an exclusive process lock on the database path. SQL statements remain with their business transaction owners, intentionally: moving an isolated query out of a wallet transaction is not a cosmetic change.

- `auth.rs` and `chat.rs`: bound parameters and account ownership.
- `billing.rs`: atomic reserve / charge / release, immutable ledger, recovery, adjustments. No provider I/O while a write transaction is open.
- `billing/reporting.rs`: read-only usage reporting, a single read transaction for balance and reports; Developer API scope is the exact key. `exec_json` is also used by reconciliation.
- `models.rs` and `catalog.rs`: registry, pricing and discovery transactions.

Follow `reserve` → `dispatch` → `settle` or `uncertain` / `release`. Available funds = balance − reserved. Money is stored as integer nanodollars (1 USD = 1,000,000,000 units), not binary floating point in SQLite. The request's price revision is frozen. Idempotency prevents duplicate financial settlement for a given operation, not guaranteed exactly-once provider execution. A missing usage report is not a zero-cost result.

## 3. Backend → frontend integration

`routes.rs` is the route contract. `frontend/src/api.ts` handles JSON requests, development memory-only sessions and SSE parsing. `secure.ts` and `attestation.ts` implement candidate secure browser transport and quote validation. Secure hardware-test mode exposes only the limited public router in `security.rs`, invoking application routes in-process. Do not route around the tunnel or expose the inner application publicly.

| Client operation | HTTP route | Backend owner |
| --- | --- | --- |
| Sign in / session / sign out | POST `/api/login`, GET `/api/session`, POST `/api/logout` | auth |
| Website chat | GET/POST `/api/chats`, PATCH/DELETE `/api/chats/{id}`, GET/POST `/api/chats/{id}/messages` | chat, inference |
| Catalog | GET `/api/models` and GET `/v1/models` | models, catalog |
| Developer credential management | GET/POST `/api/keys`, DELETE `/api/keys/{id}` | auth (website only) |
| Playground | POST `/api/playground` | inference (website identity) |
| External Developer API | POST `/v1/chat/completions` | inference (API identity) |
| Usage | GET `/api/usage`, GET `/v1/usage` | billing/reporting |
| Admin | `/api/admin/*` | billing, models, catalog (backend-enforced admin) |

Development data is synthetic and loopback-only. Live provider and hardware security modes require separate acceptance. Website and API keys do not share permissions; they share the owning account's wallet.

## 4. Database

Migrations are historical records: do not reformat or edit them after deployment, because SQLx tracks migration checksums. Use a new additive migration for any future schema change.

| Migration | Purpose |
| --- | --- |
| 0001 | Users, wallets, sessions, API keys, chats/messages, models/prices, executions, ledger, daily usage, idempotency tombstones |
| 0002 | PoP metadata, auth windows, adjustments, metering incidents and durable receipt claims |
| 0003 | Observed provider catalog and refresh state |
| 0004 | Immutable source attribution and long-lived source/key daily aggregates |

Relationships: one user owns one wallet, many sessions/keys/chats/executions and ledger records. A chat owns its messages; deleting it clears the execution's chat reference but not the execution's source or daily usage. An execution references an immutable price revision. A provider-catalog row is not authorization to invoke a model. Older unattributable consumption is retained as `unknown`, never guessed. `daily_usage_attribution` is updated by the settlement trigger in migration 0004 and survives request pruning. API key secrets are hashed, not stored as raw bearer tokens.

## 5. React frontend

```
src/
  App.tsx                 # page composition and error notice
  main.tsx                # React entrypoint
  types.ts                # shared user, model, chat and message types
  hooks/useWorkspace.ts   # account, chat/model state, streaming, navigation actions
  components/             # Sidebar, Header, Button, Table
  pages/                  # Auth, Chat, Models, Keys, Playground, Usage, Docs, Settings, Admin
    admin/                # accounting controls and catalog administration
  api.ts                  # HTTP/SSE transport
  secure.ts               # HPKE, PoP, secure response frames
  attestation.ts          # release/evidence verification
  styles.css              # existing shared visual design
```

Follow one chat message: `Chat.tsx` calls `useWorkspace.send`, then `api.stream`, then `inference::chat_send`, `billing::reserve`, mock/PAP dispatch, settlement, SSE parsing and UI state refresh. The hook owns refs for abort, selected chat and auth generation. `Sidebar` uses named actions, not direct authentication or database state mutations. `Usage.tsx` reads the API's durable aggregates and filters them locally; it does not calculate the bill or change the ledger.

## Review boundaries

This is structural separation rather than a rewrite of tested domain functions. The crypto files, existing SQL and dependency lockfiles are unchanged. The remaining `elliptic`/`vm` warnings and real quote verification require evidence on the actual browser and Phala CVM. No production confidentiality or metering claim is implied by this refactor. See `LOCAL_REGRESSION.md` for retest steps.
