"""Tests for Plugins API, MCP JSON-RPC bridge, Voice providers, and Skill lifecycle in ai-service."""
from __future__ import annotations

import pytest
from fastapi.testclient import TestClient
from standly_extensions import plugin_registry

from app.main import create_app
from app.skills import registry as skill_registry

HEADERS = {"X-Standly-Internal-Token": "standly-dev-internal-token"}


@pytest.fixture(autouse=True)
def _restore_registries():
    yield
    # Skills/plugins keep enable/disable state in-process; restore it so tests stay order-independent.
    for meta in skill_registry.list_metadata():
        skill_registry.enable(meta.id)
    plugin_registry.discover_builtins()
    plugin_registry.initialize_all()


def _client() -> TestClient:
    return TestClient(create_app())


def test_plugins_discovery_lifecycle_config_and_hitl() -> None:
    with _client() as client:
        r = client.get("/internal/plugins", headers=HEADERS)
        assert r.status_code == 200
        ids = [p["id"] for p in r.json()]
        assert "standup-digest-formatter" in ids
        assert "blocker-escalation-relay" in ids

        # Configure valid & invalid
        bad = client.post(
            "/internal/plugins/standup-digest-formatter/configure",
            headers=HEADERS,
            json={"config": {"format": "invalid"}},
        )
        assert bad.status_code == 422

        ok = client.post(
            "/internal/plugins/standup-digest-formatter/configure",
            headers=HEADERS,
            json={"config": {"format": "markdown", "max_items": 4}},
        )
        assert ok.status_code == 200
        assert ok.json()["config"]["max_items"] == 4

        # Disable & re-enable lifecycle
        dis = client.post("/internal/plugins/standup-digest-formatter/disable", headers=HEADERS)
        assert dis.status_code == 200
        assert dis.json()["enabled"] is False

        h = client.get("/internal/plugins/standup-digest-formatter/health", headers=HEADERS)
        assert h.status_code == 200
        assert h.json()["ok"] is False

        en = client.post("/internal/plugins/standup-digest-formatter/enable", headers=HEADERS)
        assert en.status_code == 200
        assert en.json()["enabled"] is True

        # Consequential plugin requires human approval
        pending = client.post(
            "/internal/plugins/blocker-escalation-relay/execute",
            headers=HEADERS,
            json={
                "input": {
                    "blocker_summary": "Waiting on staging credentials",
                    "owner": "Rahul",
                    "days_reported": 3,
                },
                "context": {"actor": "lead", "permissions": ["connectors:manage"]},
            },
        )
        assert pending.status_code == 200
        body = pending.json()
        assert body["approval_required"] is True
        assert body["ok"] is False

        # Approved execution succeeds
        approved = client.post(
            "/internal/plugins/blocker-escalation-relay/execute",
            headers=HEADERS,
            json={
                "input": {
                    "blocker_summary": "Waiting on staging credentials",
                    "owner": "Rahul",
                    "days_reported": 3,
                },
                "context": {
                    "actor": "lead",
                    "permissions": ["connectors:manage"],
                    "approved_by": "Meenakshi Rao",
                },
            },
        )
        assert approved.status_code == 200
        assert approved.json()["ok"] is True
        assert approved.json()["output"]["approved_by"] == "Meenakshi Rao"


def test_mcp_info_and_rpc_bridge() -> None:
    with _client() as client:
        info = client.get("/internal/mcp/info", headers=HEADERS)
        assert info.status_code == 200
        data = info.json()
        assert data["name"] == "standly-mcp"
        assert data["tools_count"] >= 9  # 7 skills + 2 plugins

        # Call tools/call for standup-extraction via MCP
        rpc = client.post(
            "/internal/mcp/rpc",
            headers=HEADERS,
            json={
                "request": {
                    "jsonrpc": "2.0",
                    "id": 1,
                    "method": "tools/call",
                    "params": {
                        "name": "skill.standup-extraction",
                        "arguments": {
                            "transcript": "Yesterday I shipped auth. Contact me at rahul@technova.example. Blocked on Priya.",
                            "employee_name": "Rahul",
                        },
                    },
                },
                "context": {"actor": "lead", "permissions": ["skills:run"]},
            },
        )
        assert rpc.status_code == 200
        res = rpc.json()
        assert "error" not in res
        structured = res["result"]["structuredContent"]
        assert structured["ok"] is True
        assert "rahul@technova.example" not in structured["output"]["redacted_transcript"]


def test_voice_providers_transcribe_and_synthesize_fallback() -> None:
    with _client() as client:
        prov = client.get("/internal/voice/providers", headers=HEADERS)
        assert prov.status_code == 200
        assert prov.json()["pii_redaction_enabled"] is True

        tr = client.post(
            "/internal/voice/transcribe",
            headers=HEADERS,
            json={"fallback_text": "Ask Priya at priya@technova.example about API docs"},
        )
        assert tr.status_code == 200
        assert "priya@technova.example" not in tr.json()["transcript"]
        assert "[email]" in tr.json()["transcript"]

        syn = client.post(
            "/internal/voice/synthesize",
            headers=HEADERS,
            json={"text": "Two blockers need attention today."},
        )
        assert syn.status_code == 200
        assert syn.json()["mode"] == "browser_fallback"
        assert syn.json()["fallback_required"] is True


def test_skill_lifecycle_health_and_toggle() -> None:
    with _client() as client:
        h = client.get("/internal/skills/standup-extraction/health", headers=HEADERS)
        assert h.status_code == 200
        assert h.json()["ok"] is True

        dis = client.post("/internal/skills/standup-extraction/disable", headers=HEADERS)
        assert dis.status_code == 200
        assert dis.json()["enabled"] is False

        run_disabled = client.post(
            "/internal/skills/standup-extraction/execute",
            headers=HEADERS,
            json={"input": {"transcript": "Done", "employee_name": "Rahul"}},
        )
        assert run_disabled.status_code == 422

        en = client.post("/internal/skills/standup-extraction/enable", headers=HEADERS)
        assert en.status_code == 200
        assert en.json()["enabled"] is True
