"""Built-in skill: commitment-matching."""
from __future__ import annotations

from typing import Any

from ...schemas import ExtractedUpdate, SkillMetadata
from ...services import commitments
from ..base import Skill, SkillError, register_skill


@register_skill
class CommitmentMatchingSkill(Skill):
    @property
    def metadata(self) -> SkillMetadata:
        return SkillMetadata(
            id="commitment-matching",
            name="Per-Clause Commitment Matching",
            version="1.0.0",
            description="Matches clauses from a structured standup update against open commitments without auto-verifying completion.",
            category="memory",
            input_schema={
                "type": "object",
                "required": ["open_commitments", "update"],
                "properties": {
                    "open_commitments": {"type": "array", "items": {"type": "object"}},
                    "update": {"type": "object"},
                },
            },
            output_schema={
                "type": "object",
                "properties": {
                    "changed": {"type": "array", "items": {"type": "object"}},
                    "ambiguous": {"type": "boolean"},
                    "notes": {"type": "array", "items": {"type": "string"}},
                },
            },
        )

    def execute(self, payload: dict[str, Any], config: dict[str, Any] | None = None) -> dict[str, Any]:
        open_items = payload.get("open_commitments")
        update_raw = payload.get("update")
        if not isinstance(open_items, list) or not isinstance(update_raw, dict):
            raise SkillError("open_commitments (list) and update (object) are required")
        ext = ExtractedUpdate.model_validate(update_raw)
        res = commitments.plan_followup(open_items, ext)
        return {
            "changed": res.changed,
            "ambiguous": res.ambiguous,
            "notes": res.notes,
        }
