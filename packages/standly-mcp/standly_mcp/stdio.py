"""Stdio transport entrypoint for Standly MCP server (`python -m standly_mcp.stdio`).

Reads newline-delimited JSON-RPC 2.0 requests from stdin and writes JSON-RPC
responses to stdout, enabling direct integration with local MCP clients.
"""
from __future__ import annotations

import json
import os
import sys

from standly_extensions import ExecutionContext, SkillRegistry, plugin_registry

from .protocol import ERR_PARSE, JsonRpcError, JsonRpcRequest, JsonRpcResponse
from .server import StandlyMcpServer


def build_default_server() -> StandlyMcpServer:
    plugin_registry.discover_builtins()
    plugin_registry.initialize_all()
    skill_reg = SkillRegistry()
    return StandlyMcpServer(skill_reg, plugin_registry)


def run_stdio(server: StandlyMcpServer | None = None) -> None:
    srv = server or build_default_server()
    perms_raw = os.getenv("STANDLY_MCP_STDIO_PERMISSIONS", "skills:run")
    perms = [p.strip() for p in perms_raw.split(",") if p.strip()]
    ctx = ExecutionContext(actor="mcp-stdio", permissions=perms)

    for raw_line in sys.stdin:
        line = raw_line.strip()
        if not line:
            continue
        try:
            data = json.loads(line)
            req = JsonRpcRequest.model_validate(data)
            resp = srv.handle_request(req, context=ctx)
        except Exception as exc:
            resp = JsonRpcResponse(
                id=None,
                error=JsonRpcError(code=ERR_PARSE, message=f"Invalid JSON-RPC request: {exc}"),
            )
        sys.stdout.write(json.dumps(resp.to_dict()) + "\n")
        sys.stdout.flush()


if __name__ == "__main__":
    run_stdio()
