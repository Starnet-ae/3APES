#!/usr/bin/env bash
# Mac/Linux baseline checks. Run from any working directory.
set -euo pipefail
cd "$(dirname "$0")/.."

for required in python3 cargo rustc node npm; do
  if ! command -v "$required" >/dev/null 2>&1; then
    echo "Missing required tool: $required" >&2
    echo 'Install the Rust toolchain and Node.js before running the baseline checks.' >&2
    exit 2
  fi
done

echo '== Rust toolchain =='
rustc --version
cargo --version

echo '== SQLite schema/accounting invariant tests =='
python3 -m unittest discover -s tests -v

echo '== Rust typecheck =='
cargo check --manifest-path backend/Cargo.toml

echo '== Rust unit and integration tests =='
cargo test --manifest-path backend/Cargo.toml --all-targets

echo '== Frontend typecheck/build =='
(
  cd frontend
  if [ -f package-lock.json ]; then
    npm ci --no-audit --no-fund
  else
    npm install --no-audit --no-fund
  fi
  npm run build
)

echo '== Git-tracked secret scan =='
if git rev-parse --is-inside-work-tree >/dev/null 2>&1; then
  tracked=$(git ls-files | grep -E '(^|/)(\.env|.*\.db|.*\.key|.*\.pem)$' || true)
  if [ -n "$tracked" ]; then
    printf 'Potentially sensitive tracked files:\n%s\n' "$tracked" >&2
    exit 3
  fi
fi

echo 'PASS: basic application checks. This does NOT verify TDX, HPKE, Phala ACI or billing end-to-end.'
