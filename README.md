<div align="center">

# Standly

**Your team's daily progress. Without the daily meeting.**

An AI voice standup agent that remembers commitments, detects blockers and dependencies,
and helps engineering teams get unblocked.

[![CI](https://github.com/Tirumala2824/standly/actions/workflows/ci.yml/badge.svg)](https://github.com/Tirumala2824/standly/actions/workflows/ci.yml)
![Status](https://img.shields.io/badge/status-prototype-c8ff3e?labelColor=18181b)

![Standly dashboard walkthrough](docs/assets/video/standly-demo.gif)

[Watch the 69-second walkthrough (MP4)](docs/assets/video/standly-demo.mp4) · [Run the demo](docs/DEMO_SETUP.md) · [Architecture](docs/ARCHITECTURE.md) · [Implementation audit](docs/IMPLEMENTATION_AUDIT.md)

</div>

---

## The problem

Daily standups collect status, but the important parts slip away. Tuesday's promise is forgotten by
Thursday. The same blocker comes up three days running in different words. Two engineers can each be
waiting on the other without either of them knowing.

## What Standly does

Standly calls each consenting engineer through **Bolna AI** with context from previous days. It turns the
conversation into a structured update and connects it to everything else the team has said. The Tech Lead
gets a short list of what needs attention, and every item quotes the updates behind it.

**Standly connects what engineers said, what they committed to, what is blocking them, and what needs human attention next.**

It is a coordination assistant. It never scores, ranks or evaluates individual engineers.

## What makes it different

| | |
|---|---|
| **Commitment memory** | Each commitment moves only when an update names it. "I finished the login page, but the payment API is still blocked" changes those two commitments, and nothing else. |
| **Hidden dependency detection** | When Rahul waits on Priya and Priya waits on Rahul, Standly flags a potential circular dependency and cites both statements. A name mentioned in passing is never a dependency; a shared first name is flagged instead of guessed. |
| **Recurring blockers** | The same blocker in different words on three days ("waiting for test credentials", "credentials still pending", "can't start testing without the credentials") is one blocker, now marked high. |
| **Live broker (first slice)** | Before Rahul's call, his context says Priya is waiting on his API docs. When he answers "by 3 PM", Standly records a promise and proposes relaying the ETA to Priya, pending approval. |
| **Human in the loop** | Accept, resolve, dismiss with a reason, edit, or ask on the next call. Approved actions do exactly one stated thing. Nothing is sent automatically. |
| **Reported ≠ verified** | "Reported done" is what the engineer said. "Lead verified" is a person confirming it. |

## Screens

| Today: what needs my attention | Dependency map, with evidence |
|---|---|
| ![Dashboard](docs/assets/screenshots/01-dashboard.png) | ![Dependency map](docs/assets/screenshots/02-dependency-map.png) |
| **Conversation explorer** | **Commitment timeline** |
| ![Conversation explorer](docs/assets/screenshots/04-conversation-explorer.png) | ![Commitment timeline](docs/assets/screenshots/05-commitment-timeline.png) |
| **Simulated call: pipeline trace** | **Daily brief** |
| ![Simulated call](docs/assets/screenshots/03-simulated-call-trace.png) | ![Brief](docs/assets/screenshots/09-daily-brief.png) |

All screenshots and the video were captured from the running app in **demo mode**, with a synthetic team
and simulated calls. More views: [review queue](docs/assets/screenshots/06-review-queue.png),
[recurring blocker](docs/assets/screenshots/08-recurring-blocker.png), [Ask Standly](docs/assets/screenshots/11-ask-standly.png),
[My Standly](docs/assets/screenshots/12-my-standly.png), [mobile](docs/assets/screenshots/13-mobile-dashboard.png).

## How it works

```mermaid
flowchart LR
    A[Engineer] <-- voice --> B[Bolna agent]
    B -- "webhook per status<br/>secret header" --> C[Authenticate · dedupe<br/>pull-verify]
    C --> D[Redact · extract<br/>structured update]
    D --> E[Commitment memory<br/>per-clause matching]
    D --> F[Dependencies · recurring<br/>blockers · promises]
    E & F --> G[Insights with evidence<br/>stable ids, lifecycle]
    G --> H[Tech Lead dashboard]
    H -- "approve / dismiss / verify" --> I[Approval queue]
    I -. "approved question or relay<br/>joins the next call" .-> B
```

Details: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) · demo vs live paths: [docs/DEMO_ARCHITECTURE.md](docs/DEMO_ARCHITECTURE.md)

### Voice AI integration (Bolna)

- One configured agent with per-engineer `user_data`: open commitments, last blockers, teammates waiting on
  them (as a subject only, never a quote), and approved follow-up questions.
- Webhooks are authenticated with the shared-secret header Bolna lets you add (Bolna does not sign webhooks),
  plus an optional allowlist of Bolna's published IPs. Completed executions are re-fetched from Bolna's Get
  Execution API before they are trusted.
- Dedupe uses the execution id and Bolna's raw status, because Bolna sends `call-disconnected` before
  `completed`. Missed webhooks are recovered with **Sync**.
- Bolna's post-call extraction is used when configured and validated against the schema; deterministic rules are the fallback.

### Safeguards

Every insight cites source updates · mentions are not dependencies · no performance fields exist anywhere ·
reported is never verified automatically · consent, skip-today and per-engineer calling windows are checked
before any call · transcripts are PII-redacted, retained for 30 days, and every view is logged and visible to the
engineer · engineers can see, correct and export their own record ("My Standly").

## Tech stack

| Layer | Choice |
|---|---|
| Voice | Bolna AI |
| Backend | Python 3.11+, FastAPI, pydantic v2, SQLite, httpx |
| Frontend | Next.js 14 (App Router, TypeScript), plain CSS, IBM Plex |
| Tests | pytest (127), Playwright walkthrough (12 scenes), axe-core WCAG 2.1 AA scan (7 screens) |
| CI | GitHub Actions: backend, frontend build, end-to-end, secret scan |

## Quick start

```bash
# install
cd backend && python -m venv .venv && . .venv/bin/activate && pip install -r requirements.txt
cd ../frontend && npm install && cd ..

# run the reproducible demo (synthetic team, pinned clock, no real calls)
bash demo/run-demo.sh backend     # terminal 1 → API on :8010
bash demo/run-demo.sh frontend    # terminal 2 → http://localhost:3010
```

Sign in as **Vikramaditya Bose (Manager)**; the demo picker fills in the passcode. Then follow
[docs/DEMO_SCRIPT.md](docs/DEMO_SCRIPT.md).

For development against your own data, run in `local` mode with `backend/.env` (copy from `backend/.env.example`):

```bash
cd backend && python -m app.seed --reset && uvicorn app.main:app --reload --port 8000
cd frontend && npm run dev        # http://localhost:3000
```

### Configuration

| Variable | Purpose |
|---|---|
| `STANDLY_MODE` | `local` (default), `demo`, or `production` ([details](docs/DEPLOYMENT.md)) |
| `BOLNA_API_KEY`, `BOLNA_AGENT_ID`, `BOLNA_FROM_NUMBER` | Live calls. Without a key, calls are dry runs |
| `BOLNA_WEBHOOK_SECRET`, `BOLNA_WEBHOOK_ALLOWED_IPS` | Webhook authentication |
| `STANDLY_SESSION_SECRET` | Session signing (required in production) |
| `STANDLY_TRANSCRIPT_RETENTION_DAYS` | Default 30 |
| `STANDLY_API_URL` (frontend, **build time**) | Where `/api` is proxied |

## Testing

```bash
cd backend && pytest -q                                  # 127 tests, including tests/test_regressions.py
cd frontend && npm run typecheck && npm run build
bash demo/run-demo.sh test                               # with the demo stack running
```

Results and what is *not* yet validated: [docs/DEMO_VALIDATION.md](docs/DEMO_VALIDATION.md).

## Feature status

| Capability | Status |
|---|---|
| Outbound Bolna calls with per-engineer context, guards | ✅ Implemented; unit-tested with a mocked Bolna API |
| Authenticated, verified, deduplicated webhooks; missed-webhook sync | ✅ |
| Structured extraction (Bolna fields → rules) with validation | ✅ · LLM path supported but **not wired** |
| Per-clause commitment matching, memory, timeline | ✅ |
| Circular / one-way / ambiguous dependencies, graph | ✅ |
| Recurring blockers | ✅ |
| Persisted insights, review lifecycle, approval queue | ✅ |
| Promises and ETA relays (next-call context) | ✅ first slice · mid-call Bolna tools **planned** |
| Lead verification | ✅ · artifact verification (GitHub, Zoho Sprints) **planned** |
| Engineer self-service | ✅ |
| Ask Standly (cited, deterministic) | ✅ |
| Demo mode, deterministic seed, simulated calls | ✅ |
| Scheduled daily calls, multilingual, SSO, multi-tenant | **Planned** ([roadmap](docs/ROADMAP.md)) |
| Hosted deployment / live demo URL | **None.** Not deployed |

## Documentation

[PRD](docs/PRD.md) · [MVP blueprint (proposal)](docs/MVP_PLAN.md) · [Implementation audit](docs/IMPLEMENTATION_AUDIT.md) ·
[Architecture](docs/ARCHITECTURE.md) · [API reference](docs/API_REFERENCE.md) · [Deployment](docs/DEPLOYMENT.md) ·
[Demo setup](docs/DEMO_SETUP.md) · [Demo script](docs/DEMO_SCRIPT.md) · [Demo scenarios](docs/DEMO_SCENARIOS.md) ·
[Validation](docs/DEMO_VALIDATION.md) · [Roadmap](docs/ROADMAP.md) · [Changelog](CHANGELOG.md) · [Security](SECURITY.md)

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md). The product rules in [CLAUDE.md](CLAUDE.md) are non-negotiable,
especially no performance scoring and human approval for anything consequential.

## License

No license has been chosen yet, so all rights are reserved by default. Open an issue if you would like to reuse the code.

## Maintainer

Durga Prasad Pitani · [GitHub @Tirumala2824](https://github.com/Tirumala2824) · [LinkedIn](https://linkedin.com/in/tirumala569)
