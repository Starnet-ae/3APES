# 3apes Next

> **Phase 1 verification checkpoint:** See [`docs/PHASE1_BUILD_BASELINE.md`](docs/PHASE1_BUILD_BASELINE.md), [`docs/ARCHITECTURE_QA.md`](docs/ARCHITECTURE_QA.md), and [`docs/IMPLEMENTATION_AUDIT.md`](docs/IMPLEMENTATION_AUDIT.md). This code is NOT attested or approved for confidential production use.
 — Confidential AI Router (implementation repository)

**Status: IMPLEMENTATION CANDIDATE, NOT A VERIFIED CONFIDENTIAL PRODUCTION RELEASE.**

This is a fresh Rust/Axum + SQLite + React/Vite monorepo for the **new** 3apes platform. It is NOT a drop-in rewrite of the previous Mac app or the October MVP. Review and merge intentionally before pushing over any existing branch. The project implements a meaningful amount of the agreed account, billing, model-registry and inference design, and provides executable interfaces for running it. **The Intel TDX/HPKE attestation pipeline and confidential-browser session are still unimplemented, so inference is disabled by default.** Do not collect production customer payment or sensitive private prompts on the assumption of verified TEE confidentiality.

## Start here

1. [`docs/IMPLEMENTATION_STATUS.md`](docs/IMPLEMENTATION_STATUS.md) — exact implementation matrix and launch blockers.
2. [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) — the agreed system topology and architecture boundaries.
3. [`docs/SECURITY_AND_ATTESTATION.md`](docs/SECURITY_AND_ATTESTATION.md) — cryptographic design, real attestation verification requirements, fail-closed limitations.
4. [`docs/BILLING.md`](docs/BILLING.md) — one USD wallet, price snapshots, strict prepaid billing, recovery, caveats.
5. [`docs/API.md`](docs/API.md) — HTTP contract and examples.
6. [`docs/DEPLOYMENT.md`](docs/DEPLOYMENT.md) — build, image publication, Cloudflare, Phala, manual rollout.
7. [`docs/OPERATIONS.md`](docs/OPERATIONS.md) — monitoring, test/recovery plan, database retention and lost-volume risk.
8. [`docs/DECISIONS.md`](docs/DECISIONS.md) — agreed architecture decision log.
9. [`docs/RUST_GUIDE.md`](docs/RUST_GUIDE.md) — line-by-line commented Rust examples explaining what was implemented.

## Repository layout

```text
backend/
  src/{main,core,auth,models,billing,inference}.rs
  migrations/0001_init.sql
  Dockerfile
frontend/
  src/{App.tsx,api.ts,styles.css,main.tsx}
deploy/{compose.yaml,compose.local.yaml,.env.example}
.github/workflows/router-image.yml
scripts/{smoke.py,check_repository.sh}
tests/test_sqlite_invariants.py
docs/*.md
```

## Local development

Prerequisites: Rust stable, Node.js 22+, npm, SQLite runtime and optionally Docker.

```bash
# Terminal 1: initialize backend and first admin (development only)
cd backend
cp .env.example .env
# Edit .env. The backend does not automatically read the file.
set -a; source .env; set +a
# For first local boot, supply explicit admin credentials; remove after provisioning.
export BOOTSTRAP_ADMIN_EMAIL=admin@example.com
export BOOTSTRAP_ADMIN_PASSWORD='REPLACE_WITH_AT_LEAST_12_RANDOM_CHARACTERS'
cargo test
cargo run
```

```bash
# Terminal 2
cd frontend
cp .env.example .env.local
npm install
npm run build
npm run dev
```

Open `http://localhost:5173`. With `SIGNUP_ENABLED=false`, sign in as the bootstrapped admin. For local testing only, turn on signup temporarily to create demo accounts. The admin screen can grant credit, refresh the model catalog and configure model token caps and prices.

In the default environment, **inference requests are denied**. `INFERENCE_ENABLED=true` is an explicit local/development bypass; setting this does **not** implement quote validation, HPKE, zero retention, or any confidentiality guarantee. The public production release gate must stay closed until the missing security pieces are implemented and verified.

### Docker local demo

```bash
cp deploy/.env.example deploy/.env
# Fill dev-only secrets, then:
docker compose --env-file deploy/.env -f deploy/compose.local.yaml up --build -d
curl http://localhost:8080/healthz
```

Do not run `docker compose down -v` on an environment whose SQLite data must persist. Volume persistence does not equal backup.

## Scope boundaries

- **Implemented in source:** user credentials and isolated API keys, admin bootstrap, USD-nanodollar wallet, manual credit grants with idempotency, model discovery with stable aliases, versioned per-model pricing and markup/override rules, a chat handler, an OpenAI-style `/v1/chat/completions` route with text/tool-call passthrough and streaming, usage-derived settlement, startup reconciliation, basic React Chat/Models/API keys/Playground/Usage/Admin.
- **Not implemented:** actual Intel DCAP quote verification, signed release-manifest policy and browser pinning, HPKE browser-to-enclave transport, cookie PoP resumption, confidential inference provider attestation checks, Phala sealed KMS integration and secret rotation, multimodal Developer API routes, production payment processing, backup/recovery service, operational alerting and complete hardware/integration testing. These are **launch blockers for the full agreed product**.
- **Not claimed:** `https` alone does not attest a TDX workload; `INFERENCE_ENABLED=true` does not change this.

## Testing status

This artifact was generated without a Rust compiler or npm package access in the authoring runtime. Code and Docker builds **have not been compile-tested or run end-to-end here**. Python SQLite schema/invariant tests are included; use GitHub Actions and the repository check script to catch issues after upload. Do not interpret source presence as tested production readiness.

## User data

The website currently persists chat plaintext in SQLite and holds bearer tokens in browser sessionStorage. This is a development baseline, *not* the agreed confidential-browser design. The Developer API does not persist request prompt/response bodies in its application database, but this cannot prove the provider or infrastructure retain nothing. No billing data or user secrets should be committed to Git.
