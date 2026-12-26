# Standly Production Multi-Service Architecture

Standly is architected as three focused, independently deployable services that strictly preserve the product's core principles: **no employee performance scoring**, **cited evidence on every insight**, **PII redaction**, and **human-in-the-loop approvals**.

```mermaid
flowchart LR
    Browser["Browser / Next.js 16.5.3<br/>(frontend :3000)"]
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
- **Connectors Framework (`src/connectors/`)**:
  - Trait-based `Connector` abstraction with `ConnectorRegistry` and ChaCha20-Poly1305 encryption at rest (plus `env:VAR_NAME` indirection and automatic secret masking).
  - 5 built-in connectors: `bolna`, `slack`, `github`, `linear_jira`, and `webhook` (HMAC-SHA256 signed).
- **Bidirectional MCP Gateway (`src/mcp/`, `src/routes/mcp.rs`)**:
  - **Server Registry**: Persisted in SQLite (`mcp_servers`, `mcp_server_tools`, `mcp_server_resources`, `mcp_server_prompts`, `mcp_invocations`) with ChaCha20-Poly1305 secret encryption and `env:VAR_NAME` indirection.
  - **Transports**: Supports both **Streamable HTTP** (`application/json` and `text/event-stream` SSE) and **stdio** (strictly gated by `STANDLY_MCP_STDIO_ALLOWLIST`, isolated `env_clear()`, bounded timeouts, and child process termination on cancel/timeout/shutdown).
  - **Capability Discovery & Schema Validation**: Performs MCP `initialize` + `notifications/initialized` negotiation, caches discovered tools/resources/prompts with refresh controls, and validates tool arguments against each tool's JSON Schema before upstream dispatch.
  - **Governance & Cancellation**: Enforces per-tool RBAC permissions, queues human-in-the-loop approvals in `actions` (`kind = 'mcp_tool_call'`) for mutating/write tools, propagates `notifications/cancelled` via `POST /api/mcp/invocations/:id/cancel`, and logs every registration, refresh, invocation, approval, and cancellation to `audit_log` without plaintext secrets or PII.
  - **External MCP Host Endpoint (`POST /api/mcp`)**: Authenticated via Standly session cookie (with CSRF) or `Authorization: Bearer <session_token>`, exposing Standly's built-in AI skills from `ai-service` behind `skills:run` RBAC and `X-Request-Id` propagation.

## 2. Python AI & Skills Microservice (`ai-service/`)

The Python FastAPI service isolates all NLP, transcript analysis, and LLM/deterministic intelligence:

- **Authentication**: All non-health endpoints require `X-Standly-Internal-Token` (constant-time comparison).
- **Internal MCP Server (`ai-service/app/mcp_adapter.py`, `ai-service/app/routes/mcp_server.py`)**:
  - Uses the official `mcp` Python SDK (`mcp.types` and `mcp.server.lowlevel.Server`) to expose `SkillRegistry` over `POST /internal/mcp` (protected by `X-Standly-Internal-Token`).
  - Publishes every enabled skill as an MCP tool with its JSON Schema `inputSchema` and `outputSchema`, validates inputs/outputs via `jsonschema`, and handles cooperative `notifications/cancelled`.
- **Modular Skills Runtime (`ai-service/app/skills/`)**:
  - Abstract `Skill` base class declaring a `metadata` property (`SkillMetadata` with `id`, `name`, `version`, `description`, `category`, `input_schema`, `output_schema`, `enabled`) and synchronous `execute(payload, config=None)`.
  - Auto-discovery via `pkgutil` and the `@register_skill` decorator on startup (`ai-service/app/skills/builtins/`).
  - 7 built-in skills:
    1. `standup-extraction` — PII-redacted structured standup extraction.
    2. `commitment-matching` — per-clause commitment lifecycle matching.
    3. `dependency-detection` — circular, one-way, and ambiguous dependency detection.
    4. `blocker-clustering` — multi-day recurring blocker clustering.
    5. `daily-brief-synthesis` — grounded daily brief synthesis.
    6. `eta-broker` — cross-team promise & ETA relay proposals (human-approved).
    7. `ask-standly` — evidence-cited Q&A over team updates.

## 3. Next.js Frontend (`frontend/`)

- Server Components and the runtime `/api/[...path]` proxy (`frontend/app/api/[...path]/route.ts`, reading `STANDLY_API_URL` at runtime) forward incoming session cookies directly to `backend-rs`.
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

1. Create a new Python module in `ai-service/app/skills/builtins/<your_skill>.py` with a subclass of `Skill` (`ai-service/app/skills/base.py`) implementing `metadata` and `execute(payload, config=None)` and decorated with `@register_skill`.
2. Restart `ai-service` — `SkillRegistry.discover_builtins()` automatically registers it and exposes it via `GET /internal/skills`, `GET /internal/skills/{skill_id}`, `POST /internal/skills/{skill_id}/execute`, `POST /internal/mcp` (and `POST /api/mcp`), and the Rust `/api/skills` proxy + `/integrations` UI.

### Configuring External MCP Servers

Configure gateway policy variables in `.env` (see `.env.example`):

- `STANDLY_MCP_STDIO_ALLOWLIST`: Comma-separated list of permitted executables for `stdio` MCP servers (empty by default, which disables `stdio` execution).
- `STANDLY_MCP_DEFAULT_TIMEOUT_MS` / `STANDLY_MCP_MAX_TIMEOUT_MS`: Default (`15000`) and hard maximum (`60000`) per-call timeout in milliseconds.
- `STANDLY_MCP_REQUIRE_APPROVAL_WRITES`: When `true` (default), discovered mutating/write tools automatically require human approval via `/api/actions`.

Example Streamable HTTP server registration (`POST /api/mcp/servers`):

```json
{
  "name": "Linear MCP",
  "transport": "streamable_http",
  "url": "https://mcp.linear.example/mcp",
  "secrets": { "bearer_token": "env:LINEAR_MCP_TOKEN" },
  "timeout_ms": 15000,
  "default_permission": "skills:run",
  "require_approval_for_writes": true
}
```

Example allowlisted `stdio` server registration (requires `STANDLY_MCP_STDIO_ALLOWLIST=python3`):

```json
{
  "name": "Local Runbook MCP",
  "transport": "stdio",
  "command": "python3",
  "args": ["-m", "runbook_mcp"],
  "env_keys": ["RUNBOOK_ENV"],
  "secrets": { "RUNBOOK_API_KEY": "env:RUNBOOK_API_KEY" },
  "timeout_ms": 10000,
  "default_permission": "skills:run",
  "require_approval_for_writes": true
}
```
