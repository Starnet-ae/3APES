# Operations, Failure Handling and Observability

## Privacy first

Log status, request ID, model alias, latency, token count, billable units and fixed error codes. Never log plaintext API prompts or replies, website login passwords, bearer secrets, Phala credentials, HPKE key material, browser session cookies or raw TDX evidence containing unnecessary identifiers. Current Rust `TraceLayer` records request-level metadata; audit proxy/ingress/provider logs separately.

## Reconciliation

`inference_requests` statuses: `reserved`, `running`, `settled`, `closed_no_charge`, `needs_reconciliation`. `credit_reservations` statuses: `reserved`, `settled`, `released`, `needs_reconciliation`. A client disconnect is not proof that Phala did no billable work. On restart, undispatched reservations can be released; dispatched unresolved executions must be reconciled to verified provider usage before correcting wallet/ledger. Admin dashboard only **views** unresolved states; automatic release is deliberately absent.

Current limitations: no provider usage lookup/receipt verification; no administrative audited reconciliation mutation API; no periodic backup/restore service; no real TDX attestation report or a mechanism to prove safe secret release. **Do not accept prepaid customer funds before resolving the loss-of-funds operational plan.**

## Data retention policy

Agreed: retain per-request metadata 30 days and aggregate daily usage longer term, without raw API prompt/response storage. The current code persists per-request metadata indefinitely and returns the most recent rows; **the retention/aggregation jobs are not implemented**. Add privacy-safe nightly summary generation, ledger invariants reconciliation, 30-day metadata purging after safely preserving accounting attribution and anti-fraud records permitted by policy. Wallet and immutable financial ledger retention require a separate legally reviewed duration and must not be erased by the 30-day *inference metadata* purge.

## Alerts to add

- Unexpected `needs_reconciliation` growth or age > operational threshold.
- Provider-cost/customer-charge mismatch, negative-margin models, abrupt provider rate changes, missing usage fields, charges greater than reserved limits.
- SQLite disk pressure, WAL growth, integrity check failures and write lock contention.
- Phala API or model catalog unavailable, provider 429/5xx increases, SSE truncation.
- Unexpected login errors, brute-force patterns, many API-key creations, admin-grant bursts.
- Manifest expiry, quote verification failure, TCB revocation, provider attestation older than 24h, KMS unseal errors, unexpected deployment digest.

## Operator controls

Only the offline release operator can approve/sign manifests. GitHub CI does not deploy. Admin credits and price changes produce append-only ledger or version history. Rotate compromised provider or user credentials, revoke compromised manifests promptly, and re-attest clients after VM restart. Separate emergency key revocation from ordinary 24-hour refresh; revocations are effective immediately once distributed and validated.

## SQLite and persistence

One writer at a time; WAL allows readers alongside a writer. Configured busy timeout is 10 seconds. Financial transactions must be short. Do not hold a write lock across HTTP inference. Named Docker volume is not a backup. The previously chosen "no external automated DB backups" exposes unavoidable catastrophic-loss risk; consider a separately authorized, encrypted, verified offline backup procedure prior to monetization, and ensure it does not leak plaintext chats or decryption keys.

## Test matrix

Unit: price rounding/overflow, alias stability, password/session types, role restrictions, quote verifier policy (when implemented), HPKE counters (when implemented). Integration: SQLite concurrency across pools, grant replay, settlement replay, provider stream chunk boundaries, provider usage missing, streaming partial, tool call fragments, cancellation. Hardware: real TDX quote positive/negative, release measurement mismatch, debug flag, TCB/revocation, 24-hour provider attestation, bootstrapped sealed secrets. Release gates: signed immutable manifest + manual image digest + verified quote + secure browser transport + successful end-to-end smoke tests.

## JavaScript money transport caveat

Financial arithmetic is performed in Rust using integer nanodollars and `i128` intermediate checks. The current browser UI receives those units as JavaScript numbers and intentionally restricts manual grants to `Number.MAX_SAFE_INTEGER` nanodollars (approximately $9 million per single grant). For larger balances or external payments, change the JSON contract to **decimal string integer amounts** and parse with `BigInt` in the UI to avoid any loss of precision. This is not yet implemented.
