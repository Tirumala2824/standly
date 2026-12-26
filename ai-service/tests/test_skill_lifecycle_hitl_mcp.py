"""Regression tests: skill enable/disable and human approval hold across REST and both MCP surfaces.

Covers the merge of the async skill runtime (gateway MCP, lifecycle, signed actors) with the
plugin/lifecycle/HITL runtime (`/internal/mcp/rpc`, enable/disable/health routes).
"""
from __future__ import annotations

from typing import Any

from fastapi.testclient import TestClient

from app.auth import INTERNAL_TOKEN_HEADER, expected_internal_token
from app.main import create_app
from app.schemas import SkillMetadata
from app.skills import Skill, SkillRegistry

PROTECTED_ID = "consequential-skill"
OPEN_ID = "open-skill"
ERR_INVALID_PARAMS = -32602
ERR_FORBIDDEN = -32001


def _headers() -> dict[str, str]:
    return {INTERNAL_TOKEN_HEADER: expected_internal_token()}


def _schema(required: list[str] | None = None) -> dict[str, Any]:
    return {
        "type": "object",
        "required": required or [],
        "properties": {"text": {"type": "string"}},
    }


class _CountingSkill(Skill):
    def __init__(self, skill_id: str, *, requires_human_approval: bool = False) -> None:
        self.calls = 0
        self._meta = SkillMetadata(
            id=skill_id,
            name=f"Skill {skill_id}",
            version="1.0.0",
            description="Test skill",
            category="test",
            input_schema=_schema(["text"]),
            output_schema={"type": "object", "required": ["echo"], "properties": {"echo": {"type": "string"}}},
            required_permissions=["skills:run"],
            requires_human_approval=requires_human_approval,
        )

    @property
    def metadata(self) -> SkillMetadata:
        return self._meta

    def execute(self, payload: dict[str, Any], config: dict[str, Any] | None = None) -> dict[str, Any]:
        self.calls += 1
        return {"echo": payload["text"]}


def _fresh() -> tuple[TestClient, _CountingSkill, _CountingSkill]:
    reg = SkillRegistry()
    reg._builtins_discovered = True
    reg._entrypoints_discovered = True
    open_skill = _CountingSkill(OPEN_ID)
    protected = _CountingSkill(PROTECTED_ID, requires_human_approval=True)
    reg.register(open_skill)
    reg.register(protected)
    return TestClient(create_app(skill_registry=reg)), open_skill, protected


def _gateway_call(client: TestClient, name: str, arguments: dict[str, Any]) -> dict[str, Any]:
    resp = client.post(
        "/internal/mcp",
        headers=_headers(),
        json={"jsonrpc": "2.0", "id": 7, "method": "tools/call", "params": {"name": name, "arguments": arguments}},
    )
    assert resp.status_code == 200
    return resp.json()


def _rpc_call(
    client: TestClient, name: str, arguments: dict[str, Any], context: dict[str, Any] | None = None
) -> dict[str, Any]:
    body: dict[str, Any] = {
        "request": {"jsonrpc": "2.0", "id": 9, "method": "tools/call", "params": {"name": name, "arguments": arguments}}
    }
    if context is not None:
        body["context"] = context
    resp = client.post("/internal/mcp/rpc", headers=_headers(), json=body)
    assert resp.status_code == 200
    return resp.json()


def test_disabled_skill_cannot_run_through_rest_gateway_mcp_or_rpc_bridge() -> None:
    client, open_skill, _ = _fresh()
    with client:
        disabled = client.post(f"/internal/skills/{OPEN_ID}/disable", headers=_headers())
        assert disabled.status_code == 200
        assert disabled.json()["enabled"] is False
        assert disabled.json()["state"] == "disabled"

        rest = client.post(f"/internal/skills/{OPEN_ID}/execute", headers=_headers(), json={"input": {"text": "hi"}})
        assert rest.status_code == 422
        assert "disabled" in rest.json()["detail"]

        gateway = _gateway_call(client, OPEN_ID, {"text": "hi"})
        assert "result" not in gateway
        assert "disabled" in gateway["error"]["message"]

        rpc = _rpc_call(client, f"skill.{OPEN_ID}", {"text": "hi"}, {"actor": "lead", "permissions": ["skills:run"]})
        assert "result" not in rpc
        assert rpc["error"]["code"] == ERR_INVALID_PARAMS
        assert "disabled" in rpc["error"]["message"]

        assert open_skill.calls == 0

        # Disabled skills are not advertised as MCP tools on either surface.
        gw_tools = client.post(
            "/internal/mcp", headers=_headers(), json={"jsonrpc": "2.0", "id": 1, "method": "tools/list"}
        ).json()["result"]["tools"]
        assert OPEN_ID not in {t["name"] for t in gw_tools}
        assert PROTECTED_ID in {t["name"] for t in gw_tools}
        info_tools = client.get("/internal/mcp/info", headers=_headers()).json()["tools"]
        assert f"skill.{OPEN_ID}" not in {t["name"] for t in info_tools}

        # Health reports the disabled state; re-enabling restores every surface.
        health = client.get(f"/internal/skills/{OPEN_ID}/health", headers=_headers()).json()
        assert health["ok"] is False
        assert health["state"] == "disabled"

        enabled = client.post(f"/internal/skills/{OPEN_ID}/enable", headers=_headers())
        assert enabled.json()["enabled"] is True
        assert enabled.json()["state"] == "enabled"
        assert "result" in _gateway_call(client, OPEN_ID, {"text": "again"})
        rpc_ok = _rpc_call(client, f"skill.{OPEN_ID}", {"text": "again"}, {"actor": "lead", "permissions": ["skills:run"]})
        assert rpc_ok["result"]["structuredContent"]["ok"] is True
        assert open_skill.calls == 2


