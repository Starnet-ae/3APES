# 3apes — Architecture Q&A and Decision Record

> **Source and fidelity:** This is an edited, **reconstructed Q&A** based on our 3apes architecture discussions and the agreed decision documents. Questions are paraphrased; answers summarize decisions. It is **not** a verbatim chat transcript. It distinguishes agreed architecture from implementation or verification.

**As of:** 26 November 2026  \
**Scope:** product, confidential computing, developer access, billing, data, deployment and release  \
**Coverage:** 65 decisions and clarifications

## At-a-glance decisions

| Area | Agreed choice |
|---|---|
| Runtime | Rust/Axum + SQLite on one Phala TDX VM; React on Cloudflare Pages |
| APIs | Website Chat plus stateless Developer API, same funded user account |
| Billing | USD wallet, admin grants, strict prepaid with dynamic reservations |
| Customer pricing | Phala cost + per-model markup; fixed overrides; versioned snapshots |
| Browser security | Locally checked quote + signed manifest + application-layer HPKE above TLS |
| Provider verification | Independently recheck Phala confidential environment every 24h; not per-request proof |
| Release | Manual immutable-digest deployment; offline manifest signer; real TDX acceptance tests |
| Data | SQLite inside TDX; API prompts/outputs not persisted; deliberate no-automated-external-backup risk |

## Contents

