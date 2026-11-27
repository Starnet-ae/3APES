# Wallet, Prepaid Reservations and Model Pricing

## Final agreed commercial rules

- One account created with email/password; website Chat and API-key inference draw from **one shared USD wallet**.
- For initial launch, payment gateway is **not operational**: an admin grants credit manually through the admin dashboard. Every grant records admin ID, target ID, timestamp, reason, idempotency key, amount and immutable ledger record.
- **Strict prepaid (Option A):** no negative balances. Each request reserves a model-specific maximum charge before contact with Phala. Concurrent requests cannot spend the same balance.
- **Dynamic reservation (Option A):** maximum requested output tokens + model/price-specific maximum input exposure; enforce provider-side token budget and reject unbounded models. Avoid arbitrary inference timeouts. The current conservative implementation uses the **entire configured maximum input-token capacity** for each request; it is safe only if the provider actually enforces those verified caps, and can over-reserve heavily.
- **Customer pricing:** provider cost + configurable per-model markup in basis points, with optional fixed-price override. Snapshot provider cost rates and customer rates at request start. Later price changes have no effect on already reserved requests.
- **Provider-reported usage** supplies billed input/output token counts. Do not invent token estimates as charges. Unsupported accounting units such as images/audio must have separately verified cost bounds and settlement adapters before enabling.

## Money representation

Every monetary value uses integer **nanodollars** (`1 USD = 1,000,000,000 units`). Avoid `f64` in database or signed financial math. Rates are integer nanodollars per **one million tokens**. Round each category charge upward to the nearest nanodollar:

`ceil(input_tokens * input_rate / 1,000,000) + ceil(output_tokens * output_rate / 1,000,000)`.

Example provider price $0.50 / 1M input tokens = `500000000` nanodollar rate; at a 20% markup the 3apes customer price is $0.60 / 1M = `600000000` rate. Use checked 128-bit intermediates before casting to 64-bit stored values.

## Account SQL invariants

`wallets(balance_units, reserved_units)` requires `0 <= reserved_units <= balance_units`; `available = balance - reserved`.

When an admin grants $10, `balance` increases by `10_000_000_000` nanodollars and a `grant` ledger entry is created in the **same SQLite transaction**. The admin cannot silently mutate history; corrections are additional compensating entries.

Each inference request has a unique ID, a pricing version/snapshot, wallet reservation and an execution status. SQL conditional `UPDATE wallets ... WHERE balance_units - reserved_units >= amount` prevents concurrent overspend. **Do not hold the SQL transaction open during provider inference.**

## Reservation → execution → settlement

1. Authenticate and authorize caller. Only website sessions enter `/api/*` account/chat handlers; Developer keys enter `/v1/*` inference/model/usage handlers.
2. Read the enabled chat model, verified max input/output caps, and latest immutable pricing version.
3. Validate request and select enforced output token limit, compute worst-case input + output charge and reserve atomically; insert `inference_requests` and `credit_reservations`.
4. Persist `provider_dispatched=1` **before** calling provider. This deliberately biases ambiguous network failures toward reconciliation instead of accidentally releasing possibly consumed funds.
5. Stream tool/text deltas to caller while a separate task owns provider execution. If client disconnects, cancel best-effort and keep billing responsibility; no 3apes automatic retries.
6. Provider usage and end marker received → calculate exact cost from frozen rates and final counts; require charge <= reserved. In **one transaction**, transition execution, subtract charge from total balance, subtract entire reserved amount from reserved balance, mark reservation settled and append unique per-request ledger charge.
7. Missing usage, interrupted stream, database failure, over-cap metering → mark for reconciliation; **do not manufacture token counts or automatically refund possibly dispatched requests**.

## Exactly once is not exactly once execution

The implementation prevents duplicate *ledger settlement* for the same request using an atomic state transition and unique ledger idempotency key. An API `Idempotency-Key` collision returns 409 instead of re-executing the request; complete result replay and transparent provider-side duplicate suppression are **not implemented**. If a client retries with a different key or no key, it can incur another charge. Exactly-once provider execution across all network crash windows requires provider idempotency guarantees that we cannot assume.

## Recovery and accounting risks

On startup, only requests provably **not dispatched** are refunded. Dispatched active requests are marked `needs_reconciliation` and their funds remain reserved. The admin screen shows unresolved IDs but intentionally does not expose a dangerous blind `release all` button. A trustworthy Phala usage lookup + audited manual adjustment workflow must be developed to resolve these cases; otherwise reserved funds can become permanently unavailable. This is an important production blocker.

**Additional billing caveat:** an administrator marking `provider_caps_verified=1` is an attestation of operational research, not a cryptographic guarantee. The provider must enforce the max input context, max generated/total tokens (including reasoning tokens when billable), and all cost multipliers. The current code supports only text chat usage units and has no provider invoice reconciliation. There is no monetary cap across tool calls that the developer executes outside 3apes: every `/v1` request reserves separately.

## Model price changes

`model_prices` is append-only by version. Store provider price, input/output customer price, markup basis points and override flag in each version. `inference_requests` captures exact rates and `price_id`; do not rewrite completed records after an admin updates pricing.
