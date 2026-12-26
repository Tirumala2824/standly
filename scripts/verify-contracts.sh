#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

echo "==> Exporting Rust OpenAPI contract..."
(cd backend-rs && cargo run --quiet --bin export-openapi -- ../contracts/openapi.json)

echo "==> Regenerating frontend TypeScript types..."
npm --prefix frontend run generate:types

echo "==> Checking for OpenAPI or generated TypeScript drift..."
git diff --exit-code -- contracts/openapi.json frontend/lib/generated/openapi.ts

echo "==> Verifying Rust <-> Python ai-service schema parity..."
PYTHON_BIN="${PYTHON_BIN:-python3}"
"$PYTHON_BIN" scripts/verify_ai_contract.py

echo "All contract checks passed with zero drift."
