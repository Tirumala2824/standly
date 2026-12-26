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
| Shared Packages (`packages/`) | `standly-core` (product-rule guards & PII redaction), `standly-extensions` (plugin & skill runtime with lifecycle/HITL), `standly-mcp` (JSON-RPC 2.0 MCP server), `@standly/voice` (modular STT/TTS provider package) |
| Primary API & Orchestration (`backend-rs/`) | Rust (Axum 0.7, Tokio, SQLx, SQLite WAL / Postgres-ready), Argon2id, ChaCha20-Poly1305, `tracing`, RBAC-scoped Plugins/MCP/Voice gateway |
| AI, Plugins & MCP Microservice (`ai-service/`) | Python 3.12+, FastAPI, Pydantic v2, async skill registry (7 built-ins), plugin lifecycle and human approvals, MCP bridge, OpenAI + local fallback Voice providers |
| Frontend (`frontend/`) | Next.js 16.5.3 (App Router, TypeScript), runtime API proxy, plain CSS, IBM Plex, `@standly/voice` interactive voice deck, CSRF-protected mutations |
| Connectors Framework | Modular trait-based plugins: Bolna Voice, Slack, GitHub, Linear/Jira, Generic Outbound Webhook |
| Tests & CI | GitHub Actions: `cargo fmt`/`clippy`/`test`, Python `pip-audit`/`ruff`/`mypy`, service and package `pytest`, `@standly/voice` tests, `frontend` `lint`/`typecheck`/`build`, e2e, secret scan |

## Quick start

### Option 1: Docker Compose (full 3-service stack)

```bash
cp .env.example .env
docker compose up --build
```

- Frontend: `http://localhost:3000`
- Primary Rust API: `http://localhost:8000` (`/api/health`, `/api/ready`)
- AI & Skills Microservice: internal port `8001`

### Option 2: Run locally (3 terminals)

```bash
# Terminal 1 — Python AI & Skills Microservice (:8001)
cd ai-service && python -m venv .venv && . .venv/bin/activate && pip install -r requirements.txt
uvicorn app.main:app --reload --port 8001

# Terminal 2 — Rust Primary API (:8000, demo mode with synthetic team)
cd backend-rs && STANDLY_MODE=demo cargo run

# Terminal 3 — Next.js Frontend (:3000)
cd frontend && npm ci && npm run dev
```

Sign in as **Meenakshi Rao (CTO)** (`cto@technova.example` / `exec-cto`) for full access including `/accounts` and `/integrations`, or **Vikramaditya Bose (Manager)** (`em.platform@technova.example` / `mgr-eng`).

### Configuration

Copy `.env.example` to `.env`. Key variables:

| Variable | Purpose |
|---|---|
| `STANDLY_MODE` | `local` (default), `demo`, or `production` ([details](docs/DEPLOYMENT.md)) |
| `STANDLY_SESSION_SECRET` | Session signing & connector secret encryption key (**required in production**, >= 32 chars) |
| `STANDLY_INTERNAL_TOKEN` | Shared token between `backend-rs` and `ai-service` (**required in production**, >= 16 chars) |
| `BOLNA_WEBHOOK_SECRET`, `BOLNA_WEBHOOK_ALLOWED_IPS` | Webhook authentication (**required in production**) |
| `BOLNA_API_KEY`, `BOLNA_AGENT_ID`, `BOLNA_FROM_NUMBER` | Live Bolna voice calls (dry-run when unset) |
| `STANDLY_AI_SERVICE_URL` | URL of `ai-service` (default `http://localhost:8001`) |
| `STANDLY_TRANSCRIPT_RETENTION_DAYS` | Default 30 |
| `STANDLY_API_URL` (frontend, **runtime**) | Upstream API base URL read at request time by `frontend/app/api/[...path]/route.ts` (default `http://localhost:8000`) |

## Testing

```bash
(cd backend-rs && cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace)
(cd ai-service && pip-audit -r requirements.txt && ruff check app && mypy --ignore-missing-imports app && pytest -q)
pytest -q packages/standly-core/tests packages/standly-extensions/tests packages/standly-mcp/tests
npm --prefix packages/standly-voice test
(cd frontend && npm run lint && npm run typecheck && npm run build)
bash scripts/verify-contracts.sh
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
[Architecture](docs/ARCHITECTURE.md) · [Plugins, Skills & MCP](docs/PLUGINS_SKILLS_MCP.md) · [Voice Architecture](docs/VOICE_ARCHITECTURE.md) · [API reference](docs/API_REFERENCE.md) · [Deployment](docs/DEPLOYMENT.md) ·
[Demo setup](docs/DEMO_SETUP.md) · [Demo script](docs/DEMO_SCRIPT.md) · [Demo scenarios](docs/DEMO_SCENARIOS.md) ·
[Validation](docs/DEMO_VALIDATION.md) · [Roadmap](docs/ROADMAP.md) · [Changelog](CHANGELOG.md) · [Security](SECURITY.md)

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md). The product rules in [CLAUDE.md](CLAUDE.md) are non-negotiable,
especially no performance scoring and human approval for anything consequential.

## License

No license has been chosen yet, so all rights are reserved by default. Open an issue if you would like to reuse the code.

## Maintainer

Durga Prasad Pitani · [GitHub @Tirumala2824](https://github.com/Tirumala2824) · [LinkedIn](https://linkedin.com/in/tirumala569)
