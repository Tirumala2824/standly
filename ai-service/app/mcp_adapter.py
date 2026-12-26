"""MCP Server adapter wrapping Standly's SkillRegistry using the official `mcp` Python SDK."""
from __future__ import annotations

import asyncio
import json
import logging
import uuid
from typing import Any

import jsonschema
import mcp.types as mcp_types
from mcp.server.lowlevel import Server

from .skills import SkillError, SkillNotFoundError, SkillRegistry
from .skills import registry as default_registry

logger = logging.getLogger("standly.ai.mcp")

SUPPORTED_PROTOCOL_VERSION = "2025-03-26"
SERVER_NAME = "standly-ai-skills"
SERVER_VERSION = "1.0.0"

# Standard JSON-RPC 2.0 error codes
ERR_PARSE = -32700
ERR_INVALID_REQUEST = -32600
ERR_METHOD_NOT_FOUND = -32601
ERR_INVALID_PARAMS = -32602
ERR_INTERNAL = -32603
ERR_CANCELLED = -32800


def _skill_to_mcp_tool(meta: Any) -> mcp_types.Tool:
    input_schema = meta.input_schema or {"type": "object", "properties": {}}
    kwargs: dict[str, Any] = {
        "name": meta.id,
        "description": f"{meta.name} (v{meta.version}): {meta.description}",
        "inputSchema": input_schema,
        "annotations": mcp_types.ToolAnnotations(
            title=meta.name,
            read_only_hint=not meta.requires_human_approval,
            destructive_hint=False,
            idempotent_hint=not meta.requires_human_approval,
            open_world_hint=False,
        ),
    }
    if meta.output_schema:
        kwargs["outputSchema"] = meta.output_schema
    return mcp_types.Tool(**kwargs)


