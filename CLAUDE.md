# CLAUDE.md — Standly

Standly is an AI Scrum accountability agent. It calls engineers through **Bolna AI**, stores
their commitments/blockers/dependencies, and gives Tech Leads an actionable dashboard.
Source of truth for scope: `docs/PRD.md` (v2.0). Current state and gaps: `docs/IMPLEMENTATION_AUDIT.md`.
Architecture: `docs/ARCHITECTURE.md`. Work flow: `docs/WORKFLOW.md`. Demo: `docs/DEMO_SETUP.md`.

## Stack
- Primary API & Orchestration (`backend-rs/`): Rust (Axum 0.7, Tokio, SQLx, SQLite WAL / Postgres-ready), Argon2id, ChaCha20-Poly1305 connector secret encryption, `tracing`
- AI & Skills Microservice (`ai-service/`): Python 3.12+, FastAPI, Pydantic v2, modular `Skill` runtime (`execute()` + `/internal/skills/{skill_id}/execute`), `ruff`, `mypy`, `pytest`
- Voice: Bolna AI (one configured agent, dynamic per-employee context)
- Frontend (`frontend/`): Next.js 16.5.3 (App Router, TypeScript), React 19, plain CSS modules, runtime `/api/[...path]` proxy reading `STANDLY_API_URL`
- Legacy Backend (`backend/`): Preserved Python FastAPI prototype (`sqlite3`, 127 pytest tests) used by `demo/run-demo.sh`
- Extraction: Bolna-configured extraction is used when available and validated against schema; deterministic rule-based extraction is the fallback

## Layout
```
backend-rs/src/main.rs         Rust API entrypoint, tracing init, graceful shutdown
backend-rs/src/lib.rs          Axum router assembly, middleware stack, state init
backend-rs/src/config.rs       Env-driven settings + strict production startup validation
backend-rs/src/db.rs           SQLx SQLite WAL pool, migrations, audit_log helper
backend-rs/src/ai_client.rs    Internal HTTP client for ai-service (X-Standly-Internal-Token)
backend-rs/src/auth/           Argon2id (+ legacy scrypt upgrade), DB sessions, RBAC
backend-rs/src/connectors/     Trait-based ConnectorRegistry + ChaCha20-Poly1305 crypto
backend-rs/src/routes/         HTTP routes (auth, accounts, rbac, connectors, skills, calls, webhooks, data, me, demo, health)
backend-rs/tests/              Rust integration tests (cargo test)
ai-service/app/main.py         Internal FastAPI AI & Skills microservice (:8001)
ai-service/app/routes/         /health, /internal/extract-standup, /internal/skills/{skill_id}/execute
ai-service/app/skills/         Skill base class (metadata + synchronous execute()) & 7 built-in skills
ai-service/app/services/       Extraction, commitments, dependencies, blockers, broker, ask, daily brief
ai-service/tests/              pytest suite for skills and internal routes
backend/                       Preserved legacy Python FastAPI prototype (app/, tests/)
frontend/                      Next.js 16.5.3 dashboard (app/, components/, lib/api.ts, app/api/[...path]/route.ts), e2e/ Playwright
seeds/seed.json                Synthetic team + multi-day history (Rahul/Priya/Arjun scenario)
seeds/demo_scenarios.json      Illustrative scripted transcripts for simulated calls
demo/run-demo.sh               Reproducible demo stack (never reads .env, never calls Bolna)
```

## Commands
```bash
# primary Rust API (:8000)
cd backend-rs && cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test
cd backend-rs && STANDLY_MODE=demo cargo run

# Python AI & Skills microservice (:8001)
cd ai-service && python -m venv .venv && . .venv/bin/activate && pip install -r requirements.txt
uvicorn app.main:app --reload --port 8001
ruff check app && mypy --ignore-missing-imports app && pip-audit -r requirements.txt && pytest -q

# frontend (:3000; app/api/[...path]/route.ts reads STANDLY_API_URL at runtime)
cd frontend && npm ci && npm run dev
cd frontend && npm run lint && npm run typecheck && npm run build

# legacy Python backend & demo walkthrough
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
- Rust (`backend-rs/`): keep `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` clean; emit structured `tracing` events on fallback or decryption errors without logging raw transcripts or secrets.
- Python (`ai-service/` & `backend/`): type hints everywhere (`mypy --ignore-missing-imports app`), `ruff check app` clean, pydantic models for all I/O.
- Keep extraction output validated: parse JSON, validate against `ExtractedUpdate`, fall back to rules on failure.
- Frontend: Server Components by default; client components only for forms and interactivity; one fetch helper in `lib/api.ts`; no global state library.
- Commit style: `type(scope): summary` (feat, fix, test, docs, chore).

## Definition of done for any change
- `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, and `cargo test` green if `backend-rs/` touched.
- `ruff check app`, `mypy --ignore-missing-imports app`, `pip-audit -r requirements.txt`, and `pytest -q` green if `ai-service/` touched.
- `pytest -q` green if `backend/` touched.
- `npm run lint && npm run typecheck && npm run build` succeed if `frontend/` touched; run `bash demo/run-demo.sh test` for flow changes.
- PRD success criteria in §12 still hold after the change.
- No secrets committed (`git diff --cached | grep -iE "api[_-]?key|secret|token"` is empty).

## Out of scope (PRD §9) and never
Billing, multi-tenant, and an automated scheduling engine are out of scope until `docs/MVP_PLAN.md` decisions are taken (outbound connectors in `backend-rs/src/connectors/` remain explicitly human-triggered). Performance scoring, rankings and sentiment on employees are never built.
