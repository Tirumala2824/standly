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
6. Webhooks are authenticated (shared-secret header or HMAC, plus Bolna's source IPs when configured),
   re-verified against Bolna's API when a key is set, and deduplicated per execution and status.
7. Secrets come from environment variables only. `.env` is git-ignored.

## API

| Method | Path | Purpose |
|--------|------|---------|
| POST | `/api/employees` | Add engineer (consent flag, calling window) |
| GET | `/api/employees` | List engineers |
| PATCH | `/api/employees/{id}` | Edit engineer |
| POST | `/api/calls/initiate` | Outbound Bolna call (guards: consent, window) |
| GET | `/api/calls` | Call history |
| POST | `/api/webhooks/bolna` | Bolna events (authenticated, pull-verified, idempotent) |
| POST | `/api/insights/{id}/review` | Tech Lead accept / dismiss / defer an insight (advisory, stored as a label) |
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

- **Bolna payloads:** the event adapter (`services/webhooks.normalize_bolna_event`) follows Bolna's documented
  execution payload (`id`, newline `transcript`, `extracted_data`). Pin a captured real payload as a test fixture.
- **Commitment matching:** lexical. A completion only closes commitments it names; an unmatched completion
  changes nothing and leaves a review note on the update. "Still working" / "blocked" with no specific match
  still applies to all open commitments (it closes nothing). An LLM matcher is the next step.
- **Extraction:** Bolna's post-call extraction is used when configured (see `docs/WORKFLOW.md`), validated
  against the schema and the rule-2 dependency check; otherwise deterministic rules.
- **Auth:** none. The prototype runs on a single machine. Do not expose it publicly.
