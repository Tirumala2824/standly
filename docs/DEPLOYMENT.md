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
| `STANDLY_TRANSCRIPT_RETENTION_DAYS` | | Default 30 (minimum `1`); purge runs at start-up and periodically in the background |
| `STANDLY_TRANSCRIPT_PURGE_INTERVAL_SECONDS` | | Default `3600` (1 hour); set to `0` to disable periodic purges (start-up purge still runs) |
| `STANDLY_DB_PATH` | | SQLite file |
| `CORS_ORIGINS` | | Dashboard origin |
| `STANDLY_API_URL` (frontend) | **build time** | Next.js rewrites are fixed when you run `npm run build` |

## Minimal single-host setup

1. Terminate TLS at a reverse proxy, and route `/api/*` to uvicorn and everything else to `next start`.
2. Run the backend with `STANDLY_MODE=production`, the secrets above, and `STANDLY_PROXY_HOPS=1`.
3. Configure load balancer readiness checks against `GET /api/ready` (executes `SELECT 1` on SQLite and returns `503` when unreachable) and basic liveness checks against `GET /api/health`.
4. Build the frontend with `STANDLY_API_URL` pointing at the internal API address.
5. Point the Bolna agent webhook at `https://<host>/api/webhooks/bolna` and add the secret header.
6. Back up the SQLite file. Transcripts older than the retention window are deleted automatically at startup and every `STANDLY_TRANSCRIPT_PURGE_INTERVAL_SECONDS`; structured updates are kept.
7. Backend logs emit single-line JSON (`ts`, `level`, `logger`, `request_id`, `msg`) with `X-Request-ID` propagated on every HTTP response and correlated across downstream service logs.

## Before a real pilot

- An identity provider (SSO), session revocation, CSRF protection, rate limiting on login and webhooks.
- Move webhook processing off the request path (a queue), and add webhook delivery monitoring.
- A repository layer if moving to managed storage (`docs/ARCHITECTURE.md`, Zoho Catalyst section).
- A versioned consent record and a purpose notice at the first call (DPDP Act 2023), plus a grievance contact.
