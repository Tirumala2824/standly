"""Built-in skill: dependency-detection."""
from __future__ import annotations

from typing import Any

from ...schemas import SkillMetadata
from ...services import dependencies
from ..base import Skill, SkillError, register_skill


@register_skill
class DependencyDetectionSkill(Skill):
    @property
    def metadata(self) -> SkillMetadata:
        return SkillMetadata(
            id="dependency-detection",
            name="Cross-Employee Dependency Detection",
            version="1.0.0",
            description="Detects circular, one-way, and ambiguous dependencies from blocking statements and builds a cited dependency graph.",
            category="dependencies",
            required_permissions=["skills:run", "insights:read"],
            input_schema={
                "type": "object",
                "required": ["updates", "names"],
                "properties": {
                    "updates": {"type": "array", "items": {"type": "object"}},
                    "names": {"type": "object"},
                    "as_of": {"type": ["string", "null"]},
                    "window_days": {"type": "integer", "default": 3},
                },
            },
            output_schema={
                "type": "object",
                "properties": {
                    "insights": {"type": "array", "items": {"type": "object"}},
                    "graph": {"type": "object"},
                },
            },
        )

    def execute(self, payload: dict[str, Any], config: dict[str, Any] | None = None) -> dict[str, Any]:
        updates = payload.get("updates")
        names_raw = payload.get("names")
        if not isinstance(updates, list) or not isinstance(names_raw, dict):
            raise SkillError("updates (list) and names (object mapping id->name) are required")
        names = {int(k): str(v) for k, v in names_raw.items()}
        as_of = payload.get("as_of") or (max(u["update_date"] for u in updates) if updates else "2026-01-01")
        window_days = int(payload.get("window_days") or (config or {}).get("window_days", dependencies.WINDOW_DAYS))
        computed_edges = dependencies.edges(updates, names, as_of=as_of, window_days=window_days)
        insights = dependencies.detect(
            updates, names, as_of=as_of, window_days=window_days, precomputed_edges=computed_edges
        )
        graph = dependencies.graph(
            updates, names, as_of=as_of, window_days=window_days, precomputed_edges=computed_edges
        )
        return {"insights": insights, "graph": graph}
