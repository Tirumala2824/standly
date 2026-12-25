# Demo setup

A reproducible demo of Standly runs on one machine, offline, with a synthetic team. It never reads
`backend/.env`, never contacts Bolna, and can never ring a phone. The clock is pinned to
**Friday 18 Dec 2026, 10:30 IST**.

## Prerequisites

- Python 3.11+ (3.12 tested) and Node 20+ (24 tested)
- Google Chrome, for the automated walkthrough only
- ffmpeg, for building the video only

```bash
cd backend && python -m venv .venv && . .venv/bin/activate   # Windows: .venv\Scripts\activate
pip install -r requirements.txt
cd ../frontend && npm install
```

## Start the stack

Two terminals, from the repo root:

```bash
bash demo/run-demo.sh backend    # seeds a fresh demo DB, serves the API on :8010
bash demo/run-demo.sh frontend   # builds against :8010, serves the dashboard on :3010
```

Open http://localhost:3010 and pick **Vikramaditya Bose (Manager)** on the sign-in screen. In demo mode the
picker fills in the published demo passcode. Use `API_PORT` and `WEB_PORT` to change ports.

> Next.js resolves `/api` rewrites **at build time**, so the frontend must be built with the API URL it
> will talk to. `run-demo.sh frontend` handles this. If you build by hand, set `STANDLY_API_URL` before
> `npm run build`.

## Demo accounts

| Account | Role | Passcode | Use it for |
|---|---|---|---|
| `em.platform@technova.example` | Manager (sees all teams, can review) | `mgr-eng` | The main demo |
| `rahul.sharma@technova.example` | Team Lead, Backend | `lead-be` | Team-scoped view |
| `divya.rao@technova.example` | Engineer, Frontend | `team-fe` | My Standly self-service, access limits |
| `cto@technova.example` | C-Level | `exec-cto` | Roles admin |

These accounts exist only outside production mode; their passcodes are public by design.

## Reset to the known state

- In the UI: **Reset demo** on the mode banner (lead roles only).
- API: `POST /api/demo/reset`.
- Or restart `run-demo.sh backend`, which reseeds.

Reset removes simulated calls, reviews, approvals and corrections, then reloads `seeds/seed.json`.
Sessions stay valid.

## Automated walkthrough, screenshots, video

```bash
bash demo/run-demo.sh test                 # Playwright: 12-scene walkthrough + accessibility scan
CAPTURE=1 bash demo/run-demo.sh test       # also writes docs/assets/screenshots/*.png
VIDEO=1 npx --prefix frontend playwright test e2e/demo-walkthrough.spec.ts   # records each scene with captions
bash demo/make-video.sh                    # stitches docs/assets/video/standly-demo.mp4 and .gif
```

## Live Bolna calls (optional, not part of the demo)

Run in `local` mode with your own `backend/.env` (see `backend/.env.example`), a consented engineer whose
phone is a real E.164 number you are allowed to call, and a public URL for the webhook (for example a tunnel).
Configure the Bolna agent as described in `docs/WORKFLOW.md`. Calls then show **Live · Bolna** on the Calls page.
