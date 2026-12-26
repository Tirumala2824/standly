"""Unit and integration tests for the official Python MCP SDK bridge and SkillRegistry MCP server."""
from __future__ import annotations

import asyncio
import json
import os
import socket
import sys
import tempfile
import textwrap
import threading
import time
from pathlib import Path

import httpx
import pytest
import uvicorn
from fastapi.testclient import TestClient

from app.auth import INTERNAL_TOKEN_HEADER, expected_internal_token
from app.main import create_app
from app.mcp import (
    McpBridgeManager,
    McpServerSpec,
    McpValidationError,
    StdioCommandNotAllowedError,
    validate_stdio_command,
    validate_tool_arguments,
)


def _headers() -> dict[str, str]:
    return {INTERNAL_TOKEN_HEADER: expected_internal_token()}


def _free_port() -> int:
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as s:
        s.bind(("127.0.0.1", 0))
        return int(s.getsockname()[1])


def _write_mock_stdio_mcp_server(tmp_path: Path, cancel_marker: Path) -> Path:
    """Create a minimal official MCP SDK stdio server script for integration testing."""
    script = tmp_path / "mock_stdio_mcp.py"
    script.write_text(
        textwrap.dedent(
            f"""\
            import asyncio
            import json
            from pathlib import Path
            import mcp.types as types
            from mcp.server.lowlevel import Server
            from mcp.server.stdio import stdio_server

            CANCEL_MARKER = Path({str(cancel_marker)!r})

            async def on_list_tools(_ctx, _params):
                return types.ListToolsResult(
                    tools=[
                        types.Tool(
                            name="echo_upper",
                            description="Uppercase a message",
                            inputSchema={{
                                "type": "object",
                                "required": ["message"],
                                "properties": {{"message": {{"type": "string"}}}},
                            }},
                        ),
                        types.Tool(
                            name="slow_wait",
                            description="Waits until cancelled or duration elapses",
                            inputSchema={{
                                "type": "object",
                                "properties": {{"seconds": {{"type": "number"}}}},
                            }},
                        ),
                    ]
                )

            async def on_call_tool(ctx, params):
                args = dict(params.arguments or {{}})
                if params.name == "echo_upper":
                    msg = str(args.get("message", ""))
                    out = {{"upper": msg.upper()}}
                    return types.CallToolResult(
                        content=[types.TextContent(type="text", text=json.dumps(out))],
                        structuredContent=out,
                        isError=False,
                    )
                if params.name == "slow_wait":
                    secs = float(args.get("seconds", 10.0))
                    try:
                        elapsed = 0.0
                        while elapsed < secs:
                            if getattr(ctx, "is_cancelled", False):
                                CANCEL_MARKER.write_text("cancelled", encoding="utf-8")
                                raise asyncio.CancelledError()
                            await asyncio.sleep(0.05)
                            elapsed += 0.05
                    except asyncio.CancelledError:
                        CANCEL_MARKER.write_text("cancelled", encoding="utf-8")
                        raise
                    return types.CallToolResult(
                        content=[types.TextContent(type="text", text="done")],
                        isError=False,
                    )
                return types.CallToolResult(
                    content=[types.TextContent(type="text", text="unknown tool")],
                    isError=True,
                )

            async def main():
                server = Server(
                    name="mock-stdio-mcp",
                    version="1.0.0",
                    on_list_tools=on_list_tools,
                    on_call_tool=on_call_tool,
                )
                async with stdio_server() as (read_stream, write_stream):
                    await server.run(
                        read_stream,
                        write_stream,
                        server.create_initialization_options(),
                    )

            if __name__ == "__main__":
                asyncio.run(main())
            """
        ),
        encoding="utf-8",
    )
    return script


def test_internal_mcp_endpoints_require_token() -> None:
    with TestClient(create_app()) as client:
        assert client.post("/internal/mcp/servers/test", json={}).status_code == 401
        assert (
            client.post(
                "/internal/mcp/servers/test",
                headers={INTERNAL_TOKEN_HEADER: "bad"},
                json={},
            ).status_code
            == 401
        )
        assert client.post("/internal/mcp/server", json={}).status_code == 401
        assert client.post("/internal/mcp/calls/c1/cancel", json={}).status_code == 401


def test_stdio_command_allowlist_guardrails() -> None:
    assert validate_stdio_command("python3", allowlist=("python3", "npx")) == "python3"
    assert validate_stdio_command("/usr/bin/python3", allowlist=("python3",)) == "/usr/bin/python3"

    with pytest.raises(StdioCommandNotAllowedError):
        validate_stdio_command("bash", allowlist=("python3", "npx"))
    with pytest.raises(StdioCommandNotAllowedError):
        validate_stdio_command("python3; rm -rf /", allowlist=("python3",))
    with pytest.raises(StdioCommandNotAllowedError):
        validate_stdio_command("../python3", allowlist=("python3",))
    with pytest.raises(StdioCommandNotAllowedError):
        validate_stdio_command("python3", allowlist=())


