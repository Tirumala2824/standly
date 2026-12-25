# Deploying Standly

Standly ships with multi-stage Dockerfiles for all three services (`backend-rs/Dockerfile`, `ai-service/Dockerfile`, `frontend/Dockerfile`) and a root `docker-compose.yml`.

## Runtime Modes

| Mode | Demo Accounts Seeded | Secret Requirements | Intended Use |
|---|---|---|---|
| `local` | Yes (dev convenience) | Optional (random defaults) | Local development |
| `demo` | Yes + synthetic team | Optional | Demos, screenshots, e2e tests |
| `production` | **Never** | **Mandatory** (fail-fast startup) | Live production deployments |

## Production Checklist

Before setting `STANDLY_MODE=production`:

1. **Generate strong secrets** (`openssl rand -hex 32`):
   - `STANDLY_SESSION_SECRET` (>= 32 characters) — signs sessions and derives the ChaCha20-Poly1305 key for connector secrets.
   - `STANDLY_INTERNAL_TOKEN` (>= 16 characters, non-default) — authenticates `backend-rs` -> `ai-service` requests.
   - `BOLNA_WEBHOOK_SECRET` (>= 16 characters) — authenticates incoming Bolna webhooks.
2. **Restrict network exposure**:
   - Expose **only** `frontend` (:3000) and `backend-rs` (:8000) behind a TLS-terminating reverse proxy (Nginx, Caddy, ALB, or Cloudflare).
   - Keep `ai-service` (:8001) on a private internal network — never expose it directly to the internet.
   - Set `STANDLY_PROXY_HOPS` to the exact number of trusted reverse proxies in front of `backend-rs` so rate limiting and webhook IP allowlisting extract the real client IP safely.
3. **Configure CORS & Cookies**:
   - Set `CORS_ORIGINS` to your exact HTTPS origin(s), e.g. `https://standly.yourcompany.com`.
   - In `production` mode, `standly_session` cookies are automatically flagged `Secure; HttpOnly; SameSite=Lax`.
4. **Configure runtime API URL**:
   - Set `STANDLY_API_URL` on `frontend` at runtime (e.g., `http://backend-rs:8000`). It is resolved per request by `frontend/app/api/[...path]/route.ts` and server components, so a single built frontend image can be promoted across environments without rebuilding.
5. **Provision the initial admin account**:
   - Because production mode never seeds demo accounts, bootstrap your first `c_level` admin account via database migration or temporary bootstrap script, then manage all subsequent users through `/accounts`.
6. **Back up SQLite WAL safely**:
   - Mount a persistent volume at `/app/data` and run periodic `sqlite3 /app/data/standly.db ".backup /backups/standly-$(date +%F).db"` snapshots.
7. **Monitor health probes**:
   - Liveness: `GET /api/health` (Rust API / Python backend / frontend proxy) and `GET /health` (AI service).
   - Readiness: `GET /api/ready` (verifies SQLite connectivity — plus `ai-service` reachability in `backend-rs`; returns `503` if degraded).

## Running with Docker Compose

```bash
cp .env.example .env
# Edit .env with your production values
docker compose up -d --build
docker compose ps
```

The `frontend` container runs Next.js in `standalone` mode and reads `STANDLY_API_URL` at runtime (`http://backend-rs:8000` by default in `docker-compose.yml`), so the same built image can be promoted across environments without rebuilding.

## Python Backend (`backend/`) Observability & Transcript Retention

When running the single-host Python backend (`backend/`):

- **Transcript retention & periodic purge**:
  - `STANDLY_TRANSCRIPT_RETENTION_DAYS` (default `30`, minimum `1`; invalid values fail fast at startup). Transcripts older than the retention window are purged automatically at startup and periodically in the background; structured updates are kept.
  - `STANDLY_TRANSCRIPT_PURGE_INTERVAL_SECONDS` (default `3600`, 1 hour). Set to `0` to disable periodic purges (startup purge still runs).
- **Readiness & liveness probes**:
  - `GET /api/ready` executes `SELECT 1` on SQLite and returns `200` when healthy or `503` when unreachable.
  - `GET /api/health` provides basic process liveness.
- **Structured JSON logging**:
  - Backend logs emit single-line JSON (`ts`, `level`, `logger`, `request_id`, `msg`) with `X-Request-ID` propagated on every HTTP response and correlated across downstream service logs.
