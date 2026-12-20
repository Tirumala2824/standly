# Standly — Development Workflow

Three-hour workshop plan (PRD §13), with the Next.js frontend, mapped to concrete milestones. Each milestone ends with a
demoable check. If time slips, cut UI polish first, never the voice-to-intelligence path.

| # | Window | Milestone | Done when |
|---|--------|-----------|-----------|
| M0 | 0–30 min | Bolna agent configured | A test call to a sample number reaches the agent and asks the three Scrum questions |
| M1 | 30–65 min | Outbound call API | `POST /api/calls/initiate` returns a Bolna execution id and writes a `calls` row |
| M2 | 65–95 min | Webhook + transcript → structured update | Posting a sample webhook payload creates an `updates` row; duplicate event is ignored |
| M3 | 95–130 min | Commitment memory | Monday commitment is listed as `open`; Tuesday update moves it to `in_progress` with blocker |
| M4 | 130–155 min | Dependency + recurring blocker detection | Rahul/Priya scenario yields a `circular` dependency insight with both update ids as evidence |
| M5 | 155–175 min | React dashboard | Dashboard shows KPIs, updates, commitments, insights with evidence links |
| M6 | 175–180 min | End-to-end demo | `seed` → `calls/initiate` (or simulated webhook) → dashboard shows PRD §11 final state |

## Per-task loop (TDD)
1. `/standly-plan <task>` — restate scope, list files, confirm.
2. Write the failing pytest first (`backend/tests/test_<service>.py`).
3. Implement the minimal service code, then the route.
4. `pytest -q`, then `/standly-verify` (runs backend tests, frontend build, and the secret scan).
5. Commit with `type(scope): summary`.

## Environment
Copy `backend/.env.example` to `backend/.env` and fill:
- `BOLNA_API_KEY`, `BOLNA_AGENT_ID`, `BOLNA_FROM_NUMBER` (Bolna dashboard)
- `BOLNA_WEBHOOK_SECRET` (any random string; set the same value on the Bolna webhook)
- `STANDLY_DB_PATH` (default `backend/data/standly.db`)
- `CALLING_WINDOW` (default `10:00-18:00`, IST)

## Risks and mitigations
| Risk | Mitigation |
|------|------------|
| Bolna webhook payload shape differs from docs | `webhooks.py` reads through a single adapter `normalize_bolna_event`; fixture in `backend/tests/fixtures/` |
| LLM extraction returns malformed JSON | Validate with pydantic; on failure fall back to rule extractor and tag `extraction_method=rules` |
| Over-detecting dependencies | Mutual reference required for `circular`; one-way references are `uncertain` and need review |
| Calling people outside hours / without consent | Checked in `bolna_client.initiate_call` before any HTTP request |
| Demo network failure | Seeds include full multi-day history; dashboard works fully offline |
