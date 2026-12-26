"""Internal MCP Streamable HTTP endpoint exposing Standly skills to backend-rs."""
from __future__ import annotations

from typing import Any

from fastapi import APIRouter, Depends, Header, Request, Response
from fastapi.responses import JSONResponse

from ..auth import require_internal_token
from ..mcp_adapter import SkillMcpAdapter, mcp_adapter

router = APIRouter(
    prefix="/internal",
    tags=["mcp"],
    dependencies=[Depends(require_internal_token)],
)


def _get_adapter(request: Request) -> SkillMcpAdapter:
    return getattr(request.app.state, "mcp_adapter", mcp_adapter)


@router.post("/mcp")
async def internal_mcp_endpoint(
    request: Request,
    payload: dict[str, Any],
    mcp_session_id: str | None = Header(default=None, alias="Mcp-Session-Id"),
) -> Response:
    adapter = _get_adapter(request)
    response_body, session_id = await adapter.handle_jsonrpc(payload, session_id=mcp_session_id)
    headers = {"Mcp-Session-Id": session_id}
    if response_body is None:
        return Response(status_code=202, headers=headers)
    return JSONResponse(content=response_body, status_code=200, headers=headers)
