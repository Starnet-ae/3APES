# HTTP API Contract — 3apes Next

**Base development URL:** `http://localhost:8080`. Production target `https://api.3apes.ai`. Not all endpoints in the final architecture are implemented; see status matrix.

## Authentication

### Website session routes (`ss_` only)

| Method and path | Body / result | Notes |
|---|---|---|
| `POST /api/auth/register` | `{ "email", "password" }` | If `SIGNUP_ENABLED=true`, Argon2 password >=12 characters, creates zero-credit wallet |
| `POST /api/auth/login` | `{ "email", "password" }` -> `{ "token", "email", "role" }` | Returns a 12-hour demo bearer token |
| `GET /api/auth/me` | auth header -> user info | Website session only |
| `POST /api/auth/logout` | deletes current session | |
| `GET /api/wallet` | `{ balance_units, reserved_units, available_units }` | One shared USD-denominated wallet |
| `GET /api/ledger` | up to 200 immutable entries | Financial history |
| `GET /api/usage` | last 100 inference request metadata records | Chat + API |
| `GET /api/keys` | hashed-key metadata | No full key displayed |
| `POST /api/keys` | `{label,expires_at?}` -> `{id,key}` | Secret displayed exactly once |
| `DELETE /api/keys/{id}` | revoke | Immediate auth rejection for new requests |
| `GET /api/chats` | list | Own chats |
| `POST /api/chats` | `{title?}` -> chat | Own chats |
| `GET /api/chats/{id}` | messages | Own chats |
| `DELETE /api/chats/{id}` | delete | Own chats; financial entries retained |
| `POST /api/chats/{id}/messages` | `{content,model,max_tokens?}` | SSE events `token`, `done`, `error` |
| `GET /api/models` | public aliases, display names, customer pricing | Fetches provider catalog on open; may fail if unavailable |
| `GET /api/security/status` | trust status | Never returns unearned `verified=true` |

Use `Authorization: Bearer ss_...` for website endpoints. The current frontend keeps this bearer token in `sessionStorage`. The agreed future production design replaces this with an attested PoP security session and encrypted frames.

### Developer API (`3a_` only)

| Method and path | Purpose |
|---|---|
| `GET /v1/models` | OpenAI-style models list with stable public aliases |
| `POST /v1/chat/completions` | Text chat inference, stream/non-stream, passthrough tool-call schemas |
| `GET /v1/usage` | Request metadata belonging to this API key |

Developer keys cannot access `/api/auth/me`, `/api/keys`, `/api/wallet`, `/api/chats`, or `/api/admin/*`. Supply `Authorization: Bearer 3a_...`. Multiple keys share the same user's wallet. Keys are randomly generated, stored as SHA-256 hashes of high-entropy secrets, optionally expire, and can be revoked.

**Example:**

```bash
curl https://api.3apes.ai/v1/chat/completions \
  -H 'Authorization: Bearer 3a_REPLACE_ME' \
  -H 'Content-Type: application/json' \
  -H 'Idempotency-Key: client-operation-unique-00001' \
  -d '{"model":"3apes/m-REAL_ALIAS_FROM_MODELS","messages":[{"role":"user","content":"Hello"}],"max_tokens":256,"stream":false}'
```

Response is a provider-compatible completion JSON when `stream:false`. For `stream:true`, provider JSON SSE chunks and tool-call deltas are forwarded; the final `[DONE]` is only emitted after billing settlement. Unexpected provider streaming format, missing terminal usage, or a dropped connection can produce `event: error` and leave credits reserved for reconciliation.

### Supported generation parameters

- `model`: required public `3apes/...` identifier, must be an enabled/available/priced chat model.
- `messages`: required array of text chat, system, developer, assistant or tool messages. Tool-call structures may be included; 3apes does not execute them.
- `stream`: optional boolean, defaults false for Developer API (true for website Chat).
- `max_tokens` or `max_completion_tokens`: optional positive integer, capped by configured verified provider model cap. If both are supplied, `max_tokens` currently takes precedence.
- `temperature`, `top_p`, `tools`, `tool_choice`, `response_format`: passed to the provider when supplied; unsupported provider combinations return provider errors. Text-only content in current implementation. No audio/image multipart content.

Provider-specific retry policies, `Retry-After` propagation, detailed error mapping and full multimodal endpoints are still required for production compatibility. No 3apes-added inference-level rate limit or total execution timeout. Network connection establishment still has a timeout.

## Admin (`ss_` session + SQLite `admin` role)

| Method and path | Body | Role |
|---|---|---|
| `GET /api/admin/users` | list accounts and balances | admin |
| `POST /api/admin/credits/grant` | `{user_id,amount_units,reason,idempotency_key}` | admin |
| `GET /api/admin/models` | provider and public metadata | admin |
| `POST /api/admin/models/refresh` | `{}` | admin |
| `PUT /api/admin/models/{id}` | `{display_name,capability,enabled,max_input_tokens,max_output_tokens,provider_caps_verified}` | admin |
| `POST /api/admin/models/{id}/price` | `{provider_input_rate,provider_output_rate,markup_bps,customer_input_override?,customer_output_override?}` | admin |
| `GET /api/admin/reconciliation` | unresolved reservations | admin |

All money inputs are **integer nanodollars** in JSON. `1 USD = 1_000_000_000 units`. Prices are **nanodollars per million tokens**. `markup_bps=2000` means 20% markup. Set *both* override fields to explicit rates to override provider-plus-markup pricing. Each pricing update creates a new immutable version.

## Error contract

Most failed non-streaming calls return e.g.:

```json
{"error":{"code":"insufficient_credits","message":"Insufficient available credit"}}
```

Common status codes: 400 invalid request, 401 missing/wrong credential kind, 402 insufficient credits, 403 insufficient role, 404 not found, 409 duplicate idempotency key/settlement conflict, 500 database failure, 502 provider failure, 503 disabled/uncertain provider or pricing. Streaming errors use SSE because status cannot be changed after stream starts.

`/api/security/status` is unauthenticated for transparency. `/healthz` reports process availability only; it is **not** a TDX quote, provider billing readiness check, or proof of confidentiality.

## Not implemented yet

`/v1/embeddings`, `/v1/images/*`, `/v1/audio/*`, a secure browser HPKE protocol, a request cancellation/status lookup API for developers, a replayable idempotency response store, per-key arbitrary scopes beyond inference/usage/models, provider-cost invoice reconciliation, external payments, and a production attestation endpoint. These must not be described as existing routes.
