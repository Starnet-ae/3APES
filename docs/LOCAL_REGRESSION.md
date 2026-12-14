# Local regression and release handoff — December 14, 2026

## Baseline confirmed by the user

Before this refactor: Rust compiled, 9 Rust tests passed, schema/V2/V3/provider/attribution tests passed, mock HTTP integration and AES-GCM frame-format tests passed, React production build passed, and all local UI acceptance checks including attribution were reported successful. The critical HPKE dependency was updated to 1.7.5; the lockfiles were included in the source upload. This does not validate a modified binary or production security.

## After applying this refactor

Use the existing `~/Desktop/3apes/3apes-v3` folder. Stop both services before installing. Preserve `.env`, `.env.local`, the test database and any existing release files. Never upload or commit secrets, signing keys, personal data or live balances. The supplied examples contain placeholders only. The actual source package is missing real environment files by design.

From the V3 root, run:

```sh
(cd backend && cargo fmt --all && cargo check --all-targets --locked && cargo test --all-targets --locked)
(cd frontend && npm ci && npm run format && npm run build)
python3 scripts/test_schema.py
python3 scripts/test_v2.py
python3 scripts/test_v3.py
python3 scripts/test_provider_policy.py
python3 scripts/test_usage_attribution.py
python3 scripts/test_protocol.py
python3 scripts/test_api.py
```

The commands use locked dependency versions. Prettier is already pinned in the uploaded npm lockfile. Run every command and report failures; do not skip checks or change dependency versions to make the build pass. Install Python `cryptography` in an isolated environment if not already available. The API test starts a fresh temporary test DB and a loopback mock server. The migration scripts also use temporary databases.

Start the app with the existing local mock environment:

```sh
# Terminal 1
cd ~/Desktop/3apes/3apes-v3/backend
cargo run --locked
# Terminal 2
cd ~/Desktop/3apes/3apes-v3/frontend
npm run dev -- --host localhost --port 5173 --strictPort
```

Open http://localhost:5173. Check login/admin visibility, existing wallet, chat create/rename/delete, mock streaming and persistence, key creation/hiding/revocation, external API success then rejection, Playground, Usage source/key filters and totals, logout and login again. Use only synthetic test messages. Confirm zero reservations after settled calls and that no new records are charged for rejected keys. Confirm the full 3apes welcome branding still appears. Use a private disposable API key, never paste it into chat.

## Security review and acceptance still outstanding

- `@hpke/core` is pinned to 1.7.5. The earlier critical nonce-reuse finding is cleared in the user's previous audit; rerun `npm audit` and `npm audit --omit=dev` now. Do not use `npm audit fix --force`. Do not treat absence of an advisory as proof of security.
- `@phala/dcap-qvl` remains 0.7.4; the `elliptic` advisory GHSA-848j-6mx2-7j84 concerns signature generation. Application source uses WebCrypto for its PoP signature and Phala's verifier for quote verification; the bundled dependency's exact reachable paths still need a review. No claim of non-exploitability. See https://github.com/advisories/GHSA-848j-6mx2-7j84 and https://github.com/Phala-Network/dcap-qvl.
- The existing `vm` externalization warning comes through crypto-browserify / parse-asn1. Phala documents browser polyfills, but that does not establish this exact dependency graph works. Test real positive and negative quote fixtures in Chromium and Safari on the production Vite bundle, including CRL, expiry, TCB, debug, manifest, nonce and report-data checks. No fallback or polyfill that disables a verification path. Inspect browser console/network and fail closed on any error. See https://www.npmjs.com/package/@phala/dcap-qvl.
- The existing ~1.4 MB build bundle is a performance issue; code splitting can be tested separately after the secure verifier path is known to work. Do not remove cryptography from the bundle merely to quiet warnings.
- Actual PAP attestation/receipts, provider-enforced metering ceilings, browser-to-Rust HPKE, secure sessions, secret release, sealed storage, restart/rollback and live billing are still hardware acceptance blockers. Keep production gate intact. Follow PAP_AND_EXISTING_CVM.md, SECURITY.md and RELEASE_CHECKLIST.md.

## GitHub handoff

After local regression, commit a reviewed candidate branch to the existing Starnet-ae/3APES history, not a fresh unrelated repository or force push. Use a separate checkout/worktree for the candidate, never overwrite uncommitted `3apes-next-git` work. Review the candidate file list and staged diff; preserve both dependency lockfiles. Exclude actual env files, databases, private keys, target, dist and node_modules. CI uses locked builds and `npm ci`, builds the ordinary candidate image, and does not deploy automatically or supply a production signer. Hardware candidate build separately requires reviewed PAP and public signer pins. Production remains blocked.
