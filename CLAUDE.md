# CLAUDE.md — Standly

Standly is an AI Scrum accountability agent. It calls engineers through **Bolna AI**, stores
their commitments/blockers/dependencies, and gives Tech Leads an actionable dashboard.
Source of truth for scope: `docs/PRD.md` (v2.0, workshop prototype). Work flow: `docs/WORKFLOW.md`.

## Stack
- Backend: Python 3.11+, FastAPI, SQLite (stdlib `sqlite3`), pydantic v2, httpx, pytest
- Voice: Bolna AI (one configured agent, dynamic per-employee context via `services/bolna_client.py`)
- Frontend: Next.js 14 (App Router, TypeScript), plain CSS modules (no UI kit for the prototype)
- LLM: Bolna-configured LLM is reused for extraction when available; rule-based extraction is the fallback and always runs first

## Layout
```
backend/app/main.py            FastAPI app factory, router wiring
backend/app/db.py              SQLite connection + schema init
backend/app/schemas.py         pydantic request/response models
backend/app/config.py          env-driven settings (never hard-code keys)
backend/app/routes/            HTTP routes (thin: validate, call services, return)
backend/app/services/          business logic (no HTTP in here)
  bolna_client.py              outbound call + context payload builder
  webhooks.py                  auth (secret/HMAC + IP), dedupe, pull-verify, call-result ingestion
  reviews.py                   Tech Lead accept/dismiss/defer on insights (labelled data)
  extraction.py                transcript -> structured update (rules first, LLM second)
  commitments.py               commitment memory + status transitions
  dependencies.py              cross-employee circular / one-way dependency detection
  blockers.py                  recurring blocker detection across days
  reports.py                   daily team intelligence + evidence references
backend/tests/                 pytest, one file per service
frontend/                       Next.js dashboard (app/, components/, lib/api.ts)
seeds/seed.json                sample team + multi-day history (Rahul/Priya scenario)
```

## Commands
```bash
# backend
cd backend && python -m venv .venv && . .venv/bin/activate && pip install -r requirements.txt
python -m app.seed                       # create db + load seeds/seed.json
uvicorn app.main:app --reload --port 8000
pytest -q

# frontend
cd frontend && npm install && npm run dev   # next.config.mjs rewrites /api -> :8000
```

## Non-negotiable product rules (from PRD)
1. Every generated insight must cite its source updates (`evidence` field). No uncited insight.
2. Never assume a mention of another employee is a dependency. Mark one-way or ambiguous links `uncertain`.
3. Never evaluate employee performance or recommend discipline. No such field, prompt, or insight type may exist.
4. Reported completion ≠ verified completion. Store `verified` separately; default `false`.
5. Human review is required for consequential recommendations; alerts are advisory only.
6. Calls respect `consent` and the calling window (`calling_window_start/end`, IST by default). Reject otherwise.
7. Webhooks must be authenticated (HMAC signature, or the shared-secret header Bolna sends, plus Bolna's
   source IPs when configured), re-verified against Bolna's Get Execution API when a key is set, and
   deduplicated (event id, else execution id + status). Bolna does not HMAC-sign its webhooks.
8. API keys come from environment variables only. `.env` is git-ignored. Never log transcripts' PII beyond what the report needs.

## Coding conventions
- Routes stay thin; logic lives in `services/`. Services are pure-ish and take a `sqlite3.Connection`.
- Type hints everywhere in Python; pydantic models for all I/O.
- Keep LLM output validated: parse JSON, validate against `schemas.ExtractedUpdate`, fall back to rules on failure.
- Frontend: Server Components by default; client components only for forms and interactivity; one fetch helper in `lib/api.ts`; no global state library.
- Commit style: `type(scope): summary` (feat, fix, test, docs, chore).

## Definition of done for any change
- `pytest -q` green, new behaviour covered by a test written first.
- `npm run build` succeeds if frontend touched.
- PRD success criteria in §12 still hold after the change.
- No secrets committed (`git diff --cached | grep -iE "api[_-]?key|secret|token"` is empty).

## Things not to build in the workshop (PRD §9 out of scope)
Auth/billing, multi-tenant, Jira/GitHub/Slack integrations, scheduling engine, performance scoring.
