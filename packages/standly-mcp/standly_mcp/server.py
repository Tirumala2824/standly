"""Standly Model Context Protocol (MCP) Server.

Bridges Standly's `SkillRegistry` and `PluginRegistry` into MCP tools and
read-only governance resources. Every tool call enforces:
- JSON Schema input validation
- RBAC permission checks
- Per-tool execution timeouts
- PII redaction on outputs (CLAUDE.md rule 8)
- Prohibition of performance scoring / rankings (CLAUDE.md rule 3)
- Mandatory human-in-the-loop approval for consequential tools (CLAUDE.md rule 5)
"""
from __future__ import annotations

import json
from typing import Any

from standly_core import ProductRuleViolation, assert_no_performance_scoring, redact_structure
from standly_extensions import (
    ExecutionContext,
    PluginError,
    PluginNotFoundError,
    PluginPermissionError,
    PluginRegistry,
    PluginTimeoutError,
    SkillError,
    SkillNotFoundError,
    SkillPermissionError,
    SkillRegistry,
    SkillTimeoutError,
)

from .protocol import (
    ERR_FORBIDDEN,
    ERR_INTERNAL,
    ERR_INVALID_PARAMS,
    ERR_METHOD_NOT_FOUND,
    ERR_RULE_VIOLATION,
    ERR_TIMEOUT,
    JsonRpcError,
    JsonRpcRequest,
    JsonRpcResponse,
    MCP_PROTOCOL_VERSION,
)


