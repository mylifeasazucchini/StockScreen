#!/usr/bin/env bash
# CI gate for StockScreen. Run from the repo root: ./scripts/ci.sh
# Fail fast on formatting, lints (warnings denied), and tests.
set -euo pipefail

echo "== fmt =="
cargo fmt --all -- --check

echo "== clippy =="
cargo clippy --workspace --all-targets -- -D warnings

echo "== test =="
cargo test --workspace

echo "== ci: all green =="
