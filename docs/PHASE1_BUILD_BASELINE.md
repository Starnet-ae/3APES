# Phase 1: establish a tested 3apes-next baseline

## Objective

This checkpoint starts the implementation sequence from the architecture Q&A.
It **does not** implement or claim verified confidential inference.
Keep your original MVP in a different folder, and work on the `next` branch.

## What this checkpoint changes

1. GitHub Actions now tests `next`, `main`, and pull requests into those branches. Previously the workflow only triggered for pushes to `main`.
2. Separate CI jobs check Rust compilation and tests, SQLite accounting invariants, and the React/TypeScript build.
3. Container-image publication remains restricted to successful pushes to `main`. Publication is **not** an attested release or production deployment.
4. `scripts/check_repository.sh` runs the same baseline checks on macOS and Linux, with explicit tool prerequisites and without silently formatting code.
5. The 65-item architecture Q&A and its implementation audit are included under `docs/` for traceability.

## Run locally on your Mac

```bash
cd ~/Documents/3apes-next
bash scripts/check_repository.sh
```

If you extracted this archive with an extra `3apes-next` nesting level, run it from the inner folder containing `backend`, `frontend`, and `scripts`.

Required: `rustc`, `cargo`, `node`, `npm`, `python3`. If missing, install the official Rust toolchain (`https://rustup.rs`) and Node.js LTS. On a Mac with Homebrew, `brew install rustup-init node` may be possible, but confirm the current Homebrew instructions rather than assuming.

After the first successful dependency resolution, commit the newly generated `backend/Cargo.lock` and `frontend/package-lock.json` for more reproducible future builds. The current scaffold did not supply lockfiles. Once the initial Rust sources are formatted (`cargo fmt --manifest-path backend/Cargo.toml --all`), enable a strict format check in CI. Do not claim the build is reproducible yet.

## On GitHub

Work from the `next` branch. Push your changes and open the **Actions** tab. The workflow **Verify 3apes Next** should show:

- `sqlite-invariants`: Python tests for schema-level constraints, not Rust handler tests.
- `rust-backend`: `cargo check` and `cargo test --all-targets`.
- `frontend`: `npm run build` after installing dependencies.
- `image`: skipped on `next`. Only runs for `main` after checks pass, and does not deploy.

If the Rust or React job fails, capture the first actual compiler error and fix it before integrating the attestation module.

## Evidence from this sandbox checkpoint

- Five existing SQLite invariant tests passed.
- Python support scripts compile.
- No Rust toolchain was present; Rust compilation and Rust tests were **not** run.
- No downloaded npm dependencies were present; frontend build was **not** verified. Running global `tsc` without React type packages produced expected missing-module errors.
- This checkpoint has not accessed your Mac, GitHub or Phala VM.

## Next checkpoint (P0): Phala trust chain in Rust

1. Read and fix the dependency/build output, establishing a known-good codebase.
2. Implement independent gateway quote/nonce/measurement verification, an approved identity/KMS custody policy, and binding to the actual connection.
3. Require acceptable verified upstream routing **before** a plaintext prompt is dispatched.
4. Check each ACI Ed25519 receipt, request/response integrity, upstream session evidence and its claim limits. Fail closed or enter an explicit unresolved state when checks cannot be performed.
5. Run positive and negative tests (invalid quote, expired keys, TLS mismatch, swapped receipt, unknown GPU/software/weights claims) before any production privacy claim.

Do not assume that a signed receipt after inference can prevent an earlier disclosure to an unapproved upstream. Enforce pre-inference routing controls as well.

## Production blockers unchanged

`INFERENCE_ENABLED=true` enables provider calls but **does not** enable TDX attestation or HPKE; keep production confidential traffic disabled. The browser-to-router HPKE/PoP design, full Phala ACI verification, KMS release, audited financial reconciliation and disaster recovery remain unfinished.
