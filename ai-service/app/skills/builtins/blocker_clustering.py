"""Built-in skill: blocker-clustering."""
from __future__ import annotations

from typing import Any

from ...schemas import SkillMetadata
from ...services import blockers
from ..base import Skill, SkillError, register_skill


@register_skill
class BlockerClusteringSkill(Skill):
    @property
    def metadata(self) -> SkillMetadata:
        return SkillMetadata(
            id="blocker-clustering",
            name="Recurring Blocker Clustering",
            version="1.0.0",
            description="Clusters recurring blockers per employee by topical overlap across multiple standup days.",
            category="blockers",
            required_permissions=["skills:run", "insights:read"],
            input_schema={
                "type": "object",
                "required": ["updates", "names"],
                "properties": {
                    "updates": {"type": "array", "items": {"type": "object"}},
                    "names": {"type": "object"},
                    "min_days": {"type": "integer", "default": 2},
                },
            },
            output_schema={
                "type": "object",
                "properties": {
                    "clusters": {"type": "array", "items": {"type": "object"}},
                    "unresolved_count": {"type": "integer"},
                },
            },
        )

    def execute(self, payload: dict[str, Any], config: dict[str, Any] | None = None) -> dict[str, Any]:
        updates = payload.get("updates")
        names_raw = payload.get("names")
        if not isinstance(updates, list) or not isinstance(names_raw, dict):
            raise SkillError("updates (list) and names (object mapping id->name) are required")
        names = {int(k): str(v) for k, v in names_raw.items()}
        min_days = int(payload.get("min_days") or (config or {}).get("min_days", 2))
        already_sorted = bool(payload.get("already_sorted", False))
        clusters = blockers.recurring(updates, names, min_days=min_days, already_sorted=already_sorted)
        return {
            "clusters": clusters,
            "unresolved_count": sum(1 for c in clusters if c["unresolved"]),
        }
