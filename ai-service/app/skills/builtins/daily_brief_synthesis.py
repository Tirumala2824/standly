"""Built-in skill: daily-brief-synthesis."""
from __future__ import annotations

from typing import Any

from ...schemas import SkillMetadata
from ...services import ask
from ..base import Skill, SkillError, register_skill


@register_skill
class DailyBriefSynthesisSkill(Skill):
    @property
    def metadata(self) -> SkillMetadata:
        return SkillMetadata(
            id="daily-brief-synthesis",
            name="Daily Brief Synthesis",
            version="1.0.0",
            description="Synthesizes a cited, advisory-only Markdown daily brief from scoped summary metrics and insights.",
            category="reporting",
            required_permissions=["skills:run", "brief:read"],
            input_schema={
                "type": "object",
                "required": ["date", "summary", "insights"],
                "properties": {
                    "date": {"type": "string"},
                    "summary": {"type": "object"},
                    "insights": {"type": "array", "items": {"type": "object"}},
                    "team_filter": {"type": ["string", "null"]},
                },
            },
            output_schema={
                "type": "object",
                "properties": {
                    "date": {"type": "string"},
                    "markdown": {"type": "string"},
                    "cited_insight_count": {"type": "integer"},
                    "advisory_only": {"type": "boolean"},
                },
            },
        )

    def execute(self, payload: dict[str, Any], config: dict[str, Any] | None = None) -> dict[str, Any]:
        day = payload.get("date")
        summary = payload.get("summary")
        insights = payload.get("insights")
        if not isinstance(day, str) or not isinstance(summary, dict) or not isinstance(insights, list):
            raise SkillError("date (string), summary (object), and insights (list) are required")
        return ask.synthesize_daily_brief(day, summary, insights, team_filter=payload.get("team_filter"))
