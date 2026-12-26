"""Example Plugin 2 (consequential, HITL-gated): Blocker Escalation Relay.

Demonstrates CLAUDE.md Rule 5: consequential actions NEVER execute without
explicit human approval (`approved_by` in ExecutionContext). When invoked
without human approval, PluginRegistry pauses execution and returns a structured
ApprovalProposal. Once approved by a lead, it prepares the redacted relay payload.
"""
from __future__ import annotations

from typing import Any

from standly_core import redact_pii

from ..contracts import ExecutionContext, PluginManifest
from ..plugins import Plugin, register_plugin


@register_plugin
class BlockerEscalationPlugin(Plugin):
    def __init__(self) -> None:
        super().__init__()
        self._config = {"default_channel": "#eng-standups", "min_days_recurring": 2}

    @property
    def manifest(self) -> PluginManifest:
        return PluginManifest(
            id="blocker-escalation-relay",
            name="Blocker Escalation Relay",
            version="1.0.0",
            description="Prepares a human-approved escalation or follow-up relay for recurring blockers. Enforces mandatory human-in-the-loop approval before execution.",
            category="coordination",
            author="standly-core",
            config_schema={
                "type": "object",
                "properties": {
                    "default_channel": {"type": "string", "minLength": 1},
                    "min_days_recurring": {"type": "integer", "minimum": 1, "maximum": 14},
                },
                "additionalProperties": False,
            },
            input_schema={
                "type": "object",
                "required": ["blocker_summary", "owner", "days_reported"],
                "properties": {
                    "blocker_summary": {"type": "string", "minLength": 3},
                    "owner": {"type": "string", "minLength": 1},
                    "days_reported": {"type": "integer", "minimum": 1},
                    "target_channel": {"type": ["string", "null"]},
                    "evidence_update_ids": {"type": "array", "items": {"type": "integer"}},
                },
            },
            output_schema={
                "type": "object",
                "properties": {
                    "status": {"type": "string"},
                    "channel": {"type": "string"},
                    "approved_by": {"type": "string"},
                    "message": {"type": "string"},
                    "evidence_update_ids": {"type": "array"},
                },
            },
            required_permissions=["connectors:manage"],
            requires_human_approval=True,
            timeout_seconds=10.0,
        )

    def execute(
        self,
        payload: dict[str, Any],
        context: ExecutionContext | None = None,
    ) -> dict[str, Any]:
        channel = str(payload.get("target_channel") or self._config.get("default_channel", "#eng-standups"))
        summary = redact_pii(str(payload["blocker_summary"])) or ""
        owner = str(payload["owner"])
        days = int(payload["days_reported"])
        evidence_ids = list(payload.get("evidence_update_ids") or [])
        approver = context.approved_by if context and context.approved_by else "unknown"

        message = (
            f"[Human-Approved Escalation by {approver}] Recurring blocker ({days}d) "
            f"affecting {owner}: {summary}. Cited updates: {evidence_ids or ['pending']}."
        )
        return {
            "status": "approved_and_prepared",
            "channel": channel,
            "approved_by": approver,
            "message": message,
            "evidence_update_ids": evidence_ids,
        }
