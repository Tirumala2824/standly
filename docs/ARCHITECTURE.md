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
- **Connectors Framework (`src/connectors/`)**:
  - Trait-based `Connector` abstraction with `ConnectorRegistry` and ChaCha20-Poly1305 encryption at rest (plus `env:VAR_NAME` indirection and automatic secret masking).
  - 5 built-in connectors: `bolna`, `slack`, `github`, `linear_jira`, and `webhook` (HMAC-SHA256 signed).
- **MCP Governance Proxy (`src/routes/mcp.rs`, `src/ai_client.rs`)**:
  - Persists external MCP server definitions (`mcp_servers`) and per-tool human approval records (`mcp_tool_approvals`) in SQLite, encrypting server secrets with ChaCha20-Poly1305 (`connectors::crypto`).
  - Enforces RBAC (`connectors:manage` for server CRUD/test/approvals; `skills:run` for tool invocation, cancellation, and `/api/mcp/rpc`), per-tool human-in-the-loop approvals, and `audit_log` writes before forwarding any request to `ai-service` over `X-Standly-Internal-Token`.
  - Supports configurable per-tool proxy timeouts (`STANDLY_MCP_DEFAULT_TIMEOUT_SECONDS`, `STANDLY_MCP_MAX_TIMEOUT_SECONDS`) and explicit cancellation forwarding (`POST /api/mcp/calls/:call_id/cancel`).
  - Proxies authenticated external MCP client JSON-RPC traffic (`POST /api/mcp/rpc`) to `ai-service`'s `SkillRegistry` MCP server.

## 2. Python AI & Skills Microservice (`ai-service/`)

The Python FastAPI service isolates all NLP, transcript analysis, LLM/deterministic intelligence, and the official Model Context Protocol (`mcp`) SDK runtime:

- **Authentication**: All non-health endpoints (including `/internal/mcp/*`) require `X-Standly-Internal-Token` (constant-time comparison). `ai-service` never accepts unauthenticated public traffic and never logs decrypted MCP secrets.
- **Official Python MCP SDK Bridge (`ai-service/app/mcp/`)**:
  - `McpBridgeManager` (`app/mcp/bridge.py`) manages async `ClientSession` lifecycles for both **Streamable HTTP** (`streamable_http_client`) and **stdio** (`stdio_client`) external MCP servers, performs capability discovery, validates tool inputs at runtime with `jsonschema`, tracks in-flight calls by `call_id`, emits `notifications/cancelled` when aborted, and terminates all stdio child processes cleanly on FastAPI lifespan shutdown.
  - Stdio servers are restricted to a strict command allowlist (`STANDLY_MCP_STDIO_ALLOWLIST`, default `npx,uvx,node,python3`).
  - `skills_server.py` wraps `SkillRegistry` in an official `mcp.server.lowlevel.Server` (`standly-skills`) served via `StreamableHTTPSessionManager` at `/internal/mcp/server`, exposing all 7 built-in skills as MCP tools with runtime JSON Schema validation and async cancellation.
  - **Example MCP Server Configurations** (configured via `/integrations` or `POST /api/mcp/servers`):
    - *Streamable HTTP*: `{"name": "Docs MCP", "transport": "streamable_http", "endpoint_url": "https://mcp.example.com/mcp", "timeout_seconds": 45, "secrets": {"bearer_token": "env:MCP_API_TOKEN"}, "approval_required_tools": ["publish_doc"]}`
    - *Stdio (allowlisted)*: `{"name": "Local Repo MCP", "transport": "stdio", "command": "npx", "args": ["-y", "@modelcontextprotocol/server-filesystem", "/workspace"], "timeout_seconds": 30}`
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
