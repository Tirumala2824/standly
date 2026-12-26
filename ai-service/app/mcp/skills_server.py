"""MCP Server interface wrapping Standly's SkillRegistry using the official Python `mcp` SDK.

Exposes all registered built-in skills as MCP tools with runtime JSON Schema
validation against `SkillMetadata.input_schema` and async cancellation support.
"""
from __future__ import annotations

import asyncio
import json
from typing import Any

import mcp.types as types
from mcp.server.lowlevel import Server
from mcp.server.streamable_http_manager import StreamableHTTPSessionManager
from mcp.shared.exceptions import MCPError

from ..skills import SkillError, SkillNotFoundError, SkillRegistry, registry
from .bridge import McpValidationError, validate_tool_arguments


def create_skills_mcp_server(skill_registry: SkillRegistry | None = None) -> Server[Any]:
    """Create an official MCP `Server` backed by Standly's `SkillRegistry`."""
    reg = skill_registry or registry

    async def on_list_tools(
        _ctx: Any, _params: types.PaginatedRequestParams | None
    ) -> types.ListToolsResult:
        reg.discover_builtins()
        tools = [
            types.Tool(
                name=meta.id,
                title=meta.name,
                description=meta.description,
                inputSchema=meta.input_schema,
                outputSchema=meta.output_schema,
            )
            for meta in reg.list_metadata()
            if meta.enabled
        ]
        return types.ListToolsResult(tools=tools)

    async def on_call_tool(
        ctx: Any, params: types.CallToolRequestParams
    ) -> types.CallToolResult:
        reg.discover_builtins()
        tool_name = params.name
        arguments = dict(params.arguments or {})

        try:
            skill = reg.get(tool_name)
        except SkillNotFoundError as exc:
            raise MCPError(
                types.ErrorData(code=types.INVALID_PARAMS, message=str(exc))
            ) from exc

        meta = skill.metadata
        if not meta.enabled:
            raise MCPError(
                types.ErrorData(
                    code=types.INVALID_PARAMS,
                    message=f"Skill '{tool_name}' is disabled",
                )
            )

        try:
            validate_tool_arguments(arguments, meta.input_schema)
        except McpValidationError as exc:
            raise MCPError(
                types.ErrorData(code=types.INVALID_PARAMS, message=str(exc))
            ) from exc

        if getattr(ctx, "is_cancelled", False):
            raise asyncio.CancelledError("MCP tool call cancelled before execution")

        try:
            response = await asyncio.to_thread(reg.execute, tool_name, arguments)
        except asyncio.CancelledError:
            raise
        except (SkillError, ValueError) as exc:
            return types.CallToolResult(
                content=[types.TextContent(type="text", text=str(exc))],
                isError=True,
            )

        if getattr(ctx, "is_cancelled", False):
            raise asyncio.CancelledError("MCP tool call cancelled during execution")

        output = response.output
        return types.CallToolResult(
            content=[types.TextContent(type="text", text=json.dumps(output))],
            structuredContent=output,
            isError=False,
        )

    return Server(
        name="standly-skills",
        version="1.0.0",
        instructions="Standly AI & Skills MCP server exposing built-in standup intelligence skills.",
        on_list_tools=on_list_tools,
        on_call_tool=on_call_tool,
    )


def create_skills_session_manager(
    server: Server[Any] | None = None,
) -> StreamableHTTPSessionManager:
    """Create a stateless JSON-response Streamable HTTP session manager for proxying."""
    srv = server or create_skills_mcp_server()
    return StreamableHTTPSessionManager(
        app=srv,
        json_response=True,
        stateless=True,
    )


skills_mcp_server = create_skills_mcp_server(registry)
