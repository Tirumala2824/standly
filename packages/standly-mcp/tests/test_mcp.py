"""Unit tests for standly-mcp JSON-RPC 2.0 server and safeguards."""
from __future__ import annotations

from standly_extensions import ExecutionContext, PluginRegistry, SkillRegistry
from standly_extensions.builtins.blocker_escalation import BlockerEscalationPlugin
from standly_extensions.builtins.standup_digest import StandupDigestPlugin
from standly_mcp import (
    ERR_FORBIDDEN,
    ERR_RULE_VIOLATION,
    JsonRpcRequest,
    StandlyMcpServer,
)


def _make_server() -> StandlyMcpServer:
    skills = SkillRegistry()
    plugins = PluginRegistry()
    plugins.register(StandupDigestPlugin())
    plugins.register(BlockerEscalationPlugin())
    plugins.initialize_all()
    return StandlyMcpServer(skills, plugins)


def test_mcp_initialize_tools_and_resources() -> None:
    srv = _make_server()

    init = srv.handle_request(JsonRpcRequest(id=1, method="initialize"))
    assert init.error is None
    assert init.result is not None
    assert init.result["serverInfo"]["name"] == "standly-mcp"

    tools = srv.handle_request(JsonRpcRequest(id=2, method="tools/list"))
    assert tools.error is None
    names = [t["name"] for t in tools.result["tools"]]
    assert "plugin.standup-digest-formatter" in names
    assert "plugin.blocker-escalation-relay" in names

    resources = srv.handle_request(JsonRpcRequest(id=3, method="resources/list"))
    assert resources.error is None
    assert len(resources.result["resources"]) == 3

    rules = srv.handle_request(
        JsonRpcRequest(
            id=4,
            method="resources/read",
            params={"uri": "standly://rules/product-guarantees"},
        )
    )
    assert rules.error is None
    assert "never evaluates employee performance" in rules.result["contents"][0]["text"]


def test_mcp_tool_call_enforces_hitl_permissions_and_rule_3() -> None:
    srv = _make_server()

    # Rule 3 violation rejected
    bad = srv.handle_request(
        JsonRpcRequest(
            id=10,
            method="tools/call",
            params={
                "name": "plugin.standup-digest-formatter",
                "arguments": {"date": "2026-04-20", "insights": [], "performance_score": 5},
            },
        ),
        context=ExecutionContext(actor="lead", permissions=["skills:run"]),
    )
    assert bad.error is not None
    assert bad.error.code == ERR_RULE_VIOLATION

    # Permission violation rejected
    denied = srv.handle_request(
        JsonRpcRequest(
            id=11,
            method="tools/call",
            params={
                "name": "plugin.blocker-escalation-relay",
                "arguments": {
                    "blocker_summary": "CI broken",
                    "owner": "Arjun",
                    "days_reported": 2,
                },
            },
        ),
        context=ExecutionContext(actor="ic", permissions=["dashboard:view"]),
    )
    assert denied.error is not None
    assert denied.error.code == ERR_FORBIDDEN

    # Consequential tool without human approval returns pending_approval proposal
    pending = srv.handle_request(
        JsonRpcRequest(
            id=12,
            method="tools/call",
            params={
                "name": "plugin.blocker-escalation-relay",
                "arguments": {
                    "blocker_summary": "CI broken",
                    "owner": "Arjun",
                    "days_reported": 2,
                },
            },
        ),
        context=ExecutionContext(actor="lead", permissions=["connectors:manage"]),
    )
    assert pending.error is None
    assert pending.result["structuredContent"]["approval_required"] is True
