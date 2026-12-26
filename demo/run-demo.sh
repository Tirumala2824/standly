#!/usr/bin/env bash
# Reproducible Standly demo stack (backend-rs + ai-service). Never reads .env and never contacts Bolna.
#   demo/run-demo.sh backend     seed a fresh demo DB and serve ai-service + backend-rs (default port 8010)
#   demo/run-demo.sh frontend    build the dashboard against that API                   (default port 3010)
#   demo/run-demo.sh test        run the Playwright walkthrough (CAPTURE=1 for screenshots, VIDEO=1 to record)
# Ports: API_PORT / AI_PORT / WEB_PORT. The demo clock is pinned to Fri 18 Dec 2026, 10:30 IST.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
API_PORT="${API_PORT:-8010}"
AI_PORT="${AI_PORT:-8011}"
WEB_PORT="${WEB_PORT:-3010}"
PY="$ROOT/ai-service/.venv/bin/python"
[ -x "$PY" ] || PY="$ROOT/ai-service/.venv/Scripts/python.exe"
[ -x "$PY" ] || PY="python3"

case "${1:-}" in
  backend)
    mkdir -p "$ROOT/demo/output"
    DB_PATH="${STANDLY_DB_PATH:-$ROOT/demo/output/demo.db}"
    rm -f "$DB_PATH" "${DB_PATH}-wal" "${DB_PATH}-shm"

    INTERNAL_TOKEN="${STANDLY_INTERNAL_TOKEN:-$("$PY" -c 'import secrets; print(secrets.token_hex(16))')}"
    SESSION_SECRET="${STANDLY_SESSION_SECRET:-$("$PY" -c 'import secrets; print(secrets.token_hex(24))')}"

    AI_PID=""
    API_PID=""
    cleanup() {
      if [ -n "$API_PID" ] && kill -0 "$API_PID" 2>/dev/null; then
        kill "$API_PID" 2>/dev/null || true
        wait "$API_PID" 2>/dev/null || true
      fi
      if [ -n "$AI_PID" ] && kill -0 "$AI_PID" 2>/dev/null; then
        kill "$AI_PID" 2>/dev/null || true
        wait "$AI_PID" 2>/dev/null || true
      fi
    }
    trap cleanup EXIT INT TERM

    (
      cd "$ROOT/ai-service"
      export STANDLY_MODE=demo
      export STANDLY_INTERNAL_TOKEN="$INTERNAL_TOKEN"
      export OPENAI_API_KEY=""
      exec "$PY" -m uvicorn app.main:app --host 127.0.0.1 --port "$AI_PORT"
    ) &
    AI_PID=$!

    ai_ready=0
    for _ in $(seq 1 60); do
      if curl -sf "http://127.0.0.1:$AI_PORT/health" > /dev/null; then
        ai_ready=1
        break
      fi
      sleep 0.5
    done
    if [ "$ai_ready" -ne 1 ]; then
      echo "ai-service failed to become healthy on port $AI_PORT" >&2
      exit 1
    fi

    BIN="$ROOT/backend-rs/target/release/standly-api"
    if [ ! -x "$BIN" ]; then
      BIN="$ROOT/backend-rs/target/debug/standly-api"
    fi
    if [ ! -x "$BIN" ]; then
      cargo build --manifest-path "$ROOT/backend-rs/Cargo.toml"
      BIN="$ROOT/backend-rs/target/debug/standly-api"
    fi

    cd "$ROOT/backend-rs"
    export STANDLY_MODE=demo
    export STANDLY_DEMO_NOW="${STANDLY_DEMO_NOW:-2026-12-18T10:30:00+05:30}"
    export STANDLY_BIND_ADDR="127.0.0.1:$API_PORT"
    export STANDLY_DB_PATH="$DB_PATH"
    export STANDLY_SEEDS_DIR="$ROOT/seeds"
    export STANDLY_AI_SERVICE_URL="http://127.0.0.1:$AI_PORT"
    export STANDLY_INTERNAL_TOKEN="$INTERNAL_TOKEN"
    export STANDLY_SESSION_SECRET="$SESSION_SECRET"
    export STANDLY_LOGIN_RATE_LIMIT="${STANDLY_LOGIN_RATE_LIMIT:-120}"
    export CORS_ORIGINS="http://localhost:$WEB_PORT"
    export BOLNA_API_KEY=""
    export BOLNA_AGENT_ID=""
    export BOLNA_FROM_NUMBER=""
    "$BIN" &
    API_PID=$!
    wait "$API_PID"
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
