# CLAUDE.md — Standly

Standly is an AI Scrum accountability agent. It calls engineers through **Bolna AI**, stores
their commitments/blockers/dependencies, and gives Tech Leads an actionable dashboard.
Source of truth for scope: `docs/PRD.md` (v2.0). Current state and gaps: `docs/IMPLEMENTATION_AUDIT.md`.
Architecture: `docs/ARCHITECTURE.md`. Work flow: `docs/WORKFLOW.md`. Demo: `docs/DEMO_SETUP.md`.

## Stack
- Primary API (`backend-rs/`): Rust (Axum 0.7, Tokio, SQLx, SQLite WAL), Argon2id, ChaCha20-Poly1305, `tracing`
- AI & Skills Microservice (`ai-service/`): Python 3.12+, FastAPI, Pydantic v2, modular `Skill` runtime (`execute()` on `/internal/skills/{skill_id}/execute`)
- Frontend (`frontend/`): Next.js 16.5.3 (App Router, TypeScript), plain CSS, runtime `/api/[...path]` proxy reading `STANDLY_API_URL`, CSRF-protected mutations
- Connectors (`backend-rs/src/connectors/`): Modular trait-based plugins for Bolna Voice, Slack, GitHub, Linear/Jira, and Generic Outbound Webhook
- Legacy Backend (`backend/`): Preserved Python 3.11+ FastAPI prototype (SQLite stdlib, pydantic v2, httpx, pytest) used by `demo/run-demo.sh`

## Layout
```
backend-rs/src/main.rs         Axum server entrypoint and startup checks
backend-rs/src/lib.rs          App router assembly, middleware, and state init
backend-rs/src/config.rs       Env-driven settings + production secret validation
backend-rs/src/ai_client.rs    Internal HTTP client for ai-service (X-Standly-Internal-Token)
backend-rs/src/auth/           Argon2id + scrypt upgrade, DB-backed sessions, RBAC
backend-rs/src/connectors/     Trait-based Connector registry + ChaCha20-Poly1305 crypto
backend-rs/src/routes/         HTTP routes (auth, accounts, connectors, skills, data, calls, webhooks, demo, me)
backend-rs/tests/              Rust integration tests (auth, RBAC, routes, mock AI fallbacks)
ai-service/app/main.py         FastAPI internal AI & Skills microservice
ai-service/app/routes/         /internal/skills/{skill_id}/execute and /internal/intelligence/extract
ai-service/app/skills/         Skill base class (metadata + synchronous execute()) & 7 built-in skills
ai-service/app/services/       Extraction, commitment matching, dependency detection, blocker clustering, Ask Standly
ai-service/tests/              pytest suite for skills and intelligence routes
frontend/                      Next.js 16.5.3 dashboard (app/, components/, lib/api.ts, app/api/[...path]/route.ts)
backend/                       Preserved legacy Python FastAPI prototype (routes/, services/, tests/)
scripts/smoke-multi-service.sh End-to-end API smoke test against backend-rs + ai-service
seeds/seed.json                Synthetic team + multi-day history (Rahul/Priya/Arjun scenario)
seeds/demo_scenarios.json      Illustrative scripted transcripts for simulated calls
demo/run-demo.sh               Reproducible demo stack (never reads .env, never calls Bolna)
```

## Commands
```bash
# Primary Rust API (backend-rs)
cd backend-rs && cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test
cd backend-rs && STANDLY_MODE=demo cargo run

# Python AI & Skills Microservice (ai-service)
cd ai-service && python -m venv .venv && . .venv/bin/activate && pip install -r requirements-dev.txt
uvicorn app.main:app --reload --port 8001
ruff check app && mypy --ignore-missing-imports app && pip-audit -r requirements.txt && pytest -q

# Frontend (Next.js 16.5.3 — runtime STANDLY_API_URL proxy via app/api/[...path]/route.ts)
cd frontend && npm ci && npm run dev
cd frontend && npm run lint && npm run typecheck && npm run build

# Legacy Python backend & demo walkthrough
cd backend && pytest -q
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
- `backend-rs`: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, and `cargo test` green.
- `ai-service`: `ruff check app`, `mypy --ignore-missing-imports app`, `pip-audit -r requirements.txt`, and `pytest -q` green.
- `frontend`: `npm run lint && npm run typecheck && npm run build` succeed if frontend touched; run `bash demo/run-demo.sh test` for flow changes.
- PRD success criteria in §12 still hold after the change.
- No secrets committed (`git diff --cached | grep -iE "api[_-]?key|secret|token"` is empty).

## Out of scope (PRD §9) and never
Billing, multi-tenant isolation, and an automated daily calling scheduler are out of scope until
`docs/MVP_PLAN.md` decisions are taken. Performance scoring, rankings, and sentiment on employees are never built.
