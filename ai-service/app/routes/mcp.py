"""Internal Model Context Protocol (MCP) JSON-RPC 2.0 bridge in ai-service.

Exposes `/internal/mcp/info` and `/internal/mcp/rpc` backed by `standly-mcp`, which bridges the async
`SkillRegistry` and the plugin registry into MCP tools. Every tool call is routed through the registries'
own `execute()` so enable/disable lifecycle, RBAC, rule-3 guards, and human-in-the-loop approval apply.
"""
from __future__ import annotations

import functools
from typing import Any

import anyio.from_thread
from fastapi import APIRouter, Depends, Request
from pydantic import BaseModel
from standly_extensions import ExecutionContext, plugin_registry
from standly_mcp import JsonRpcRequest, StandlyMcpServer

from ..auth import require_internal_token
from ..schemas import SkillExecuteResponse, SkillMetadata
from ..skills import SkillRegistry, registry

router = APIRouter(
    prefix="/internal/mcp",
    tags=["mcp"],
    dependencies=[Depends(require_internal_token)],
)


class _BlockingSkillRegistry:
    """Blocking view of the async `SkillRegistry` for the synchronous `standly-mcp` server.

    Only used from FastAPI's worker threads: `execute()` hands the coroutine back to the event loop so
    the registry's lifecycle, permission, and approval gates run unchanged.
    """

    def __init__(self, skill_registry: SkillRegistry) -> None:
        self._registry = skill_registry

    def list_metadata(self) -> list[SkillMetadata]:
        return self._registry.list_metadata()

    def execute(
        self,
        skill_id: str,
        payload: dict[str, Any],
        config: dict[str, Any] | None = None,
        context: ExecutionContext | None = None,
    ) -> SkillExecuteResponse:
        return anyio.from_thread.run(
            functools.partial(self._registry.execute, skill_id, payload, config, context=context)
        )


def _get_registry(request: Request) -> SkillRegistry:
    return getattr(request.app.state, "skill_registry", registry)


def _get_mcp_server(skill_registry: SkillRegistry) -> StandlyMcpServer:
    skill_registry.discover()
    plugin_registry.discover_builtins()
    return StandlyMcpServer(_BlockingSkillRegistry(skill_registry), plugin_registry)


class McpRpcEnvelope(BaseModel):
    request: JsonRpcRequest
    context: ExecutionContext | None = None


@router.get("/info")
def mcp_info(
    skill_registry: SkillRegistry = Depends(_get_registry),  # noqa: B008
) -> dict[str, Any]:
    srv = _get_mcp_server(skill_registry)
    info = srv.server_info()
    info["tools"] = srv.list_tools()
    info["resources"] = srv.list_resources()
    return info


@router.post("/rpc")
def mcp_rpc(
    body: McpRpcEnvelope,
    skill_registry: SkillRegistry = Depends(_get_registry),  # noqa: B008
) -> dict[str, Any]:
    srv = _get_mcp_server(skill_registry)
    resp = srv.handle_request(body.request, context=body.context)
    return resp.to_dict()
