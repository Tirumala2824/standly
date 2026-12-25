# CLAUDE.md — Standly

Standly is an AI Scrum accountability agent. It calls engineers through **Bolna AI**, stores
their commitments/blockers/dependencies, and gives Tech Leads an actionable dashboard.
Source of truth for scope: `docs/PRD.md` (v2.0). Current state and gaps: `docs/IMPLEMENTATION_AUDIT.md`.
Architecture: `docs/ARCHITECTURE.md`. Work flow: `docs/WORKFLOW.md`. Demo: `docs/DEMO_SETUP.md`.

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
  webhooks.py                  auth (secret/HMAC + IP), dedupe on raw status, pull-verify, ingestion
  extraction.py                transcript -> structured update (Bolna fields, LLM, rules fallback)
  people.py                    entity resolution: full name > alias > unique first name, else ambiguous
  commitments.py               commitment memory, per-clause matching, verification, corrections
  dependencies.py              dependency edges, circular / one-way / ambiguous, graph
  blockers.py                  recurring blocker detection across days
  insights.py, reviews.py      persisted insights (stable ids, lifecycle) and lead decisions
  actions.py                   approval queue; approved questions/relays join the next call context
  broker.py                    teammates' asks in call context, promises
  reports.py                   daily team intelligence, scoped by day/RBAC/team
  privacy.py                   PII redaction, transcript retention, audit log
  demo.py                      STANDLY_MODE=demo call simulation through the real webhook path
backend/tests/                 pytest, one file per service
frontend/                      Next.js dashboard (app/, components/, lib/api.ts), e2e/ Playwright
seeds/seed.json                synthetic team + multi-day history (Rahul/Priya/Arjun scenario)
seeds/demo_scenarios.json      illustrative scripted transcripts for simulated calls
demo/run-demo.sh               reproducible demo stack (never reads .env, never calls Bolna)
```

## Commands
```bash
# backend
cd backend && python -m venv .venv && . .venv/bin/activate && pip install -r requirements.txt
python -m app.seed --reset               # create db + load seeds/seed.json
uvicorn app.main:app --reload --port 8000
pytest -q

# frontend
cd frontend && npm install && npm run dev   # next.config.mjs rewrites /api -> STANDLY_API_URL (build time)

# demo + browser tests
bash demo/run-demo.sh backend | frontend | test
```

## Non-negotiable product rules (from PRD)
1. Every generated insight must cite its source updates (`evidence` field). No uncited insight.
2. Never assume a mention of another employee is a dependency. Mark one-way or ambiguous links `uncertain`.
3. Never evaluate employee performance or recommend discipline. No such field, prompt, or insight type may exist.
4. Reported completion ≠ verified completion. Store `verified` separately; default `false`.
5. Human review is required for consequential recommendations; alerts are advisory only.
6. Calls respect `consent` and the calling window (`calling_window_start/end`, IST by default). Reject otherwise.
7. Webhooks must be authenticated (the shared-secret header Bolna sends, or our own HMAC signature, plus
   Bolna's source IPs when configured), re-verified against Bolna's Get Execution API when a key is set, and
   deduplicated (event id, else execution id + raw provider status). Bolna does not HMAC-sign its webhooks.
   Only `completed` is processed; `call-disconnected` arrives first and is not final.
9. Demo mode never contacts Bolna and labels every call `simulated`. Never present simulated or seeded data as live.
8. API keys come from environment variables only. `.env` is git-ignored. Never log transcripts' PII beyond what the report needs.

## Coding conventions
- Routes stay thin; logic lives in `services/`. Services are pure-ish and take a `sqlite3.Connection`.
- Type hints everywhere in Python; pydantic models for all I/O.
- Keep LLM output validated: parse JSON, validate against `schemas.ExtractedUpdate`, fall back to rules on failure.
- Frontend: Server Components by default; client components only for forms and interactivity; one fetch helper in `lib/api.ts`; no global state library.
- Commit style: `type(scope): summary` (feat, fix, test, docs, chore).

## Definition of done for any change
- `pytest -q` green, new behaviour covered by a test written first.
- `npm run typecheck && npm run build` succeed if frontend touched; run `bash demo/run-demo.sh test` for flow changes.
- PRD success criteria in §12 still hold after the change.
- No secrets committed (`git diff --cached | grep -iE "api[_-]?key|secret|token"` is empty).

## Out of scope (PRD §9) and never
Billing, multi-tenant, Jira/GitHub/Slack integrations and a scheduling engine are out of scope until
`docs/MVP_PLAN.md` decisions are taken. Performance scoring, rankings and sentiment on employees are never built.
