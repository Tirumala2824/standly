"""Internal Model Context Protocol (MCP) JSON-RPC 2.0 bridge in ai-service."""
from __future__ import annotations

from typing import Any

from fastapi import APIRouter, Depends
from pydantic import BaseModel, Field
from standly_extensions import ExecutionContext, plugin_registry
from standly_mcp import JsonRpcRequest, StandlyMcpServer

from ..auth import require_internal_token
from ..skills import registry as skill_registry

router = APIRouter(
    prefix="/internal/mcp",
    tags=["mcp"],
    dependencies=[Depends(require_internal_token)],
)


def _get_mcp_server() -> StandlyMcpServer:
    skill_registry.discover_builtins()
    plugin_registry.discover_builtins()
    return StandlyMcpServer(skill_registry, plugin_registry)


class McpRpcEnvelope(BaseModel):
    request: JsonRpcRequest
    context: ExecutionContext | None = None


@router.get("/info")
def mcp_info() -> dict[str, Any]:
    srv = _get_mcp_server()
    info = srv.server_info()
    info["tools"] = srv.list_tools()
    info["resources"] = srv.list_resources()
    return info


@router.post("/rpc")
def mcp_rpc(body: McpRpcEnvelope) -> dict[str, Any]:
    srv = _get_mcp_server()
    resp = srv.handle_request(body.request, context=body.context)
    return resp.to_dict()
