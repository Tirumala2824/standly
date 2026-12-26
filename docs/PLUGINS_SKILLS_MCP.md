# Standly Plugins, Skills & MCP Architecture

Standly's extension architecture is organized into explicit, testable packages under `packages/` with strict adherence to every non-negotiable rule in `CLAUDE.md`.

## Package Boundaries

| Package | Responsibility | Consumed By |
|---|---|---|
| `packages/standly-core` | Shared PII redaction (`redact_pii`, `redact_structure`) and product-rule guards (`assert_no_performance_scoring`, `assert_cited_evidence`, `assert_reported_not_auto_verified`). | `standly-extensions`, `standly-mcp`, `ai-service` |
| `packages/standly-extensions` | Production `Plugin` & `Skill` protocols, discovery/registration, JSON Schema config & input validation, per-extension timeouts, RBAC permission boundaries, lifecycle management (`initialize`, `health_check`, `enable`, `disable`, `shutdown`), and mandatory human-in-the-loop (HITL) approval gate. | `ai-service`, `standly-mcp` |
| `packages/standly-mcp` | Model Context Protocol (MCP) JSON-RPC 2.0 server (`initialize`, `ping`, `tools/list`, `tools/call`, `resources/list`, `resources/read`) bridging skills, plugins, and product-rule resources over **stdio** and **internal HTTP**. | `ai-service`, local MCP clients |

## Lifecycle & Safeguards

The AI service runs built-in and entry-point skills through its async registry. It validates input, config, and output with JSON Schema Draft 2020-12, applies timeouts, and reports per-skill health at `/health` and `/ready`. A disabled skill must not run through either the skills API or MCP.

The shared extension package provides the following lifecycle for plugins and its standalone skills:
1. **Discovery & registration**: Auto-discovery via `discover_package` / `discover_builtins` or explicit `register()`.
2. **Configuration & schema validation**: `configure(config)` and `execute(payload)` validate against JSON Schema Draft-07 subsets (`required`, `type`, `enum`, `minLength`, `maxLength`, `minimum`, `maximum`, `additionalProperties`).
3. **Permission boundaries**: `ExecutionContext(actor, permissions, approved_by)` checks `required_permissions` before execution.
4. **Timeouts**: Executed on a bounded worker pool with per-extension `timeout_seconds` (raises `PluginTimeoutError` / `SkillTimeoutError` -> HTTP `504`).
5. **Lifecycle management**: `initialize_all()` -> `health_check()` -> `enable()` / `disable()` -> `shutdown_all()` wired into FastAPI's `lifespan`.
6. **Non-negotiable product rules**:
   - **Rule 1 (Cited evidence)**: `StandupDigestPlugin` rejects any insight without cited `evidence`.
   - **Rule 3 (No performance scoring)**: `assert_no_performance_scoring()` rejects forbidden performance/ranking/disciplinary fields or prompt intents across all plugins, skills, and MCP calls.
   - **Rule 5 (Human-in-the-loop)**: Extensions with `requires_human_approval=True` pause execution and return a structured `ApprovalProposal` until an authenticated human lead explicitly approves (`human_approved=true`).
   - **Rule 8 (PII redaction)**: All outputs and approval proposals pass through `redact_structure()`.

## Built-in Example Plugins

- **`standup-digest-formatter`** (read-only): Formats cited insights into `markdown`, `slack`, or `voice` digests. Rejects uncited insights and redacts PII.
- **`blocker-escalation-relay`** (consequential, HITL-gated): Requires `connectors:manage` and explicit human approval before preparing a recurring-blocker escalation payload.

## Model Context Protocol (MCP) Integration

MCP is intentionally scoped to exposing Standly's **guarded skills, plugins, and governance resources** to AI agents and IDEs without granting raw database access or bypassing RBAC/PII/HITL rules.

### Transports
- **MCP gateway**: `POST /api/mcp` forwards session-aware requests to the AI service. `/api/mcp/servers` manages outbound server connections and tool policies. These endpoints are separate from the plugin bridge.
- **Plugin bridge** (authenticated via `backend-rs` RBAC + CSRF + audit log):
  - `GET /api/mcp/info`
  - `POST /api/mcp/rpc`
- **Local stdio** (for IDE / desktop MCP clients):
  ```bash
  cd ai-service && .venv/bin/python -m standly_mcp.stdio
  ```
  Configure `STANDLY_MCP_STDIO_PERMISSIONS=skills:run` (defaults to read-only `skills:run`).