class SkillMcpAdapter:
    """Bridges `SkillRegistry` to MCP JSON-RPC 2.0 using official `mcp` SDK primitives."""

    def __init__(self, skill_registry: SkillRegistry | None = None) -> None:
        self._registry = skill_registry or default_registry
        self._in_flight: dict[str, asyncio.Task[Any]] = {}
        self._cancelled_ids: set[str] = set()
        self.server = Server(SERVER_NAME, version=SERVER_VERSION)
        self._wire_lowlevel_handlers()

    def _wire_lowlevel_handlers(self) -> None:
        if hasattr(self.server, "list_tools") and hasattr(self.server, "call_tool"):
            @self.server.list_tools()
            async def _list_tools() -> list[mcp_types.Tool]:
                return self.list_tools()

            @self.server.call_tool()
            async def _call_tool(
                name: str, arguments: dict[str, Any] | None
            ) -> list[mcp_types.TextContent]:
                result = await self.call_tool(name, arguments or {})
                return [c for c in result.content if isinstance(c, mcp_types.TextContent)]
        elif hasattr(self.server, "add_request_handler"):
            async def _handle_list_tools(_ctx: Any, _params: Any) -> mcp_types.ListToolsResult:
                return mcp_types.ListToolsResult(tools=self.list_tools())

            async def _handle_call_tool(_ctx: Any, params: Any) -> mcp_types.CallToolResult:
                name = getattr(params, "name", "")
                args = getattr(params, "arguments", None) or {}
                return await self.call_tool(name, args)

            self.server.add_request_handler(
                "tools/list",
                mcp_types.PaginatedRequestParams,
                _handle_list_tools,
            )
            self.server.add_request_handler(
                "tools/call",
                mcp_types.CallToolRequestParams,
                _handle_call_tool,
            )

    def list_tools(self) -> list[mcp_types.Tool]:
        return [_skill_to_mcp_tool(meta) for meta in self._registry.list_metadata() if meta.enabled]

    async def call_tool(
        self,
        name: str,
        arguments: dict[str, Any],
        request_key: str | None = None,
    ) -> mcp_types.CallToolResult:
        try:
            meta = self._registry.get_metadata(name)
        except SkillNotFoundError as exc:
            raise ValueError(str(exc)) from exc

        if not meta.enabled:
            raise SkillError(f"skill '{name}' is disabled")

        # Validate inputs against skill JSON Schema before execution
        if meta.input_schema:
            try:
                jsonschema.validate(instance=arguments, schema=meta.input_schema)
            except jsonschema.ValidationError as exc:
                path = ".".join(str(p) for p in exc.absolute_path) or "$"
                raise ValueError(f"Input schema validation failed at {path}: {exc.message}") from exc

        if request_key and request_key in self._cancelled_ids:
            self._cancelled_ids.discard(request_key)
            raise asyncio.CancelledError("Request cancelled before execution")

        task = asyncio.create_task(self._registry.execute(name, arguments, config=None))
        if request_key:
            self._in_flight[request_key] = task

        try:
            exec_res = await task
        finally:
            if request_key:
                self._in_flight.pop(request_key, None)
                self._cancelled_ids.discard(request_key)

        if exec_res.approval_required:
            # CLAUDE.md rule 5: the gateway never carries human approval, so consequential skills only
            # ever return their advisory proposal here; a human must approve through the approval flow.
            pending = {**exec_res.output, "approval_required": True}
            logger.info("mcp_tool_pending_approval skill=%s", name)
            return mcp_types.CallToolResult(
                content=[mcp_types.TextContent(type="text", text=json.dumps(pending, ensure_ascii=False))],
                structured_content=pending,
                is_error=False,
            )

        output = exec_res.output
        # Validate outputs against skill JSON Schema if defined
        if meta.output_schema:
            try:
                jsonschema.validate(instance=output, schema=meta.output_schema)
            except jsonschema.ValidationError as exc:
                logger.warning("skill=%s output schema mismatch: %s", name, exc.message)

        text_payload = json.dumps(output, ensure_ascii=False)
        return mcp_types.CallToolResult(
            content=[mcp_types.TextContent(type="text", text=text_payload)],
            structured_content=output,
            is_error=False,
        )

    def cancel_request(self, request_id: str | int | None) -> bool:
        if request_id is None:
            return False
        key = str(request_id)
        task = self._in_flight.get(key)
        if task is not None and not task.done():
            task.cancel()
            return True
        self._cancelled_ids.add(key)
        return False

    async def handle_jsonrpc(
        self,
        payload: dict[str, Any],
        session_id: str | None = None,
    ) -> tuple[dict[str, Any] | None, str]:
        """Handle a single JSON-RPC 2.0 message for MCP Streamable HTTP.

        Returns `(response_dict_or_none, session_id)`. Notifications return `None`.
        """
        active_session = session_id or str(uuid.uuid4())
        if not isinstance(payload, dict) or payload.get("jsonrpc") != "2.0" or "method" not in payload:
            return (
                self._error_response(
                    payload.get("id") if isinstance(payload, dict) else None,
                    ERR_INVALID_REQUEST,
                    "Invalid JSON-RPC 2.0 request",
                ),
                active_session,
            )

        method = str(payload["method"])
        req_id = payload.get("id")
        params = payload.get("params") or {}
        if not isinstance(params, dict):
            if req_id is None:
                return None, active_session
            return (
                self._error_response(req_id, ERR_INVALID_PARAMS, "params must be a JSON object"),
                active_session,
            )

        # Notifications (no id)
        if method == "notifications/initialized":
            return None, active_session

        if method == "notifications/cancelled":
            target_id = params.get("requestId")
            self.cancel_request(target_id)
            logger.info("mcp_cancelled request_id=%s", target_id)
            return None, active_session

        if req_id is None:
            # Unknown notification: acknowledge without response body per JSON-RPC 2.0
            return None, active_session

        if method == "initialize":
            client_proto = params.get("protocolVersion")
            negotiated = client_proto if isinstance(client_proto, str) and client_proto else SUPPORTED_PROTOCOL_VERSION
            init_result = mcp_types.InitializeResult(
                protocol_version=negotiated,
                capabilities=mcp_types.ServerCapabilities(
                    tools=mcp_types.ToolsCapability(list_changed=False),
                    resources=mcp_types.ResourcesCapability(subscribe=False, list_changed=False),
                    prompts=mcp_types.PromptsCapability(list_changed=False),
                ),
                server_info=mcp_types.Implementation(
                    name=SERVER_NAME,
                    version=SERVER_VERSION,
                ),
                instructions="Standly AI Skills MCP Server. All skills preserve Standly's no-scoring and PII-redaction guardrails.",
            )
            return self._ok_response(req_id, init_result.model_dump(by_alias=True, exclude_none=True)), active_session

        if method == "ping":
            return self._ok_response(req_id, {}), active_session

        if method == "tools/list":
            tools_res = mcp_types.ListToolsResult(tools=self.list_tools())
            return self._ok_response(req_id, tools_res.model_dump(by_alias=True, exclude_none=True)), active_session

        if method == "resources/list":
            res = mcp_types.ListResourcesResult(resources=[])
            return self._ok_response(req_id, res.model_dump(by_alias=True, exclude_none=True)), active_session

        if method == "prompts/list":
            prompts_res = mcp_types.ListPromptsResult(prompts=[])
            return self._ok_response(req_id, prompts_res.model_dump(by_alias=True, exclude_none=True)), active_session

        if method == "tools/call":
            tool_name = params.get("name")
            arguments = params.get("arguments")
            if not isinstance(tool_name, str) or not tool_name.strip():
                return (
                    self._error_response(req_id, ERR_INVALID_PARAMS, "Missing required string parameter 'name'"),
                    active_session,
                )
            if arguments is None:
                arguments = {}
            if not isinstance(arguments, dict):
                return (
                    self._error_response(req_id, ERR_INVALID_PARAMS, "Parameter 'arguments' must be an object"),
                    active_session,
                )
            try:
                call_res = await self.call_tool(tool_name, arguments, request_key=str(req_id))
                return (
                    self._ok_response(req_id, call_res.model_dump(by_alias=True, exclude_none=True)),
                    active_session,
                )
            except asyncio.CancelledError:
                return (
                    self._error_response(req_id, ERR_CANCELLED, "Tool execution cancelled"),
                    active_session,
                )
            except ValueError as exc:
                return (
                    self._error_response(req_id, ERR_INVALID_PARAMS, str(exc)),
                    active_session,
                )
            except SkillError as exc:
                return (
                    self._error_response(req_id, ERR_INTERNAL, str(exc)),
                    active_session,
                )
            except Exception as exc:  # pragma: no cover - defensive guard
                logger.exception("mcp tools/call failed tool=%s", tool_name)
                return (
                    self._error_response(req_id, ERR_INTERNAL, f"Tool execution error: {exc}"),
                    active_session,
                )

        return (
            self._error_response(req_id, ERR_METHOD_NOT_FOUND, f"Method not found: {method}"),
            active_session,
        )

    @staticmethod
    def _ok_response(req_id: Any, result: dict[str, Any]) -> dict[str, Any]:
        return mcp_types.JSONRPCResponse(jsonrpc="2.0", id=req_id, result=result).model_dump(
            by_alias=True, exclude_none=True
        )

    @staticmethod
    def _error_response(req_id: Any, code: int, message: str) -> dict[str, Any]:
        return {
            "jsonrpc": "2.0",
            "id": req_id,
            "error": {"code": code, "message": message},
        }


mcp_adapter = SkillMcpAdapter(default_registry)
