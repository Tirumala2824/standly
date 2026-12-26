"""Tests for the internal MCP server endpoint wrapping SkillRegistry."""
from __future__ import annotations

import json

from fastapi.testclient import TestClient

from app.auth import INTERNAL_TOKEN_HEADER, expected_internal_token
from app.main import create_app

client = TestClient(create_app())


def _headers(extra: dict[str, str] | None = None) -> dict[str, str]:
    base = {INTERNAL_TOKEN_HEADER: expected_internal_token()}
    if extra:
        base.update(extra)
    return base


def test_mcp_requires_internal_token() -> None:
    resp = client.post(
        "/internal/mcp",
        json={"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}},
    )
    assert resp.status_code == 401

    bad = client.post(
        "/internal/mcp",
        headers={INTERNAL_TOKEN_HEADER: "wrong"},
        json={"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}},
    )
    assert bad.status_code == 401


def test_mcp_initialize_and_tools_list() -> None:
    init = client.post(
        "/internal/mcp",
        headers=_headers(),
        json={
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-03-26",
                "capabilities": {},
                "clientInfo": {"name": "test-client", "version": "1.0.0"},
            },
        },
    )
    assert init.status_code == 200
    session_id = init.headers.get("Mcp-Session-Id")
    assert session_id
    body = init.json()
    assert body["result"]["serverInfo"]["name"] == "standly-ai-skills"
    assert "tools" in body["result"]["capabilities"]

    notif = client.post(
        "/internal/mcp",
        headers=_headers({"Mcp-Session-Id": session_id}),
        json={"jsonrpc": "2.0", "method": "notifications/initialized"},
    )
    assert notif.status_code == 202

    tools_resp = client.post(
        "/internal/mcp",
        headers=_headers({"Mcp-Session-Id": session_id}),
        json={"jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {}},
    )
    assert tools_resp.status_code == 200
    tools = tools_resp.json()["result"]["tools"]
    names = {t["name"] for t in tools}
    assert {"standup-extraction", "ask-standly", "daily-brief-synthesis"}.issubset(names)
    extraction_tool = next(t for t in tools if t["name"] == "standup-extraction")
    assert extraction_tool["inputSchema"]["type"] == "object"
    assert "transcript" in extraction_tool["inputSchema"]["required"]


def test_mcp_tools_call_and_schema_validation() -> None:
    # Valid call to standup-extraction
    call_resp = client.post(
        "/internal/mcp",
        headers=_headers(),
        json={
            "jsonrpc": "2.0",
            "id": "call-1",
            "method": "tools/call",
            "params": {
                "name": "standup-extraction",
                "arguments": {
                    "transcript": (
                        "assistant: What did you complete yesterday?\n"
                        "user: I shipped the billing API. Blocked on Priya Nair for QA keys. "
                        "Contact me at dev@example.com."
                    ),
                    "employee_name": "Rahul Sharma",
                    "known_names": ["Priya Nair"],
                    "today": "2026-12-20",
                },
            },
        },
    )
    assert call_resp.status_code == 200
    res = call_resp.json()["result"]
    assert res["isError"] is False
    parsed = json.loads(res["content"][0]["text"])
    assert "[email]" in parsed["redacted_transcript"]
    assert "dev@example.com" not in parsed["redacted_transcript"]
    assert res["structuredContent"]["method"] in {"rules", "bolna", "llm"}

    # Invalid arguments rejected by JSON Schema
    bad_resp = client.post(
        "/internal/mcp",
        headers=_headers(),
        json={
            "jsonrpc": "2.0",
            "id": "call-2",
            "method": "tools/call",
            "params": {
                "name": "standup-extraction",
                "arguments": {"transcript": 12345},
            },
        },
    )
    assert bad_resp.status_code == 200
    assert "error" in bad_resp.json()
    assert bad_resp.json()["error"]["code"] == -32602


def test_mcp_cancellation_notification() -> None:
    cancel_resp = client.post(
        "/internal/mcp",
        headers=_headers(),
        json={
            "jsonrpc": "2.0",
            "method": "notifications/cancelled",
            "params": {"requestId": "req-cancel-99", "reason": "user requested"},
        },
    )
    assert cancel_resp.status_code == 202

    # Subsequent call with same pre-cancelled request id should return cancelled error
    res = client.post(
        "/internal/mcp",
        headers=_headers(),
        json={
            "jsonrpc": "2.0",
            "id": "req-cancel-99",
            "method": "tools/call",
            "params": {
                "name": "ask-standly",
                "arguments": {"question": "Who is blocked?", "date": "2026-12-20"},
            },
        },
    )
    assert res.status_code == 200
    assert res.json()["error"]["code"] == -32800
