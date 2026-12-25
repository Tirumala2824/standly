#!/usr/bin/env bash
# Reproducible Standly demo stack. Never reads backend/.env and never contacts Bolna.
#   demo/run-demo.sh backend     seed a fresh demo DB and serve the API   (default port 8010)
#   demo/run-demo.sh frontend    build the dashboard against that API     (default port 3010)
#   demo/run-demo.sh test        run the Playwright walkthrough (CAPTURE=1 for screenshots, VIDEO=1 to record)
# Ports: API_PORT / WEB_PORT. The demo clock is pinned to Fri 18 Dec 2026, 10:30 IST.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
API_PORT="${API_PORT:-8010}"
WEB_PORT="${WEB_PORT:-3010}"
PY="$ROOT/backend/.venv/bin/python"; [ -x "$PY" ] || PY="$ROOT/backend/.venv/Scripts/python.exe"

case "${1:-}" in
  backend)
    cd "$ROOT/backend"
    export STANDLY_SKIP_DOTENV=1 STANDLY_MODE=demo STANDLY_DEMO_NOW="${STANDLY_DEMO_NOW:-2026-12-18T10:30:00+05:30}"
    export STANDLY_DB_PATH="${STANDLY_DB_PATH:-demo/output/demo.db}" CORS_ORIGINS="http://localhost:$WEB_PORT"
    export STANDLY_SESSION_SECRET="${STANDLY_SESSION_SECRET:-$("$PY" -c 'import secrets; print(secrets.token_hex(24))')}"
    mkdir -p "$ROOT/demo/output"
    "$PY" -m app.seed --reset
    exec "$PY" -m uvicorn app.main:app --port "$API_PORT"
    ;;
  frontend)
    cd "$ROOT/frontend"
    # Rewrites are resolved at build time, so the API URL must be set for the build.
    export STANDLY_API_URL="http://localhost:$API_PORT"
    npm run build
    exec npx next start -p "$WEB_PORT"
    ;;
  test)
    cd "$ROOT/frontend"
    STANDLY_WEB_URL="http://localhost:$WEB_PORT" exec npx playwright test
    ;;
  *)
    sed -n '2,8p' "$0"; exit 1 ;;
esac
