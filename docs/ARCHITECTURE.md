# Standly Production Multi-Service Architecture

Standly is architected as three focused, independently deployable services that strictly preserve the product's core principles: **no employee performance scoring**, **cited evidence on every insight**, **PII redaction**, and **human-in-the-loop approvals**.

```mermaid
flowchart LR
    Browser["Browser / Next.js 14<br/>(frontend :3000)"]
    RustAPI["Rust Primary API<br/>(backend-rs :8000)<br/>Axum · Tokio · SQLx"]
    AISvc["Python AI & Skills Service<br/>(ai-service :8001)<br/>FastAPI · Skills Registry"]
    DB[("SQLite WAL<br/>(Postgres-ready schema)")]
    Ext["External Connectors<br/>Bolna · Slack · GitHub<br/>Linear/Jira · Webhooks"]

    Browser -- "Session cookie + X-CSRF-Token" --> RustAPI
    RustAPI -- "X-Standly-Internal-Token" --> AISvc
    RustAPI --> DB
    RustAPI -- "Encrypted secrets / HMAC" --> Ext
    Ext -- "Authenticated webhooks" --> RustAPI
```

## 1. Rust Primary Backend (`backend-rs/`)

The Rust service (`standly-api`) is the single system of record and public API boundary:

- **HTTP & Middleware (`src/middleware/mod.rs`)**:
  - `X-Request-Id` propagation and structured `tracing` request logging (never logs request bodies, transcripts, or secrets).
  - Security headers on every response (`X-Content-Type-Options: nosniff`, `X-Frame-Options: DENY`, `Referrer-Policy`, `Content-Security-Policy`).
  - Sliding-window rate limiting on `/api/auth/login` and `/api/webhooks/*` with `429 Too Many Requests` + `Retry-After`.
  - Double-submit CSRF protection (`standly_csrf` cookie matched against `X-CSRF-Token` header) on all cookie-authenticated mutations.
- **Auth, Sessions & RBAC (`src/auth/`)**:
  - **Argon2id** password hashing via `argon2`, with transparent verification and upgrade of legacy Python `scrypt` hashes on login.
  - **DB-backed revocable sessions** (`auth_sessions` table) storing SHA-256 token digests, user agent, IP address, and expiry. Supports listing sessions, revoking individual sessions, and revoking all sessions.
  - **Hierarchical RBAC** (`roles`, `role_permissions`, `permissions`) with `all | team | self` data scoping and `audit_log` recording for every account, role, and connector mutation.
  - **Strict production startup checks** (`Config::validate_production`): refuses to boot in `production` mode if `STANDLY_SESSION_SECRET`, `BOLNA_WEBHOOK_SECRET`, or `STANDLY_INTERNAL_TOKEN` are missing or weak, and **never** seeds demo accounts in production.
- **Storage (`src/db.rs`, `migrations/001_init.sql`)**:
  - SQLite with WAL mode, `busy_timeout`, foreign keys enforced, and idempotent SQL migrations cleanly layered for future PostgreSQL migration.
