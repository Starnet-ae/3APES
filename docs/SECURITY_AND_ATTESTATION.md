# TDX / HPKE / Trust Architecture and Launch Gate

## Critical current status

**The included code does not implement remote quote verification or browser-to-TEE HPKE.** The `/api/security/status` endpoint explicitly reports `attestation_verified: false` and `browser_hpke_enabled: false`, and `INFERENCE_ENABLED=false` by default. Do not rebrand HTTPS, Phala hosting, provider receipts, TLS certificates or a CVM ID as independently verified confidential computing.

The following is an **agreed protocol specification**, not a claim that it is coded/tested in this package. Release must be blocked until a real, independently audited implementation exists.

## Router quote, nonce and release identity

1. **Offline release owner** approves an exact OCI digest + workload configuration + allowed TDX measurements (RTMR and other relevant quote fields), hashes, security parameters and validity period. Release manifest is signed offline. Signing private key must never be in GitHub, CI, Cloudflare, Phala or the CVM image.
2. **Browser** has the release signing **public** key pinned in trusted application code. It checks manifest signatures, expiry, revocations, workload identity and allowed TDX measurements; Cloudflare-delivered JS is in the trust boundary unless a separately distributed verifier/client is added.
3. Browser creates a fresh random challenge and ephemeral X25519/HPKE receiver key arrangement appropriate to the approved handshake.
4. Phala router obtains a fresh **hardware quote** binding the challenge and the server ephemeral public key to the measured router workload (e.g., via REPORTDATA binding and a protocol-defined hash). It must not substitute an unauthenticated claim or cached unrelated quote.
5. **Verifier actually validates** Intel DCAP chain, quote signatures, TDX debug disabled, TCB version/status/revocation policy, TDX measurements, manifest identity and freshness. A verified quote is not an automatic guarantee of application behavior; measured code and all relevant secrets/processes must be audited.
6. Fail closed on revoked/expired manifest, missing signature, mismatched report data, stale/replayed nonce, weak TCB, unexpected RTMR, debug bit, untrusted collateral, unsupported runtime or network interruption.

## Browser application-layer encrypted session

- Use audited HPKE **RFC 9180** ciphersuite with X25519 + HKDF-SHA256 + AES-256-GCM and correct authenticated key establishment and context binding. Do not implement a homegrown HPKE variant.
- Derive *separate client→server and server→client* keys and distinct per-direction nonce spaces; bind AAD to version, tab/session/channel/request identifiers and sequence number. Reject replays, duplicates, gaps and reordered frames as the chosen framing protocol requires. Authenticate end-of-stream marker and error status, not just payload chunks.
- A browser tab has its own channel. On refresh/restart, use a proof-of-possession session cookie together with a browser-held key for resume; a cookie alone must not authorize retrieval of plaintext. Persistent authenticated session maximum is **24 hours**, and a VM restart requires fresh attestation and re-establishment.
- Browser UI must perform quote verification **locally**, not trust the same unverified router to say it verified itself. An independent verifier service alone is insufficient unless its result and key bindings are appropriately authenticated and pinned.
- TLS remains necessary for transport and origin integrity, but it does not replace attested end-to-end encryption. Browser JS delivery itself is a material trust assumption.

## Provider confidential inference verification

- Router verifies **Phala confidential inference environment** on initial use and every **24 hours**, not heartbeat polling. Verify quote, identity, expected measurements/configuration, key binding and security assertions (including intended no-data-retention controls) where evidence supports it.
- Verification is an environment-wide recent check, **not per-request evidence**. Do not claim each request was hardware attested unless separately proved. Stale/failed checks must stop routing under the agreed policy.
- `aci_verified` and `zdr` provider flags are metadata, **not cryptographic proof** by themselves. HTTPS secures communication to the endpoint but not the endpoint's enclave identity.

## Secrets and operations

- Secrets provisioned via verified Phala sealed/KMS workflow only after the expected workload is attested. Explicit rotation plan with overlapping old/new credentials, revocation upon compromise. No secrets in Git, image layers, workflow logs, browser bundle, or Markdown examples.
- Minimum necessary privileges, all admin actions backend-enforced, account recovery and login abuse controls, user/key role separation, sensitive-data-free structured logs, short operational metrics, no model prompts/responses or keys in logs.
- Do not silently send raw API prompts to centralized error reporters, tracing or LLM request logs. Ensure telemetry exports respect privacy and 30-day request metadata retention policy.
- Test on **real Phala Intel TDX hardware** after deployment: quote negative tests, debug flag, collateral expiry, invalid signature, manifest revocation, PoP replay, AEAD frame tampering, sequence mismatch, reboot, provider attestation expiry and secret release gate.

## Why this is not 'one missing function'

A quote parser without trusted collateral, release provenance and key-to-quote binding is insufficient. The current Rust app and React browser do not contain a DCAP verifier, release signature verifier, PoP cookie protocol or HPKE framing. Setting `INFERENCE_ENABLED=true` disables only the application launch guard; it **does not** add confidentiality. Complete these security engineering tasks before a real confidential-production launch.
