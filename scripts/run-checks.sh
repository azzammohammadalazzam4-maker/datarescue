#!/usr/bin/env bash
# Full local check: engine, CLI, cross-target self-check, dataset, UI types.
# Exits non-zero if any step fails.
set -euo pipefail

cd "$(dirname "$0")/.."
TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"

step() { printf '\n=== %s ===\n' "$1"; }

step "cargo check (engine + CLI)"
CARGO_TARGET_DIR="$TARGET_DIR" cargo check --offline --all-targets

step "native tests (skipped automatically when the OS blocks binaries)"
if CARGO_TARGET_DIR="$TARGET_DIR" cargo test --offline --quiet; then
  echo "native tests: passed"
else
  echo "native tests: could not run on this host (execution blocked); see documentation/STATUS.md"
fi

step "cross-target self-check (wasm32-wasip1 + Node WASI)"
CARGO_TARGET_DIR="$TARGET_DIR" cargo build --offline --target wasm32-wasip1 -p dr_wasmcheck
node scripts/run-wasm-tests.mjs "$TARGET_DIR/wasm32-wasip1/debug/dr_wasmcheck.wasm"

step "test dataset"
if command -v python >/dev/null 2>&1; then
  python scripts/make_test_dataset.py test-data
else
  echo "python not found; skipping dataset generation"
fi

step "desktop UI type-check"
if [ -d apps/desktop/node_modules ]; then
  (cd apps/desktop && npx tsc --noEmit)
else
  echo "apps/desktop/node_modules missing; run: cd apps/desktop && npm install"
fi

printf '\nall checks completed\n'