def test_disabled_skill_does_not_degrade_service_readiness() -> None:
    client, _, _ = _fresh()
    with client:
        client.post(f"/internal/skills/{OPEN_ID}/disable", headers=_headers())
        ready = client.get("/ready")
        assert ready.status_code == 200
        assert ready.json()["skills"][OPEN_ID]["enabled"] is False
        assert client.get("/health").json()["status"] == "ok"


def test_human_approval_gate_holds_for_rest_gateway_mcp_and_rpc_bridge() -> None:
    client, _, protected = _fresh()
    with client:
        # REST without an approver: advisory proposal only, skill body never runs.
        pending = client.post(
            f"/internal/skills/{PROTECTED_ID}/execute", headers=_headers(), json={"input": {"text": "ship it"}}
        )
        assert pending.status_code == 200
        body = pending.json()
        assert body["ok"] is False
        assert body["approval_required"] is True
        assert body["approval_proposal"]["extension_type"] == "skill"
        assert body["approval_proposal"]["extension_id"] == PROTECTED_ID
        assert body["output"]["status"] == "pending_approval"
        assert protected.calls == 0

        # Gateway MCP never carries approval, so it can only return the pending proposal.
        gateway = _gateway_call(client, PROTECTED_ID, {"text": "ship it"})
        assert gateway["result"]["isError"] is False
        assert gateway["result"]["structuredContent"]["approval_required"] is True
        assert gateway["result"]["structuredContent"]["status"] == "pending_approval"
        assert protected.calls == 0

        # RPC bridge without an approver is paused too.
        rpc_pending = _rpc_call(
            client, f"skill.{PROTECTED_ID}", {"text": "ship it"}, {"actor": "lead", "permissions": ["skills:run"]}
        )
        structured = rpc_pending["result"]["structuredContent"]
        assert structured["approval_required"] is True
        assert structured["ok"] is False
        assert rpc_pending["result"]["isError"] is False
        assert protected.calls == 0

        # A named human approver releases execution on REST and the RPC bridge.
        approved_ctx = {"actor": "lead", "permissions": ["skills:run"], "approved_by": "Meenakshi Rao"}
        approved = client.post(
            f"/internal/skills/{PROTECTED_ID}/execute",
            headers=_headers(),
            json={"input": {"text": "ship it"}, "context": approved_ctx},
        )
        assert approved.status_code == 200
        assert approved.json()["ok"] is True
        assert approved.json()["approval_required"] is False
        assert approved.json()["output"] == {"echo": "ship it"}
        assert protected.calls == 1

        rpc_approved = _rpc_call(client, f"skill.{PROTECTED_ID}", {"text": "ship it"}, approved_ctx)
        assert rpc_approved["result"]["structuredContent"]["ok"] is True
        assert protected.calls == 2


def test_context_permissions_and_rule_3_guard_apply_to_skills() -> None:
    client, open_skill, _ = _fresh()
    with client:
        denied = client.post(
            f"/internal/skills/{OPEN_ID}/execute",
            headers=_headers(),
            json={"input": {"text": "hi"}, "context": {"actor": "ic", "permissions": ["dashboard:view"]}},
        )
        assert denied.status_code == 403

        rpc_denied = _rpc_call(client, f"skill.{OPEN_ID}", {"text": "hi"}, {"actor": "ic", "permissions": ["dashboard:view"]})
        assert rpc_denied["error"]["code"] == ERR_FORBIDDEN

        scoring = client.post(
            f"/internal/skills/{OPEN_ID}/execute",
            headers=_headers(),
            json={"input": {"text": "hi", "performance_score": 5}},
        )
        assert scoring.status_code == 422
        assert open_skill.calls == 0


def test_skill_metadata_exposes_union_contract_fields() -> None:
    client, _, _ = _fresh()
    with client:
        listing = {s["id"]: s for s in client.get("/internal/skills", headers=_headers()).json()}
        assert listing[PROTECTED_ID]["requires_human_approval"] is True
        assert listing[PROTECTED_ID]["state"] == "enabled"
        assert listing[OPEN_ID]["requires_human_approval"] is False
        assert listing[OPEN_ID]["timeout_seconds"] is None
        assert listing[OPEN_ID]["enabled"] is True

        missing = client.get("/internal/skills/nope-skill/health", headers=_headers())
        assert missing.status_code == 404
