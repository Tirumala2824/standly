#!/usr/bin/env bash
set -euo pipefail

API_URL="${STANDLY_API_URL:-http://127.0.0.1:8000}"
AI_URL="${STANDLY_AI_SERVICE_URL:-http://127.0.0.1:8001}"

COOKIE_JAR="$(mktemp)"
trap 'rm -f "$COOKIE_JAR"' EXIT

echo "[smoke] Checking ai-service health at $AI_URL/health"
curl -sf "$AI_URL/health" | grep -q '"ok"'

echo "[smoke] Checking backend-rs health and readiness at $API_URL"
curl -sf "$API_URL/api/health" | grep -q '"ok"'
READY_JSON="$(curl -sf "$API_URL/api/ready")"
echo "$READY_JSON" | grep -q '"database":"ok"'
echo "$READY_JSON" | grep -q '"ai_service":"ok"'

echo "[smoke] Logging in as demo CTO account"
curl -sf -c "$COOKIE_JAR" \
  -H "Content-Type: application/json" \
  -d '{"email":"cto@technova.example","passcode":"exec-cto"}' \
  "$API_URL/api/auth/login" | grep -q '"user"'

CSRF_TOKEN="$(awk '$6 == "standly_csrf" {print $7}' "$COOKIE_JAR")"
if [ -z "$CSRF_TOKEN" ]; then
  echo "[smoke] Failed to extract standly_csrf cookie"
  exit 1
fi

echo "[smoke] Verifying /api/auth/me"
curl -sf -b "$COOKIE_JAR" "$API_URL/api/auth/me" | grep -q 'cto@technova.example'

echo "[smoke] Listing and executing AI skills through backend-rs"
curl -sf -b "$COOKIE_JAR" "$API_URL/api/skills" | grep -q 'standup-extraction'
SKILL_OUT="$(curl -sf -b "$COOKIE_JAR" \
  -H "Content-Type: application/json" \
  -H "X-CSRF-Token: $CSRF_TOKEN" \
  -d '{"input":{"transcript":"Yesterday I finished API tests. Today I will deploy staging.","employee_name":"Rahul Sharma","known_names":["Rahul Sharma","Priya Nair"]}}' \
  "$API_URL/api/skills/standup-extraction/run")"
echo "$SKILL_OUT" | grep -q '"ok":true'

echo "[smoke] Checking standup data routes (daily report, brief, insights, dependency graph, ask-standly)"
curl -sf -b "$COOKIE_JAR" "$API_URL/api/reports/daily" | grep -q '"summary"'
curl -sf -b "$COOKIE_JAR" "$API_URL/api/reports/daily.md" | grep -q '# Standly daily brief'
curl -sf -b "$COOKIE_JAR" "$API_URL/api/insights" | grep -q '^\['
curl -sf -b "$COOKIE_JAR" "$API_URL/api/dependencies/graph" | grep -q '"edges"'

ASK_OUT="$(curl -sf -b "$COOKIE_JAR" \
  -H "Content-Type: application/json" \
  -H "X-CSRF-Token: $CSRF_TOKEN" \
  -d '{"question":"Who is blocked today?"}' \
  "$API_URL/api/voice/query")"
echo "$ASK_OUT" | grep -q '"lead"'
if echo "$ASK_OUT" | grep -q '"rust-fallback"'; then
  echo "[smoke] Unexpected rust-fallback when ai-service is running: $ASK_OUT"
  exit 1
fi

echo "[smoke] All multi-service smoke checks passed!"
