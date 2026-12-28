# 3apes V3 — PAP / all-model catalog / existing CVM

**Not production-ready.** This extends the previously delivered V2 archive based on the November 26 Q&A. It is not a patch against the actual GitHub checkout. The archive contains integrated candidate code for browser attestation/HPKE/PoP, live PAP inference, shared prepaid billing and administration, plus local mock mode. Actual provider contracts and hardware validation remain blockers. The user validated the pre-refactor local baseline; this structural refactor requires fresh compilation and integration tests. See [status](docs/IMPLEMENTATION_STATUS.md), [65-checkpoint matrix](docs/QA_ACCEPTANCE.md), [security](docs/SECURITY.md), [billing](docs/BILLING.md) and [release checklist](docs/RELEASE_CHECKLIST.md).

## V3 decisions and existing-CVM workflow

PAP is the only live inference and discovery transport. All entries from the confidential `tee=true&zdr=true` catalog are shown, with no fixed model whitelist in source. Only approved chat routes can execute; catalog discovery is not automatic paid activation. New metadata fingerprints, model-specific session pins, an insert-only bulk activation operation and additive migration 0003 implement this distinction. See [PAP and existing CVM](docs/PAP_AND_EXISTING_CVM.md) for exact operator instructions. No VM access or production deployment was performed.

## Local mock: safe first run

Requirements: Rust stable, Node 22+, Python 3.11+, Git. No provider key needed. Use a fresh database. Terminal 1:

```sh
cd backend
cp .env.example .env
# Set a unique disposable bootstrap admin password in .env
cargo run
```

Terminal 2:

```sh
cd frontend
cp .env.example .env.local
npm install
npm run dev
```

Open http://localhost:5173. Log in as bootstrap admin, grant test credits in Admin, select mock chat, generate a disposable API key, and use Models/Chat/Playground/Usage. Local dev uses loopback only and has no confidential-channel claims. Do not expose it publicly. `docker compose -f deploy/compose.local.yaml up --build` is an alternative backend launch. For developer API tests use `/v1/models`, `/v1/chat/completions`, `/v1/usage` with Bearer API key; send `Idempotency-Key` for intentional retry deduplication. Website session credentials are not API keys.

## Run tests before pushing or deployment

```sh
python3 scripts/test_schema.py
python3 scripts/test_v2.py
python3 scripts/test_v3.py
python3 scripts/test_provider_policy.py
python3 scripts/test_usage_attribution.py
python3 -m pip install cryptography
python3 scripts/test_protocol.py
cargo test --locked --manifest-path backend/Cargo.toml
python3 scripts/test_api.py
(cd frontend && npm ci && npm run build)
```

The user validated the local V3 and usage-attribution baseline before this refactor. The refactor passed the standalone SQLite and Python/Node protocol tests; fresh Rust and full frontend compilation are required on the Mac. CI uses reviewed Cargo.lock and package-lock.json with locked builds. No automatic production deployment. Use separate branch, compare old source and migrations, never force push or overwrite existing production data. For example:

```sh
git switch -c 3apes-v3-candidate
# Copy reviewed archive contents into the checkout. Inspect collisions and stale V1 files.
git add .
git diff --cached --stat
git commit -m "Add 3apes V3 acceptance candidate"
git push -u origin 3apes-v3-candidate
```

## Hardware-test preparation (not a production launch)

1. Select and independently review the real PAP release, download its Linux amd64 binary and put it at `backend/vendor/pap` (not shipped). Verify release provenance and checksum out of band. Create an offline Ed25519 key on a trusted offline machine, derive public SPKI DER and hex. Never transfer private signer to repo, CI, frontend or CVM. Build using public pin and reviewed SHA:

```sh
docker build -f backend/Dockerfile.hardware \
  --build-arg THREEAPES_RELEASE_SIGNER_HEX="$SIGNER_PUBLIC_DER_HEX" \
  --build-arg PAP_SHA256="$REVIEWED_PAP_SHA256" \
  -t 3apes-hardware-candidate backend
```

2. Deploy reviewed image to real Phala dstack CVM for measurement capture; establish exact workload/image identity independently. Sign release manifest with `scripts/manifest.py sign manifest.json offline.pem manifest.sig` on offline machine. Required JSON fields: `protocol` = `3apes-release-v1`, `image_digest` = `sha256:<64 lowercase hex>`, `mrtd`, `rtmr0` ... `rtmr3` = 96 lowercase hex each, `not_before` and `not_after` Unix seconds, `debug_allowed` = false, `tcb_status` = `UpToDate`, `revocation_epoch` integer. Do not sign fabricated or blindly copied measurements.
3. Sign a separate revocation payload via `python3 scripts/sign_revocations.py payload.json offline.pem revocations.json`. Payload fields: `protocol` = `3apes-revocations-v1`, `epoch`, `not_before`, `not_after` (max 24h window), `revoked_image_digests` array. Publish matching signed envelope as guest `/run/release/revocations.json` and frontend `/.well-known/3apes-revocations.json`. Refresh before expiry, atomically publish, never roll epochs backward. No automated signer, offline key remains offline. Configure minimum epoch in both builds/operator policy.
4. Use `deploy/compose.hardware.yaml` with approved digest, guest public release directory and guest secret directory. Actual attestation-gated release, sealed disk, dstack socket permissions and measured in-guest TLS ingress must be selected and tested. No public raw backend port is published. Use `frontend/.env.hardware.example` public signer pin, secure mode, actual HTTPS domain; deploy Vite `dist` to Cloudflare Pages only after full browser build/verification.
5. Live test requires signed `provider-policy.json` and detached Ed25519 `provider-policy.sig` in guest release directory. Use the new `3apes-provider-policy-v2` schema documented in [PAP and existing CVM](docs/PAP_AND_EXISTING_CVM.md). V1 policies are rejected. Sign only after provider enforcement and evidence approval. Default LIVE_PROVIDER=false, DEVELOPER_TLS_INSIDE_TDX=false. Enable live only for isolated synthetic tests once real PAP/receipt/schema/policy verified, never real credit. Actual per-upstream verification remains incomplete.
6. Follow the [release checklist](docs/RELEASE_CHECKLIST.md). The production compose and production binary mode are intentionally blocked. Do not disable the gate to make a deployment green.

## Source map

See [five-layer code review map](docs/CODE_MAP.md) and [local regression and release handoff](docs/LOCAL_REGRESSION.md). Rust startup and routing are separated from domain code; usage reporting is separate from wallet mutation. React pages, reusable components and the workspace hook replace the monolithic App. Existing migrations 0001–0004 and crypto modules are unchanged.

No new scope for automated routing, agents/MCP execution, online payments, mandatory MFA, non-chat endpoints, PostgreSQL or automatic external backups. No secrets or provider signing keys included.
