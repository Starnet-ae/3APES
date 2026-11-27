# Deployment Runbook (Manual and Fail-Closed)

## Stage 0: release prerequisites

Do **not** deploy this as a publicly claimed confidential AI platform until [`SECURITY_AND_ATTESTATION.md`](SECURITY_AND_ATTESTATION.md) is implemented and independently verified. A working router image alone is not enough. Inference is disabled by default; only an explicitly marked test deployment should set `INFERENCE_ENABLED=true` without attestation.

## 1. Repository and code verification

- Place new repository in a **separate branch / fresh repository directory**. Compare it with the real `Starnet-ae/3APES` tree. Do not overwrite existing Mac modules or database volume without reconciling differences.
- Run `cargo fmt --all`, `cargo test`, `cargo clippy --all-targets -- -D warnings` (code is not compile-tested in the generator's environment), and integration tests against a local OpenAI-compatible mock. Validate model metering, SSE tool-calls, concurrent reservations, admin isolation, idempotency, and crash recovery.
- Run `npm ci && npm run build` (first generate and commit `package-lock.json` with `npm install`), inspect the browser bundle for secrets, and validate production CORS and API URLs.
- Pin dependencies with `backend/Cargo.lock` and `frontend/package-lock.json`; these lock files cannot be generated in the artifact-generation environment without crate/npm access.
- Scan for prompt logging, hardcoded secrets and unsafe build actions. Load test SQLite WAL and rate-limit authentication endpoints (the "no rate limits" agreement concerns inference, not password attack protection).

## 2. GHCR image

GitHub Actions (`.github/workflows/router-image.yml`) tests and builds the Rust Linux/AMD64 container, then pushes a `sha-*` candidate. **Before actual CI deployment**, pin third-party workflow actions to audited immutable commits (currently tags), add Cargo fmt/clippy and hardware integration gates, and verify image provenance. Download the digest after successful build. Never deploy a mutable `latest` tag. Do not put production deploy credentials or offline release signing keys in Actions.

## 3. Phala CVM

- Target: one Phala TDX CVM, discussed initial sizing **8 vCPU / 16 GB RAM / 20 GB storage**. Verify current available instance types and required volume sizes in Phala UI.
- Deploy `deploy/compose.yaml` after substituting the **exact immutable OCI image digest**. The placeholder is deliberately invalid.
- Use Phala-approved secret handling (future production: attested sealed KMS), keep `PHALA_API_KEY` out of images and browser code. Never paste secrets into GitHub workflow logs.
- Publish backend listener port `8080` through a supported HTTPS ingress, validate `GET /healthz` then API authorization negative tests.
- Keep `SQLITE_PATH=/data/3apes.db` on stable named Docker volume `3apes_next_sqlite_data`; avoid duplicating the router in separate SQLite-backed CVMs. New schema is intentionally **not** a destructive migration over previous 3apes databases.
- Initially set `SIGNUP_ENABLED=false`, `INFERENCE_ENABLED=false`. For admin bootstrap use strong credentials via a secure one-time mechanism (`BOOTSTRAP_ADMIN_EMAIL` and `BOOTSTRAP_ADMIN_PASSWORD`), then remove them and redeploy/restart; never auto-promote any user solely because they know an email address.
- Later enable inference **only after** the release signature verifier, valid live quote, downstream attestation and required browser HPKE security-session checks have been implemented and passed the release acceptance tests. Setting the env flag on this artifact itself is insufficient.

## 4. Cloudflare Pages

- Root directory: `frontend`; build command `npm run build`; output directory `dist`; primary branch `main`.
- Build environment variable: `VITE_API_BASE_URL=https://api.3apes.ai`.
- Verify auto-generated `*.pages.dev` preview, then custom domain `3apes.ai`, HTTPS and DNS. The Rust CORS `PUBLIC_ORIGIN` must match `https://3apes.ai` exactly. Preserve mail/TXT DNS records.
- The HTML/JS served from Cloudflare is within the security trust boundary of browser quote verification; compromise of delivered JS can undermine client-side confidentiality. Signed release manifests alone don't attest browser-delivered code.

## 5. Required post-deployment acceptance tests

1. Website login, logout, password rejection, disabled account, API-key cannot invoke management/admin endpoints.
2. Admin grants $10; second grant with same idempotency key is rejected, not doubled.
3. 2+ concurrent Chat/API requests cannot reserve more than the available balance.
4. Catalog opens and fetches Phala live `/models`; stable public aliases remain stable and provider IDs remain admin-private.
5. Confirm model token ceilings and exact provider usage on realistic streaming, non-streaming and tool-calling requests; missing usage triggers reconciliation, not fabricated charges.
6. Broken SSE and browser disconnect cause partial Chat state and auditable reserved funds, not disappearance; restart recognizes old in-flight requests.
7. Restart the same CVM and confirm wallet/ledger/chat persistence. Run a migration rollback simulation and recovery exercise, noting volume persistence is not backup.
8. Verify quote nonces, measurement/signature pinning, real hardware claims, PoP session/channel isolation, AEAD replay/tampering/stream end, and 24-hour provider attestation refresh — **these tests cannot pass with the current code**.
9. Monitor `needs_reconciliation` backlog, provider cost-vs-customer charge drift, KMS secret access and anonymous auth abuse.

## 6. Production rollback

Rollback is a **manual immutable digest** change, not an automatic GitHub action. Schema migrations must be forward-compatible; this artifact does not yet have a tested binary rollback path. Prior to upgrading existing volumes, export safe backups and test them separately. Never delete an old database merely to make a new image boot.

## Optional localhost mock integration exercise

The repository includes `scripts/mock_phala.py`. This is **not a confidential inference system**; it sends fixed responses and deterministic usage so wallet logic can be tested without using real provider credits.

```bash
# Terminal A: local mock
python3 scripts/mock_phala.py

# Terminal B: backend, with temporary local-only mock setup
cd backend
export PHALA_API_BASE_URL=http://127.0.0.1:8099/v1
export PHALA_API_KEY=''
export PUBLIC_ORIGIN=http://localhost:5173
export BIND_ADDRESS=127.0.0.1:8080
export SQLITE_PATH=./data/mock.db
export BOOTSTRAP_ADMIN_EMAIL=admin@example.com
export BOOTSTRAP_ADMIN_PASSWORD='REPLACE_WITH_RANDOM_DEV_PASSWORD'
export INFERENCE_ENABLED=true   # local mock only; NO TEE SECURITY
cargo run

# Terminal C: run end-to-end test
export THREEAPES_ADMIN_EMAIL=admin@example.com
export THREEAPES_ADMIN_PASSWORD='REPLACE_WITH_RANDOM_DEV_PASSWORD'
python3 scripts/e2e_mock.py
```

Do not enable the mock in production, and never confuse passing mock tests with verified TDX or real provider metering.
