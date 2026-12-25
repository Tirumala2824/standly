# Deployment

**Standly is not deployed anywhere, and there is no public demo URL.** Authentication is prototype-grade
(see `SECURITY.md`). Do not expose an instance to the internet without putting a real identity provider in front of it.

## Run modes

| `STANDLY_MODE` | Use | Behaviour |
|---|---|---|
| `local` (default) | Development, pilot on a private network | Real clock. Bolna is live only if `BOLNA_API_KEY` is set. Without `STANDLY_SESSION_SECRET` a random per-process key is used, so sessions end on restart. No account listing |
| `demo` | Demos and screenshots | Pinned clock, never contacts Bolna, simulated calls, reset endpoint, account picker |
| `production` | Anything reachable by others | Refuses to start without `STANDLY_SESSION_SECRET` and `BOLNA_WEBHOOK_SECRET`. Never seeds the demo accounts. Create accounts deliberately |

## Environment

See `backend/.env.example`. Secrets come from environment variables only; `.env` is git-ignored.

| Variable | Required | Notes |
|---|---|---|
| `STANDLY_SESSION_SECRET` | production | 32+ random bytes |
| `BOLNA_API_KEY`, `BOLNA_AGENT_ID`, `BOLNA_FROM_NUMBER` | live calls | From the Bolna dashboard |
| `BOLNA_WEBHOOK_SECRET` | production | Also set as the `X-Standly-Webhook-Secret` header on the Bolna webhook |
| `BOLNA_WEBHOOK_ALLOWED_IPS` | recommended | Bolna's published IPs: `13.203.39.153,13.126.9.249,13.202.133.53` |
| `STANDLY_PROXY_HOPS` | behind a proxy | Number of trusted proxies, used to read `X-Forwarded-For` |
| `STANDLY_TRANSCRIPT_RETENTION_DAYS` | | Default 30; purge runs at start-up |
| `STANDLY_DB_PATH` | | SQLite file |
| `CORS_ORIGINS` | | Dashboard origin |
| `STANDLY_API_URL` (frontend) | **runtime** | Resolved per request by `frontend/app/api/[...path]/route.ts` and server components; one built image can target different backends without rebuilding |

## Minimal single-host setup

1. Terminate TLS at a reverse proxy, and route `/api/*` to uvicorn (or let the Next.js runtime proxy forward `/api/*`) and everything else to `next start` / the standalone server.
2. Run the backend with `STANDLY_MODE=production`, the secrets above, and `STANDLY_PROXY_HOPS=1`.
3. Build the frontend once (`npm run build` or `docker build ./frontend`) and set `STANDLY_API_URL` at runtime to point at the internal API address.
4. Point the Bolna agent webhook at `https://<host>/api/webhooks/bolna` and add the secret header.
5. Back up the SQLite file. Transcripts older than the retention window are deleted; structured updates are kept.

## Container setup (Docker Compose)

```bash
docker compose up --build
```

The `backend` container installs only pinned runtime dependencies from `backend/requirements.txt` and persists SQLite data in the `standly_data` volume. The `frontend` container runs Next.js in `standalone` mode and reads `STANDLY_API_URL` at runtime (`http://backend:8000` by default in `docker-compose.yml`), so the same built image can be promoted across environments without rebuilding.

## Before a real pilot

- An identity provider (SSO), session revocation, CSRF protection, rate limiting on login and webhooks.
- Move webhook processing off the request path (a queue), and add webhook delivery monitoring.
- A repository layer if moving to managed storage (`docs/ARCHITECTURE.md`, Zoho Catalyst section).
- A versioned consent record and a purpose notice at the first call (DPDP Act 2023), plus a grievance contact.
