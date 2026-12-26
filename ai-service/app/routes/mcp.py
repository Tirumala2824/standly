"""Internal MCP bridge & skills server routes (protected by X-Standly-Internal-Token)."""
from __future__ import annotations

import asyncio
from typing import Any

from fastapi import APIRouter, Depends, HTTPException, Request, Response
from pydantic import BaseModel, Field
from starlette.types import Receive, Scope, Send

from ..auth import require_internal_token
from ..mcp import (
    McpBridgeError,
    McpServerSpec,
    McpValidationError,
    StdioCommandNotAllowedError,
    bridge_manager,
)

router = APIRouter(
    prefix="/internal/mcp",
    tags=["mcp"],
    dependencies=[Depends(require_internal_token)],
)


class McpServerSpecIn(BaseModel):
    server_id: str = Field(..., min_length=1)
    transport: str = Field(..., pattern="^(streamable_http|stdio)$")
    endpoint_url: str | None = None
    command: str | None = None
    args: list[str] = Field(default_factory=list)
    headers: dict[str, str] = Field(default_factory=dict)
    secrets: dict[str, str] = Field(default_factory=dict)
    timeout_seconds: float = Field(default=30.0, ge=1.0, le=300.0)

    def to_spec(self) -> McpServerSpec:
        return McpServerSpec(
            server_id=self.server_id,
            transport=self.transport,
            endpoint_url=self.endpoint_url,
            command=self.command,
            args=tuple(self.args),
            headers=self.headers,
            secrets=self.secrets,
            timeout_seconds=self.timeout_seconds,
        )


class McpListToolsIn(BaseModel):
    server: McpServerSpecIn
    refresh: bool = False


class McpCallToolIn(BaseModel):
    server: McpServerSpecIn
    tool_name: str = Field(..., min_length=1)
    arguments: dict[str, Any] = Field(default_factory=dict)
    call_id: str | None = None
    timeout_seconds: float | None = Field(default=None, ge=1.0, le=300.0)
    input_schema: dict[str, Any] | None = None


class McpCancelIn(BaseModel):
    reason: str | None = None


class _AsgiBridgeResponse(Response):
    """Delegates ASGI request handling to the MCP StreamableHTTPSessionManager."""

    def __init__(self, session_manager: Any) -> None:
        super().__init__()
        self._session_manager = session_manager

    async def __call__(self, scope: Scope, receive: Receive, send: Send) -> None:
        await self._session_manager.handle_request(scope, receive, send)


@router.post("/servers/test")
async def test_mcp_server(body: McpServerSpecIn) -> dict[str, Any]:
    try:
        return await bridge_manager.test_and_discover(body.to_spec())
    except StdioCommandNotAllowedError as exc:
        raise HTTPException(status_code=403, detail=str(exc)) from exc
    except McpValidationError as exc:
        raise HTTPException(status_code=422, detail=str(exc)) from exc
    except asyncio.TimeoutError as exc:
        raise HTTPException(status_code=504, detail="MCP server connection timed out") from exc
    except Exception as exc:
        raise HTTPException(status_code=502, detail=f"MCP connection failed: {exc}") from exc


@router.post("/servers/tools")
async def list_mcp_server_tools(body: McpListToolsIn) -> dict[str, Any]:
    try:
        tools = await bridge_manager.list_tools(body.server.to_spec(), refresh=body.refresh)
        return {"tools": tools}
    except StdioCommandNotAllowedError as exc:
        raise HTTPException(status_code=403, detail=str(exc)) from exc
    except McpValidationError as exc:
        raise HTTPException(status_code=422, detail=str(exc)) from exc
    except asyncio.TimeoutError as exc:
        raise HTTPException(status_code=504, detail="MCP tool discovery timed out") from exc
    except Exception as exc:
        raise HTTPException(status_code=502, detail=f"MCP tool discovery failed: {exc}") from exc


@router.post("/servers/call")
async def call_mcp_tool(body: McpCallToolIn) -> dict[str, Any]:
    try:
        return await bridge_manager.call_tool(
            body.server.to_spec(),
            body.tool_name,
            body.arguments,
            call_id=body.call_id,
            timeout_seconds=body.timeout_seconds,
            input_schema=body.input_schema,
        )
    except StdioCommandNotAllowedError as exc:
        raise HTTPException(status_code=403, detail=str(exc)) from exc
    except McpValidationError as exc:
        raise HTTPException(status_code=422, detail=str(exc)) from exc
    except asyncio.CancelledError as exc:
        raise HTTPException(status_code=499, detail="MCP tool call cancelled") from exc
    except asyncio.TimeoutError as exc:
        raise HTTPException(status_code=504, detail="MCP tool call timed out") from exc
    except McpBridgeError as exc:
        raise HTTPException(status_code=502, detail=str(exc)) from exc
    except Exception as exc:
        raise HTTPException(status_code=502, detail=f"MCP tool call failed: {exc}") from exc


@router.post("/calls/{call_id}/cancel")
async def cancel_mcp_call(call_id: str, body: McpCancelIn | None = None) -> dict[str, Any]:
    reason = body.reason if body else None
    cancelled = await bridge_manager.cancel_call(call_id, reason=reason)
    return {"cancelled": cancelled, "call_id": call_id}


@router.post("/servers/{server_id}/disconnect")
async def disconnect_mcp_server(server_id: str) -> dict[str, Any]:
    disconnected = await bridge_manager.disconnect_server(server_id)
    return {"disconnected": disconnected, "server_id": server_id}


@router.api_route("/server", methods=["GET", "POST", "DELETE"])
async def mcp_skills_server_endpoint(request: Request) -> Response:
    session_manager = getattr(request.app.state, "mcp_skills_session_manager", None)
    if session_manager is None:
        raise HTTPException(status_code=503, detail="MCP skills server session manager not initialized")
    return _AsgiBridgeResponse(session_manager)
