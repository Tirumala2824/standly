"""Unit tests for standly-extensions: plugins, skills, lifecycle, validation, permissions, timeouts, HITL."""
from __future__ import annotations

import time
from typing import Any

import pytest
from standly_extensions import (
    ExecutionContext,
    LifecycleState,
    Plugin,
    PluginError,
    PluginManifest,
    PluginPermissionError,
    PluginRegistry,
    PluginTimeoutError,
    Skill,
    SkillError,
    SkillMetadata,
    SkillPermissionError,
    SkillRegistry,
    SkillTimeoutError,
)
from standly_extensions.builtins.blocker_escalation import BlockerEscalationPlugin
from standly_extensions.builtins.standup_digest import StandupDigestPlugin


class SlowPlugin(Plugin):
    @property
    def manifest(self) -> PluginManifest:
        return PluginManifest(
            id="slow-plugin",
            name="Slow Plugin",
            version="1.0.0",
            description="Sleeps past timeout",
            timeout_seconds=0.1,
        )

    def execute(self, payload: dict[str, Any], context: ExecutionContext | None = None) -> dict[str, Any]:
        time.sleep(0.5)
        return {"ok": True}


class SlowSkill(Skill):
    @property
    def metadata(self) -> SkillMetadata:
        return SkillMetadata(
            id="slow-skill",
            name="Slow Skill",
            version="1.0.0",
            description="Sleeps past timeout",
            input_schema={"type": "object"},
            output_schema={"type": "object"},
            timeout_seconds=0.1,
        )

    def execute(self, payload: dict[str, Any], config: dict[str, Any] | None = None) -> dict[str, Any]:
        time.sleep(0.5)
        return {"ok": True}


def test_plugin_lifecycle_config_and_execution() -> None:
    reg = PluginRegistry()
    reg.register(StandupDigestPlugin())
    reg.initialize_all()

    manifests = reg.list_manifests()
    assert len(manifests) == 1
    assert manifests[0].state == LifecycleState.ENABLED

    # Config validation rejects unknown fields
    with pytest.raises(PluginError):
        reg.configure("standup-digest-formatter", {"unknown_key": True})

    updated = reg.configure("standup-digest-formatter", {"format": "slack", "max_items": 3})
    assert updated.config["format"] == "slack"

    # Execute with cited insight
    res = reg.execute(
        "standup-digest-formatter",
        {
            "date": "2026-04-20",
            "team": "Platform",
            "insights": [
                {
                    "title": "Staging keys pending",
                    "severity": "high",
                    "evidence": [
                        {
                            "update_id": 7,
                            "employee": "Divya",
                            "quote": "Blocked on keys; email divya@technova.example",
                        }
                    ],
                }
            ],
        },
        context=ExecutionContext(actor="lead", permissions=["skills:run"]),
    )
    assert res.ok is True
    assert "divya@technova.example" not in res.output["digest"]
    assert "[email]" in res.output["digest"]

    # Uncited insight rejected (CLAUDE.md rule 1)
    with pytest.raises(PluginError):
        reg.execute(
            "standup-digest-formatter",
            {"date": "2026-04-20", "insights": [{"title": "No citation", "evidence": []}]},
        )

    # Disable prevents execution and reports unhealthy
    reg.disable("standup-digest-formatter")
    assert reg.health_check("standup-digest-formatter").ok is False
    with pytest.raises(PluginError):
        reg.execute("standup-digest-formatter", {"date": "2026-04-20", "insights": []})

    # Re-enable and shutdown
    reg.enable("standup-digest-formatter")
    assert reg.health_check("standup-digest-formatter").ok is True
    reg.shutdown_all()
    assert reg.health_check("standup-digest-formatter").state == LifecycleState.STOPPED


def test_consequential_plugin_enforces_hitl_approval() -> None:
    reg = PluginRegistry()
    reg.register(BlockerEscalationPlugin())
    reg.initialize_all()

    payload = {
        "blocker_summary": "Waiting on staging credentials from infra@technova.example",
        "owner": "Rahul",
        "days_reported": 3,
        "evidence_update_ids": [11, 14],
    }

    # Without human approval -> pauses and returns ApprovalProposal
    unapproved = reg.execute(
        "blocker-escalation-relay",
        payload,
        context=ExecutionContext(actor="lead", permissions=["connectors:manage"]),
    )
    assert unapproved.ok is False
    assert unapproved.approval_required is True
    assert unapproved.approval_proposal is not None
    assert "infra@technova.example" not in str(unapproved.approval_proposal.proposed_input)

    # Without required permission -> PermissionError
    with pytest.raises(PluginPermissionError):
        reg.execute(
            "blocker-escalation-relay",
            payload,
            context=ExecutionContext(actor="ic", permissions=["dashboard:view"]),
        )

    # With explicit human approval -> executes
    approved = reg.execute(
        "blocker-escalation-relay",
        payload,
        context=ExecutionContext(
            actor="lead",
            permissions=["connectors:manage"],
            approved_by="Meenakshi Rao",
        ),
    )
    assert approved.ok is True
    assert approved.approval_required is False
    assert approved.output["approved_by"] == "Meenakshi Rao"
    assert "[email]" in approved.output["message"]


def test_timeouts_enforced_for_plugins_and_skills() -> None:
    preg = PluginRegistry()
    preg.register(SlowPlugin())
    preg.initialize_all()
    with pytest.raises(PluginTimeoutError):
        preg.execute("slow-plugin", {})

    sreg = SkillRegistry()
    sreg.register(SlowSkill())
    sreg.initialize_all()
    with pytest.raises(SkillTimeoutError):
        sreg.execute("slow-skill", {})


def test_skill_permission_and_rule_3_guards() -> None:
    sreg = SkillRegistry()
    sreg.register(SlowSkill())
    with pytest.raises(SkillPermissionError):
        sreg.execute("slow-skill", {}, context=ExecutionContext(actor="ic", permissions=["brief:read"]))
    with pytest.raises(SkillError):
        sreg.execute("slow-skill", {"performance_score": 100})