def test_validate_tool_arguments_schema() -> None:
    schema = {
        "type": "object",
        "required": ["message"],
        "properties": {"message": {"type": "string"}},
    }
    validate_tool_arguments({"message": "hello"}, schema)
    with pytest.raises(McpValidationError):
        validate_tool_arguments({"message": 123}, schema)
    with pytest.raises(McpValidationError):
        validate_tool_arguments({}, schema)


def test_stdio_mcp_handshake_validation_and_cancellation(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    cancel_marker = tmp_path / "cancelled.flag"
    server_script = _write_mock_stdio_mcp_server(tmp_path, cancel_marker)
    py_exe = sys.executable
    monkeypatch.setenv("STANDLY_MCP_STDIO_ALLOWLIST", f"python3,{py_exe}")

    async def _run() -> None:
        mgr = McpBridgeManager()
        spec = McpServerSpec(
            server_id="stdio-test-1",
            transport="stdio",
            command=py_exe,
            args=(str(server_script),),
            timeout_seconds=15.0,
        )
        try:
            # 1. Handshake & capability discovery
            info = await mgr.test_and_discover(spec)
            assert info["ok"] is True
            assert info["server_info"]["name"] == "mock-stdio-mcp"
            tool_names = {t["name"] for t in info["tools"]}
            assert {"echo_upper", "slow_wait"}.issubset(tool_names)

            # 2. Schema validation rejects invalid input before calling upstream
            with pytest.raises(McpValidationError):
                await mgr.call_tool(spec, "echo_upper", {"message": 42})

            # 3. Valid tool invocation
            res = await mgr.call_tool(spec, "echo_upper", {"message": "standly"})
            assert res["ok"] is True
            assert res["structured_content"] == {"upper": "STANDLY"}

            # 4. Cancellation sends notifications/cancelled to upstream MCP server
            call_task = asyncio.create_task(
                mgr.call_tool(spec, "slow_wait", {"seconds": 15.0}, call_id="cancel-me-1")
            )
            await asyncio.sleep(0.3)
            cancelled = await mgr.cancel_call("cancel-me-1", reason="user_aborted")
            assert cancelled is True
            with pytest.raises(asyncio.CancelledError):
                await call_task

            # Wait briefly for upstream stdio server to observe notifications/cancelled
            for _ in range(30):
                if cancel_marker.exists():
                    break
                await asyncio.sleep(0.05)
            assert cancel_marker.exists(), "upstream MCP server did not receive notifications/cancelled"
        finally:
            await mgr.shutdown()

    asyncio.run(_run())


def test_streamable_http_skills_mcp_server_exposes_all_seven_skills(
    caplog: pytest.LogCaptureFixture,
) -> None:
    """Start real uvicorn ai-service and connect via official MCP Streamable HTTP client."""
    port = _free_port()
    app = create_app()
    config = uvicorn.Config(app, host="127.0.0.1", port=port, log_level="warning")
    server = uvicorn.Server(config)
    thread = threading.Thread(target=server.run, daemon=True)
    thread.start()

    base_url = f"http://127.0.0.1:{port}"
    # Wait for server startup
    for _ in range(60):
        try:
            r = httpx.get(f"{base_url}/health", timeout=0.5)
            if r.status_code == 200:
                break
        except Exception:
            time.sleep(0.05)

    try:
        async def _verify() -> None:
            mgr = McpBridgeManager()
            spec = McpServerSpec(
                server_id="standly-skills-http",
                transport="streamable_http",
                endpoint_url=f"{base_url}/internal/mcp/server",
                secrets={f"header:{INTERNAL_TOKEN_HEADER}": expected_internal_token()},
                timeout_seconds=15.0,
            )
            try:
                info = await mgr.test_and_discover(spec)
                assert info["ok"] is True
                assert info["server_info"]["name"] == "standly-skills"
                tool_names = {t["name"] for t in info["tools"]}
                expected_skills = {
                    "standup-extraction",
                    "commitment-matching",
                    "dependency-detection",
                    "blocker-clustering",
                    "daily-brief-synthesis",
                    "eta-broker",
                    "ask-standly",
                }
                assert expected_skills.issubset(tool_names)
                assert len(tool_names) >= 7

                # Valid execution of standup-extraction via MCP
                res = await mgr.call_tool(
                    spec,
                    "standup-extraction",
                    {
                        "transcript": "user: Finished login page. Reach me at a@b.com. Blocked on Priya Nair.",
                        "employee_name": "Rahul Mehta",
                        "known_names": ["Priya Nair"],
                    },
                )
                assert res["ok"] is True
                assert "[email]" in res["structured_content"]["redacted_transcript"]
                assert "a@b.com" not in res["structured_content"]["redacted_transcript"]

                # Invalid input fails runtime JSON Schema validation
                with pytest.raises(McpValidationError):
                    await mgr.call_tool(
                        spec,
                        "standup-extraction",
                        {"transcript": 999, "employee_name": "Rahul Mehta"},
                    )
            finally:
                await mgr.shutdown()

        asyncio.run(_verify())
    finally:
        server.should_exit = True
        thread.join(timeout=5.0)

    # Ensure internal token is never written to logs
    assert expected_internal_token() not in caplog.text