class StandlyMcpServer:
    """Protocol-agnostic MCP server usable over stdio or internal HTTP JSON-RPC."""

    def __init__(
        self,
        skill_registry: SkillRegistry,
        plugin_registry: PluginRegistry,
        *,
        server_name: str = "standly-mcp",
        server_version: str = "1.0.0",
    ) -> None:
        self._skills = skill_registry
        self._plugins = plugin_registry
        self._server_name = server_name
        self._server_version = server_version

    def server_info(self) -> dict[str, Any]:
        return {
            "name": self._server_name,
            "version": self._server_version,
            "protocolVersion": MCP_PROTOCOL_VERSION,
            "transports": ["stdio", "http-jsonrpc"],
            "capabilities": {
                "tools": {"listChanged": False},
                "resources": {"subscribe": False, "listChanged": False},
            },
            "tools_count": len(self.list_tools()),
            "resources_count": len(self.list_resources()),
            "safeguards": [
                "JSON Schema input validation",
                "RBAC permission checks per tool",
                "Per-tool execution timeout",
                "PII redaction on outputs",
                "No performance scoring/ranking (CLAUDE.md rule 3)",
                "Human-in-the-loop approval required for consequential tools (CLAUDE.md rule 5)",
            ],
        }

    def list_tools(self) -> list[dict[str, Any]]:
        tools: list[dict[str, Any]] = []
        for meta in self._skills.list_metadata():
            if not meta.enabled:
                continue
            tools.append(
                {
                    "name": f"skill.{meta.id}",
                    "description": f"[Skill · {meta.category}] {meta.description}",
                    "inputSchema": meta.input_schema,
                    "annotations": {
                        "extensionType": "skill",
                        "extensionId": meta.id,
                        "readOnlyHint": not meta.requires_human_approval,
                        "requiresHumanApproval": meta.requires_human_approval,
                        "requiredPermissions": meta.required_permissions,
                        "timeoutSeconds": meta.timeout_seconds,
                    },
                }
            )
        for manifest in self._plugins.list_manifests():
            if not manifest.enabled:
                continue
            tools.append(
                {
                    "name": f"plugin.{manifest.id}",
                    "description": f"[Plugin · {manifest.category}] {manifest.description}",
                    "inputSchema": manifest.input_schema or {"type": "object"},
                    "annotations": {
                        "extensionType": "plugin",
                        "extensionId": manifest.id,
                        "readOnlyHint": not manifest.requires_human_approval,
                        "requiresHumanApproval": manifest.requires_human_approval,
                        "requiredPermissions": manifest.required_permissions,
                        "timeoutSeconds": manifest.timeout_seconds,
                    },
                }
            )
        return tools

    def list_resources(self) -> list[dict[str, Any]]:
        return [
            {
                "uri": "standly://rules/product-guarantees",
                "name": "Standly Non-Negotiable Product Rules",
                "description": "Summary of Standly's product safeguards (cited evidence, no performance scoring, human approval, PII redaction).",
                "mimeType": "application/json",
            },
            {
                "uri": "standly://catalog/skills",
                "name": "Registered Standly AI Skills",
                "description": "Metadata and schemas for all registered Standly AI skills.",
                "mimeType": "application/json",
            },
            {
                "uri": "standly://catalog/plugins",
                "name": "Registered Standly Plugins",
                "description": "Manifests, lifecycle states, and approval requirements for all registered plugins.",
                "mimeType": "application/json",
            },
        ]

    def read_resource(self, uri: str) -> dict[str, Any]:
        if uri == "standly://rules/product-guarantees":
            payload = {
                "rules": [
                    "Every generated insight must cite its source updates (evidence field).",
                    "Mentions of another employee are never assumed to be dependencies.",
                    "Standly never evaluates employee performance or recommends discipline.",
                    "Reported completion is never automatically verified completion.",
                    "Human approval is required for consequential actions; alerts are advisory only.",
                    "Calls respect consent and calling windows.",
                    "Transcripts are PII-redacted before storage, logging, or model calls.",
                ]
            }
        elif uri == "standly://catalog/skills":
            payload = {"skills": [m.model_dump() for m in self._skills.list_metadata()]}
        elif uri == "standly://catalog/plugins":
            payload = {"plugins": [m.model_dump() for m in self._plugins.list_manifests()]}
        else:
            raise KeyError(f"Unknown MCP resource URI: {uri}")

        return {
            "contents": [
                {
                    "uri": uri,
                    "mimeType": "application/json",
                    "text": json.dumps(payload, indent=2),
                }
            ]
        }

    def call_tool(
        self,
        name: str,
        arguments: dict[str, Any],
        context: ExecutionContext | None = None,
    ) -> dict[str, Any]:
        # Enforce Rule 3 before dispatch.
        assert_no_performance_scoring(arguments)

        if name.startswith("skill."):
            skill_id = name.removeprefix("skill.")
            res = self._skills.execute(skill_id, arguments, context=context)
            redacted = redact_structure(res.model_dump())
            return {
                "content": [{"type": "text", "text": json.dumps(redacted, indent=2)}],
                "structuredContent": redacted,
                "isError": not res.ok and not res.approval_required,
            }

        if name.startswith("plugin."):
            plugin_id = name.removeprefix("plugin.")
            res = self._plugins.execute(plugin_id, arguments, context=context)
            redacted = redact_structure(res.model_dump())
            return {
                "content": [{"type": "text", "text": json.dumps(redacted, indent=2)}],
                "structuredContent": redacted,
                "isError": not res.ok and not res.approval_required,
            }

        raise KeyError(f"Unknown MCP tool '{name}'")

    def handle_request(
        self,
        request: JsonRpcRequest,
        context: ExecutionContext | None = None,
    ) -> JsonRpcResponse:
        method = request.method
        params = request.params or {}

        try:
            if method == "initialize":
                return JsonRpcResponse(
                    id=request.id,
                    result={
                        "protocolVersion": MCP_PROTOCOL_VERSION,
                        "serverInfo": {
                            "name": self._server_name,
                            "version": self._server_version,
                        },
                        "capabilities": {
                            "tools": {"listChanged": False},
                            "resources": {"subscribe": False, "listChanged": False},
                        },
                    },
                )
            if method == "ping":
                return JsonRpcResponse(id=request.id, result={"ok": True})
            if method == "tools/list":
                return JsonRpcResponse(id=request.id, result={"tools": self.list_tools()})
            if method == "resources/list":
                return JsonRpcResponse(
                    id=request.id, result={"resources": self.list_resources()}
                )
            if method == "resources/read":
                uri = params.get("uri")
                if not isinstance(uri, str) or not uri.strip():
                    return JsonRpcResponse(
                        id=request.id,
                        error=JsonRpcError(
                            code=ERR_INVALID_PARAMS,
                            message="resources/read requires a non-empty 'uri' string.",
                        ),
                    )
                return JsonRpcResponse(id=request.id, result=self.read_resource(uri))
            if method == "tools/call":
                tool_name = params.get("name")
                arguments = params.get("arguments") or {}
                if not isinstance(tool_name, str) or not tool_name.strip():
                    return JsonRpcResponse(
                        id=request.id,
                        error=JsonRpcError(
                            code=ERR_INVALID_PARAMS,
                            message="tools/call requires a non-empty 'name' string.",
                        ),
                    )
                if not isinstance(arguments, dict):
                    return JsonRpcResponse(
                        id=request.id,
                        error=JsonRpcError(
                            code=ERR_INVALID_PARAMS,
                            message="tools/call 'arguments' must be a JSON object.",
                        ),
                    )
                return JsonRpcResponse(
                    id=request.id,
                    result=self.call_tool(tool_name, arguments, context=context),
                )

            return JsonRpcResponse(
                id=request.id,
                error=JsonRpcError(
                    code=ERR_METHOD_NOT_FOUND,
                    message=f"Unsupported MCP method '{method}'.",
                ),
            )
        except ProductRuleViolation as exc:
            return JsonRpcResponse(
                id=request.id,
                error=JsonRpcError(code=ERR_RULE_VIOLATION, message=str(exc)),
            )
        except (SkillPermissionError, PluginPermissionError) as exc:
            return JsonRpcResponse(
                id=request.id,
                error=JsonRpcError(code=ERR_FORBIDDEN, message=str(exc)),
            )
        except (SkillTimeoutError, PluginTimeoutError) as exc:
            return JsonRpcResponse(
                id=request.id,
                error=JsonRpcError(code=ERR_TIMEOUT, message=str(exc)),
            )
        except (KeyError, SkillNotFoundError, PluginNotFoundError, SkillError, PluginError, ValueError) as exc:
            return JsonRpcResponse(
                id=request.id,
                error=JsonRpcError(code=ERR_INVALID_PARAMS, message=str(exc)),
            )
        except Exception as exc:
            return JsonRpcResponse(
                id=request.id,
                error=JsonRpcError(code=ERR_INTERNAL, message=f"Internal MCP error: {exc}"),
            )
