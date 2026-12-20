# Standly

> Your team's daily progress. Without the daily meeting.

Standly is an AI Scrum accountability agent. It calls engineers through **Bolna AI**, remembers
what they committed to, notices blockers and cross-employee dependencies, and gives the Tech Lead
insights that each trace back to the updates that produced them.

Scope and rules come from [`docs/PRD.md`](docs/PRD.md) (v2.0, workshop prototype).
Milestones and risks: [`docs/WORKFLOW.md`](docs/WORKFLOW.md). Claude Code guidance: [`CLAUDE.md`](CLAUDE.md).

## Stack

| Layer | Choice |
|-------|--------|
| Voice | Bolna AI (one configured agent, per-employee context) |
| Backend | Python 3.11+, FastAPI, SQLite, pydantic v2, httpx |
| Frontend | Next.js 14 (App Router, TypeScript) |
| Tests | pytest (backend), `tsc --noEmit` + `next build` (frontend) |

## Quick start

```bash
# 1. Backend
cd backend
python -m venv .venv && . .venv/bin/activate
pip install -r requirements.txt
cp .env.example .env              # fill in Bolna values; leave BOLNA_API_KEY empty for offline dry-run
python -m app.seed --reset        # loads seeds/seed.json (8 engineers, 3 days of history)
uvicorn app.main:app --reload --port 8000

# 2. Frontend (new terminal)
cd frontend
npm install
npm run dev                       # http://localhost:3000, proxies /api to :8000

# 3. Tests
cd backend && pytest -q
```

## Demo: the hidden dependency (PRD §11)

After seeding, open the dashboard and pick **2026-12-16**. You should see:

- A **circular dependency** between Rahul Mehta and Priya Nair. Each is waiting on the other, with both updates cited.
- A **recurring blocker** for Arjun Rao (test credentials, three days running).
- Commitments moved from *open* to *in progress*, with the blocker attached and the source update linked.
- Nothing marked *verified*. Reported completion stays "Reported done" until a Tech Lead confirms it.

## Non-negotiable rules

1. Every insight cites its source updates.
2. A mention of another person is not a dependency unless it sits inside a blocker. One-way links are flagged *uncertain*.
3. No performance scoring or disciplinary output. This is enforced by schema and by a test.
4. Reported completion is stored separately from verified completion.
5. Calls require consent and fall inside the employee's calling window (IST).
6. Webhooks are HMAC-signed and deduplicated by event id.
7. Secrets come from environment variables only. `.env` is git-ignored.

## API

| Method | Path | Purpose |
|--------|------|---------|
| POST | `/api/employees` | Add engineer (consent flag, calling window) |
| GET | `/api/employees` | List engineers |
| PATCH | `/api/employees/{id}` | Edit engineer |
| POST | `/api/calls/initiate` | Outbound Bolna call (guards: consent, window) |
| GET | `/api/calls` | Call history |
| POST | `/api/webhooks/bolna` | Bolna events (signed, idempotent) |
| GET | `/api/updates` | Structured updates (`?employee_id=&date=`) |
| GET | `/api/commitments` | Commitments with effective status (`?as_of=`) |
| POST | `/api/commitments/{id}/verify` | Mark a reported completion as verified |
| GET | `/api/insights` | Traceable insights (`?as_of=`) |
| GET | `/api/reports/daily` | Team intelligence report (`?date=`) |

## Repository layout

```
CLAUDE.md                 project memory for Claude Code
.claude/                  settings and slash commands (/standly-plan, /standly-verify, /standly-insight-review)
docs/PRD.md               product requirements
docs/WORKFLOW.md          milestones, TDD loop, risks
seeds/seed.json           demo team and multi-day history
backend/app/              FastAPI app: routes/ (thin) and services/ (logic)
backend/tests/            pytest suite, one file per service
frontend/app/             Next.js routes: dashboard (/) and team & calls (/team)
frontend/components/      server and client components
```

## Known limitations (workshop)

- **Bolna payloads:** the event adapter (`services/webhooks.normalize_bolna_event`) and the call endpoint
  (`services/bolna_client.py`) follow Bolna's public shape. Capture a real payload and confirm both during M1/M2.
- **Commitment matching:** a follow-up applies to all earlier unresolved commitments of that employee.
  Per-commitment matching is a planned enhancement.
- **Extraction:** rule-based extraction runs by default and is deterministic. An LLM hook accepts JSON
  and is validated against the schema; it falls back to rules on any failure.
- **Auth:** none. The prototype runs on a single machine. Do not expose it publicly.