- [01. Purpose, product scope and boundaries](#01-purpose-product-scope-and-boundaries)
- [02. Deployment topology and databases](#02-deployment-topology-and-databases)
- [03. Account identity, permissions and administration](#03-account-identity-permissions-and-administration)
- [04. Router attestation and browser confidentiality](#04-router-attestation-and-browser-confidentiality)
- [05. Phala provider trust and inference execution](#05-phala-provider-trust-and-inference-execution)
- [06. Model discovery, aliases and pricing catalog](#06-model-discovery-aliases-and-pricing-catalog)
- [07. Developer API behavior and privacy](#07-developer-api-behavior-and-privacy)
- [08. Shared USD credits, admin grants and markup](#08-shared-usd-credits-admin-grants-and-markup)
- [09. Failures, crash recovery, idempotency and audit](#09-failures-crash-recovery-idempotency-and-audit)
- [10. Releases, secrets, verification and launch readiness](#10-releases-secrets-verification-and-launch-readiness)

---

## 01. Purpose, product scope and boundaries

### Q01. What exactly is 3apes?

**Agreed answer:** A confidential AI router and chat product: users access supported AI models through a 3apes website or a stateless Developer API. The Rust backend runs inside a Phala Intel TDX environment, routes inference to configured confidential provider environments and maintains users, chat and accounting state in SQLite.

### Q02. Are Chat and the Developer API separate products?

**Agreed answer:** They are two access modes belonging to the same 3apes account. Website Chat stores the user’s conversation; the Developer API accepts a complete request context from the developer and does not persist raw API prompts or model responses.

### Q03. Will 3apes itself run autonomous agents, tools, MCP servers or workflows?

**Agreed answer:** No. 3apes provides inference and model discovery. External agents may supply tool definitions and consume tool-call outputs, but orchestration and actual tool execution remain in the developer’s application. The website Playground may show simulated tool calls without executing them.

### Q04. Should the product expose Phala’s internal model identifiers?

**Agreed answer:** No. Customer-facing endpoints use stable 3apes model aliases and clear model names. Actual provider mappings remain in the persistent model registry and are included only where required for verifiable operational or attestation evidence.

### Q05. What is the intended navigation?

**Agreed answer:** Chat, Models, API Keys, Playground, Usage, Docs and Settings, with Admin visible only to a user who holds the backend-enforced administrator role.


## 02. Deployment topology and databases

### Q06. Where should the frontend be hosted?

**Agreed answer:** React/Vite on Cloudflare Pages at https://3apes.ai. The frontend must contain no Phala provider credentials. Its published JavaScript is part of the browser security trust boundary.

### Q07. Where does the backend run?

**Agreed answer:** A single Rust/Axum router on one Phala Intel TDX confidential VM, initially sized around 8 vCPU, 16 GB RAM and 20 GB storage, subject to real provider options and traffic needs. The public API target is https://api.3apes.ai.

### Q08. Do we need PostgreSQL or a managed external database?

**Agreed answer:** No for this initial architecture. Keep SQLite, with SQLx, WAL mode, schema migrations and a persistent volume inside the TDX VM. Do not run multiple separate router instances against independent SQLite databases and treat them as one account system.

### Q09. Does a persistent Docker volume count as a backup?

**Agreed answer:** No. The earlier decision was to avoid automated external SQLite backups, accepting catastrophic-loss risk. This is a documented limitation, especially because the database contains user balances and an accounting ledger. Recovery exercises and a carefully reconsidered backup policy are needed before significant paid usage.

### Q10. How do schema changes and rollback work?

**Agreed answer:** Prefer additive, forward-compatible migrations so an older approved Rust binary can be rolled back without destructive down-migrations. Test upgrades and rollback against a copy of real schema and data before deployment.


## 03. Account identity, permissions and administration

### Q11. How does a customer join 3apes?

**Agreed answer:** Create an account with email and password. The password is stored as a salted Argon2 password hash. The account owns its chats, API keys and one shared prepaid USD credit balance.

### Q12. What is the difference between a website session and a Developer API key?

**Agreed answer:** A website session authorizes interactive account management and Chat. A Developer API key authorizes only the permitted inference, model discovery and usage operations. Both identify the same owning account for credit deductions. The backend must preserve the credential type, not collapse everything to user_id.

### Q13. Why did we decide to split authorization paths?

**Agreed answer:** The original scaffold’s auth() accepted both ss_ session tokens and 3a_ API keys and then returned only the user ID. This could let an inference key invoke management endpoints. The agreed fix is distinct authorization paths and handler-level permission checks, verified by negative tests.

### Q14. How many API keys may a user create?

**Agreed answer:** Multiple. Keys are randomly generated, shown only once, stored as hashes of high-entropy secrets, optionally expire and can be revoked immediately. Requests are attributed to the exact key and its owner.

### Q15. Can an API key grant money, create another key, read private chats or change account settings?

**Agreed answer:** No. The strict authorization boundary prevents Developer API keys from invoking website account management, wallet modification, admin operations or private chat-history endpoints.

### Q16. Who can issue credits before online payments are working?

**Agreed answer:** A backend-authorized administrator via the Admin dashboard. Initially there is one administrator, with role membership stored in SQLite; the frontend hiding Admin is not sufficient authorization.

### Q17. Did we require MFA at launch?

**Agreed answer:** Password-based sign-in and strong login-abuse protections were the immediate scope; mandatory MFA was deferred. The production security-session design is separate from a simple demo bearer token.


## 04. Router attestation and browser confidentiality

### Q18. Is HTTPS alone sufficient to claim confidential AI?

**Agreed answer:** No. HTTPS encrypts transport to its TLS endpoint but does not prove which TDX workload receives plaintext. The browser needs independently validated evidence binding the expected Rust router and its encryption key to a trusted TDX quote.

### Q19. Who verifies the router’s TDX attestation?

**Agreed answer:** The browser must verify evidence locally against Intel DCAP trust requirements, including signatures and collateral, nonce freshness, TCB/security status, debug-disabled policy, expected workload measurements and revocations. An unverified router cannot certify itself by returning a boolean.

### Q20. How do we authorize which TDX measurements are trusted?

**Agreed answer:** An offline release owner signs a release manifest containing the approved image digest, workload measurements, policy and validity. The browser pins the signing public key. The signing private key remains outside GitHub, CI, Cloudflare, Phala and the VM.

### Q21. How is a router encryption key tied to an attested TDX workload?

**Agreed answer:** A fresh quote must cryptographically bind a browser challenge and the server’s ephemeral key to the measured workload, using a protocol-defined report-data binding. Stale, unrelated or replayed quotes must fail closed.

### Q22. What encryption did we choose for browser-to-router application traffic?

**Agreed answer:** An audited HPKE RFC 9180 design using X25519, HKDF-SHA256 and AES-256-GCM, above ordinary HTTPS. Separate directional traffic keys and nonce spaces, associated data, sequence checks, replay protection and authenticated terminal frames are required. Do not implement improvised cryptography.

### Q23. How should streaming be protected?

**Agreed answer:** Encrypt and authenticate streaming frames individually, with channel/session/request identity and sequence information bound into the protocol. Authentication covers errors and end-of-stream as well as text fragments. Missing, reordered, repeated or tampered frames must not be silently accepted.

### Q24. Do browser tabs share one encrypted channel?

**Agreed answer:** No. Each tab receives an independent encrypted channel. On refresh or browser restart, a proof-of-possession session combines a cookie with a browser-held key; the cookie alone must not recover plaintext or authorize access.

### Q25. How long may the website’s authenticated security session remain valid?

**Agreed answer:** At most 24 hours, subject to revocation. A router VM restart requires fresh attestation and a new secure channel. This is not the same as the 12-hour demo bearer-session lifetime in the old scaffold.

### Q26. What happens when the quote, signature or policy check fails?

**Agreed answer:** Fail closed: do not send confidential prompts. Expired or revoked manifests, invalid signatures, unexpected measurements, weak or revoked TCB, debug-enabled TDX, nonce mismatch or unsupported verification conditions block the confidential channel.

### Q27. Does browser code delivery create a trust assumption?

**Agreed answer:** Yes. Cloudflare-delivered JavaScript could undermine local quote verification if compromised. The agreed browser-verifier design must explicitly acknowledge this, rather than claiming stronger independent-client guarantees than it provides.


## 05. Phala provider trust and inference execution

### Q28. Where do the models actually run?

**Agreed answer:** The router delegates inference to Phala-compatible confidential AI services. That downstream environment is separate from the TDX VM hosting the 3apes router and must be assessed independently.

### Q29. How often should 3apes verify the downstream environment?

**Agreed answer:** At initial use and at least every 24 hours, without a continual heartbeat. This is a recent environment check, not cryptographic proof attached to every single inference. Failure or expiry blocks routing under the chosen trust policy.

### Q30. Are provider flags such as aci_verified and zdr sufficient?

**Agreed answer:** No. Those flags are useful catalog metadata but not independent proof of enclave identity or retention behavior. They must not be represented as hardware-attestation evidence.

### Q31. Should 3apes impose its own inference timeout or retry failed provider calls?

**Agreed answer:** No arbitrary 3apes inference execution timeout and no automatic upstream retries were agreed. Connection establishment still needs operational safeguards. On client disconnect, use best-effort provider cancellation while keeping the billing lifecycle accountable.

### Q32. What if the provider stream stops midway?

**Agreed answer:** Keep authenticated partial Chat content and mark it incomplete; do not silently treat it as a successful assistant turn or feed an untrusted incomplete turn back into future model context. If provider usage is missing, leave the financial request in reconciliation rather than fabricate charges.


## 06. Model discovery, aliases and pricing catalog

### Q33. When should the model list update?

**Agreed answer:** Fetch live Phala model discovery when the user opens the Chat selector or Models catalog, not via a permanent heartbeat. Preserve stable public aliases in SQLite and represent changes to upstream mappings deliberately.

### Q34. Should every listed model appear in Chat?

**Agreed answer:** No. Chat shows chat-compatible models. The full catalog can display additional capabilities—text, embeddings, images and audio—when provided and verified. Implementation of non-chat endpoints is a separate requirement.

### Q35. Can the live /models response be used directly as trustworthy billing metadata?

**Agreed answer:** No. Discovery proves neither verified input/output token ceilings nor all billable units. Provider capabilities, enforcement behavior and rate data require additional validation before prepaid inference is enabled.

### Q36. How does the user see pricing?

**Agreed answer:** Display stable model IDs, capability and the applicable customer price, not just the Phala provider’s raw cost. Pricing changes must publish a new immutable revision for future requests.


## 07. Developer API behavior and privacy

### Q37. Will Developer API calls remember previous messages?

**Agreed answer:** No. The Developer API is stateless: developers supply the complete conversation or context with each request. Website Chat has separate SQLite-persisted history.

### Q38. What interface should developers use?

**Agreed answer:** OpenAI-compatible /v1/chat/completions, /v1/models and usage access, with streaming and non-streaming modes, model parameters, proper finish reasons and tool-call deltas where supported. Broader embeddings/image/audio endpoints are planned only when their provider compatibility and metering can be verified.

### Q39. Will 3apes execute function calls returned by a model?

**Agreed answer:** No. 3apes transports tool-call structures to the developer client. The client decides whether and how to invoke an external tool, including MCP or internal agents.

### Q40. What data is retained for API calls?

**Agreed answer:** No raw Developer API prompts or answers in the 3apes database or operational logs. Per-request metadata for accountability and usage has a 30-day retention target; long-term daily aggregates are retained separately, while financial ledgers have their own accounting retention requirements.

### Q41. What happens if the provider returns 429, 5xx or incomplete SSE?

**Agreed answer:** Propagate meaningful errors, finish reasons and Retry-After when available; do not invent model usage. A streaming response already started cannot change its HTTP status, so it uses a structured stream error and a persisted inference/billing state.

### Q42. Will 3apes throttle inference calls?

**Agreed answer:** No general 3apes inference rate limit was agreed. Authentication abuse protection is still appropriate for registration and login. Strict prepaid credit reservations bound billable exposure regardless of agent concurrency.


## 08. Shared USD credits, admin grants and markup

### Q43. What is the account billing model?

**Agreed answer:** One USD-denominated prepaid wallet per customer account. Both website Chat and Developer API-key inference consume that same balance. API keys are not independently funded subaccounts.

### Q44. How do customers get credits initially?

**Agreed answer:** An administrator manually grants USD credits through an authenticated Admin dashboard until online payment integration is working. Grants include administrator identity, user identity, amount, reason, timestamp and a unique idempotency reference.

### Q45. Why USD value rather than raw token credits?

**Agreed answer:** Different models and modalities use different price schedules. USD credit value allows 3apes to charge each execution according to the chosen model’s published customer price and actual provider-reported usage.

### Q46. Point 1.10: Did we allow negative balances?

**Agreed answer:** No. We chose Option A: strict prepaid spending. Before contacting Phala, the backend atomically reserves a spending budget. Concurrent Chat/API calls cannot spend the same available credits.

### Q47. Point 1.11: Does 3apes simply pass through Phala cost?

**Agreed answer:** No. The customer-facing per-model rate is configurable and distinct from Phala provider cost. Every request snapshots the applicable prices when authorized.

### Q48. Point 1.15: How does 3apes calculate markup?

**Agreed answer:** Use Phala provider cost plus a configurable per-model markup, with an optional administrator-controlled fixed-price override. Every published change creates a version; historical requests keep their original rate snapshot.

### Q49. Point 1.19: How much money does each request reserve?

**Agreed answer:** Option A: a dynamic per-request budget with enforceable maximum billable exposure and output-token limits. Do not impose an arbitrary inference duration timeout. A provider or model that cannot enforce an adequate cost ceiling must not be enabled under strict prepaid policy.

### Q50. How are dollar amounts represented in SQLite?

**Agreed answer:** Use fixed-precision integers, not floating point. The proposed implementation uses nanodollars: 1 USD = 1,000,000,000 integer units. Use checked wider intermediate arithmetic and correct rounding for token-rate calculations.

### Q51. What is the difference between balance and reserved funds?

**Agreed answer:** Total balance represents remaining money after finalized charges. Reserved money is temporarily unavailable while a request is running or unresolved. Available = balance - reserved; database CHECK constraints and conditional updates protect this invariant.

### Q52. What happens at final settlement?

**Agreed answer:** Use verified provider-reported usage and the request’s frozen price snapshot. In one SQLite transaction: charge the account, release the full reservation, append a unique ledger entry and mark the request settled. An attempted second settlement must not charge twice.


## 09. Failures, crash recovery, idempotency and audit

### Q53. How do we avoid double spending with many agents?

**Agreed answer:** Use short SQLite transactions and a conditional wallet UPDATE requiring sufficient unreserved balance. Create the reservation and request record atomically. Never hold a SQLite write transaction open while waiting for Phala.

### Q54. Does exactly-once billing mean the provider cannot execute twice?

**Agreed answer:** No. We can guarantee one ledger settlement for a given inference execution ID, but provider execution may occur twice after a client starts a new operation or retries with a different idempotency key. Provider-side idempotency would be needed for stronger execution guarantees.

### Q55. What if a user disconnects before the provider returns usage?

**Agreed answer:** Attempt cancellation best-effort, preserve available partial Chat content and retain financial responsibility in a separate inference task. If provider billing might have occurred and usage is unknown, mark needs_reconciliation and hold the appropriate reservation.

### Q56. What if the TDX VM restarts with requests in flight?

**Agreed answer:** At startup, inspect unresolved inference records. Release a reservation only when the system can establish the provider was not dispatched or did not bill. Otherwise preserve the hold for reconciliation; do not automatically issue blind refunds.

### Q57. How do audit and financial corrections work?

**Agreed answer:** Record immutable ledger transactions for grants, charges, refunds and corrections. Corrections use compensating entries rather than rewriting history. Admin actions require an authorized role and auditable idempotency keys.

### Q58. Is preserving SQLite on a volume enough for production finance?

**Agreed answer:** No. Persistence across container restart does not protect against VM/volume destruction, corruption or operational error. The previous no-external-auto-backup choice creates a material business risk that must stay visible and be revisited before broad monetization.


## 10. Releases, secrets, verification and launch readiness

### Q59. Should GitHub Actions deploy automatically to the production TDX VM?

**Agreed answer:** No. CI builds and tests candidate artifacts; production deployment is manual and pins an immutable OCI digest. CI has no production deployment secrets or offline release-signing private key.

### Q60. What must be included in an approved release?

**Agreed answer:** An approved digest, workload configuration, expected TDX measurements, signed manifest, secure secret-release policy and post-deployment live quote verification. Failing trust checks must block a confidentiality claim.

### Q61. How are provider credentials stored and rotated?

**Agreed answer:** Use a verified, attestation-gated Phala sealed secret/KMS mechanism, with controlled overlapping rotation and immediate revocation after compromise. Never place provider keys in the frontend, Git source, image layers or CI logs.

### Q62. Will there be a separate staging environment?

**Agreed answer:** The selected path was direct production after comprehensive automated testing and on-hardware validation. Skipping a long-lived staging environment does not waive integration, rollback, security, billing and recovery acceptance tests.

### Q63. Which tests are mandatory?

**Agreed answer:** Rust/SQLite migration and concurrency tests; auth-role and API-key isolation tests; credit-grant, reservation and idempotent-settlement tests; streaming, tool-calling and missing-usage tests; frontend integration; signed-manifest, DCAP quote and HPKE tamper/replay tests on actual TDX hardware; restart/rollback and secret-release tests.

### Q64. How should operational monitoring work without compromising privacy?

**Agreed answer:** Collect safe counters, statuses, error codes, model usage and billing anomalies, never raw prompts, responses, API secrets or session keys. Monitor reconciliation backlog, provider errors, DB integrity, price drift, TCB/manifest expiry and authentication attacks.

### Q65. Is the new code package already verified as a confidential production release?

**Agreed answer:** No. The provided next-generation repository documents its intended architecture, but source delivery is not proof of successful Rust compilation, security review or hardware quote verification. The package explicitly reports browser HPKE, independently verified TDX attestation and some provider/billing reconciliation as production blockers.


---

## Explicitly agreed numbered billing decisions

| Decision | Selection |
|---|---|
| Point 1.10 | Option A — strict prepaid reservations; no negative balances |
| Point 1.11 | Configurable 3apes customer pricing per model; Phala cost recorded separately |
| Point 1.15 | Phala cost + configurable per-model markup; optional fixed overrides; version every change |
| Point 1.19 | Option A — dynamic per-request reserve and enforceable cost bound, allowing concurrency |

## Architecture versus implementation — important distinction

This document records **what we decided to build**. It is not evidence that these features are live. The separate project document `docs/IMPLEMENTATION_STATUS.md` is the implementation register. In particular, no production confidentiality claim is valid without locally checked TDX quote verification, correctly bound HPKE sessions, appropriate downstream evidence and successful hardware tests. The Rust code archive also requires compilation and integration validation.

## Source basis

- 3apes architecture discussions and subsequent Rust/backend review through November 2026.
- `3apes-next/docs/DECISIONS.md` (decision register).
- `3apes-next/docs/ARCHITECTURE.md` (architecture contract).
- `3apes-next/docs/SECURITY_AND_ATTESTATION.md` (cryptographic trust requirements).
- `3apes-next/docs/BILLING.md` (commercial and accounting details).
- `3apes-next/docs/IMPLEMENTATION_STATUS.md` (delivery caveats).

**Editorial convention:** “Agreed answer” identifies an architecture decision from our discussion; it must not be interpreted as a deployed, independently verified capability. Questions are written in interview form for readability and are not exact quotations.
