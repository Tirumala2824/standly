"""Example Plugin 1 (read-only): Standup Digest Formatter.

Formats daily standup insights into a concise Markdown, Slack-block, or Voice-ready
digest while strictly enforcing CLAUDE.md Rule 1 (every insight must cite evidence)
and Rule 8 (PII redaction).
"""
from __future__ import annotations

from typing import Any

from standly_core import ProductRuleViolation, assert_cited_evidence, redact_pii

from ..contracts import ExecutionContext, PluginManifest
from ..plugins import Plugin, PluginError, register_plugin


@register_plugin
class StandupDigestPlugin(Plugin):
    def __init__(self) -> None:
        super().__init__()
        self._config = {"format": "markdown", "max_items": 5}

    @property
    def manifest(self) -> PluginManifest:
        return PluginManifest(
            id="standup-digest-formatter",
            name="Standup Digest Formatter",
            version="1.0.0",
            description="Formats cited standup insights into Markdown, Slack-ready, or voice-ready daily digests while rejecting uncited claims.",
            category="briefing",
            author="standly-core",
            config_schema={
                "type": "object",
                "properties": {
                    "format": {"type": "string", "enum": ["markdown", "slack", "voice"]},
                    "max_items": {"type": "integer", "minimum": 1, "maximum": 20},
                },
                "additionalProperties": False,
            },
            input_schema={
                "type": "object",
                "required": ["date", "insights"],
                "properties": {
                    "date": {"type": "string", "minLength": 4},
                    "team": {"type": ["string", "null"]},
                    "format": {"type": "string", "enum": ["markdown", "slack", "voice"]},
                    "insights": {
                        "type": "array",
                        "items": {"type": "object"},
                    },
                },
            },
            output_schema={
                "type": "object",
                "properties": {
                    "format": {"type": "string"},
                    "digest": {"type": "string"},
                    "cited_count": {"type": "integer"},
                    "advisory_notice": {"type": "string"},
                },
            },
            required_permissions=["skills:run"],
            requires_human_approval=False,
            timeout_seconds=10.0,
        )

    def execute(
        self,
        payload: dict[str, Any],
        context: ExecutionContext | None = None,
    ) -> dict[str, Any]:
        del context
        date_str = str(payload["date"])
        team = payload.get("team") or "Engineering"
        fmt = str(payload.get("format") or self._config.get("format", "markdown"))
        max_items = int(self._config.get("max_items", 5))
        insights = list(payload.get("insights") or [])[:max_items]

        # Enforce CLAUDE.md Rule 1: every insight must carry cited evidence.
        for item in insights:
            try:
                assert_cited_evidence(item)
            except ProductRuleViolation as exc:
                raise PluginError(str(exc)) from exc

        if fmt == "voice":
            if not insights:
                digest = f"Daily brief for {team} on {date_str}. No open blockers or dependencies require attention."
            else:
                parts = [f"Daily brief for {team} on {date_str}. {len(insights)} items need attention."]
                for item in insights:
                    title = redact_pii(str(item.get("title") or "Item")) or "Item"
                    first_ev = item["evidence"][0]
                    emp = first_ev.get("employee", "a teammate")
                    parts.append(f"{title}, cited from {emp}.")
                digest = " ".join(parts)
        elif fmt == "slack":
            lines = [f"*Standly Daily Brief — {team} ({date_str})*"]
            for item in insights:
                sev = str(item.get("severity", "medium")).upper()
                title = redact_pii(str(item.get("title") or "Untitled")) or "Untitled"
                quote = redact_pii(str(item["evidence"][0].get("quote", ""))) or ""
                emp = item["evidence"][0].get("employee", "Unknown")
                lines.append(f"• *[{sev}]* {title} — _\"{quote}\"_ ({emp})")
            if not insights:
                lines.append("• No open blockers or dependencies flagged.")
            lines.append("_Advisory only · Reported completion is not verified completion._")
            digest = "\n".join(lines)
        else:
            lines = [f"# Standly Daily Brief · {team} ({date_str})", ""]
            for item in insights:
                sev = str(item.get("severity", "medium")).upper()
                title = redact_pii(str(item.get("title") or "Untitled")) or "Untitled"
                lines.append(f"- **[{sev}] {title}**")
                for ev in item["evidence"][:2]:
                    quote = redact_pii(str(ev.get("quote", ""))) or ""
                    emp = ev.get("employee", "Unknown")
                    upd = ev.get("update_id")
                    ref = f"#{upd}" if upd is not None else "update"
                    lines.append(f"  - Evidence ({emp}, {ref}): \"{quote}\"")
            if not insights:
                lines.append("- No open blockers or dependencies flagged.")
            lines.append("")
            lines.append("_Advisory only. Human review is required for consequential actions._")
            digest = "\n".join(lines)

        return {
            "format": fmt,
            "digest": digest,
            "cited_count": len(insights),
            "advisory_notice": "Advisory only. Reported completion is not verified completion.",
        }