- **Connectors Framework (`src/connectors/`, `src/mcp/`)**:
  - Trait-based `Connector` abstraction with `ConnectorRegistry` and ChaCha20-Poly1305 encryption at rest (plus `env:VAR_NAME` indirection and automatic secret masking via `mask_secrets`).
  - 6 built-in connectors: `bolna`, `slack`, `github`, `linear_jira`, `webhook` (HMAC-SHA256 signed), and `mcp_http` (Streamable HTTP Model Context Protocol client).
  - **Streamable HTTP MCP Client (`src/mcp/`)**:
    - Negotiates MCP sessions via JSON-RPC 2.0 (`initialize`, `notifications/initialized`, `tools/list`, `tools/call`, and `notifications/cancelled`) over `reqwest` supporting both `application/json` and `text/event-stream` (SSE) responses.
    - Caches discovered remote tool definitions and JSON Schemas in SQLite (`mcp_tools`) on connection test (`POST /api/connectors/:id/test`) and manual refresh (`POST /api/connectors/:id/mcp/refresh`).
    - Validates `tools/call` arguments against cached JSON Schemas before sending any outbound HTTP request, enforces per-tool RBAC (`required_permission`) and optional human-in-the-loop approval gates (`mcp_tool_approvals`), records `audit_log` entries, and cancels timed-out requests cleanly with `notifications/cancelled`.
    - **HTTPS Egress & SSRF Rules**: In `STANDLY_MODE=production`, all `mcp_http` endpoints must use `https://`, redirects are disabled, and loopback, link-local, CGNAT, and private IP ranges (including DNS-resolved private IPs) are rejected.
    - **Default Timeout**: Controlled via `STANDLY_MCP_TIMEOUT_MS` (default `15000` ms) with per-connector `timeout_ms` override.
    - **Example Remote MCP Configuration** (configured in `/integrations` or `POST /api/connectors`):
      ```json
      {
        "kind": "mcp_http",
        "name": "Engineering Issue Tracker MCP",
        "config": {
          "endpoint_url": "https://mcp.example.com/mcp",
          "timeout_ms": 15000
        },
        "secrets": {
          "bearer_token": "env:MCP_BEARER_TOKEN"
        }
      }
      ```

## 2. Python AI & Skills Microservice (`ai-service/`)

The Python FastAPI service isolates all NLP, transcript analysis, and LLM/deterministic intelligence:

- **Authentication**: All non-health endpoints require `X-Standly-Internal-Token` (constant-time comparison).
- **Modular Skills Runtime (`ai-service/app/skills/`)**:
  - Abstract `Skill` base class declaring `name`, `version`, `description`, `category`, `input_schema`, `output_schema`, and `async run(payload)`.
  - Auto-discovery via `pkgutil` on startup (`ai-service/app/skills/builtins/`).
  - 7 built-in skills:
    1. `standup-extraction` — PII-redacted structured standup extraction.
    2. `commitment-matching` — per-clause commitment lifecycle matching.
    3. `dependency-detection` — circular, one-way, and ambiguous dependency detection.
    4. `blocker-clustering` — multi-day recurring blocker clustering.
    5. `daily-brief-synthesis` — grounded daily brief synthesis.
    6. `eta-broker` — cross-team promise & ETA relay proposals (human-approved).
    7. `ask-standly` — evidence-cited Q&A over team updates.

## 3. Next.js Frontend (`frontend/`)

- Server Components forward the incoming session cookie directly to `backend-rs`.
- Client mutations (`lib/api.ts`) automatically attach `X-CSRF-Token` from the `standly_csrf` cookie.
- Includes dedicated admin & self-service views:
  - `/accounts` — RBAC-protected account CRUD, role assignment, deactivation (with immediate session revocation), passcode reset, and active session management.
  - `/integrations` — Connector configuration, secret masking, live connection testing, and AI Skills browser & runner.
  - `/me` — Engineer self-service plus active session & passcode management for all roles.

## Extending Standly

### Adding a New Connector

1. Implement the `Connector` trait (`kind`, `spec`, `health_check`, `dispatch`) in `backend-rs/src/connectors/`.
2. Register your connector instance in `ConnectorRegistry::with_builtins()` in `backend-rs/src/connectors/mod.rs`.
3. It automatically appears in `GET /api/connectors/catalog` and the `/integrations` UI.

### Adding a New AI Skill

1. Create a new Python module in `ai-service/app/skills/builtins/<your_skill>.py` with a subclass of `Skill` (`ai-service/app/skills/base.py`).
2. Restart `ai-service` — `SkillRegistry.discover_builtins()` automatically registers it and exposes it via `GET /skills`, `POST /skills/{name}/run`, and the Rust `/api/skills` proxy + `/integrations` UI.
