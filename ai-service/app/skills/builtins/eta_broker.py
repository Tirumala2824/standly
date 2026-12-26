"""Built-in skill: eta-broker."""
from __future__ import annotations

from typing import Any

from ...schemas import ExtractedUpdate, SkillMetadata
from ...services import broker
from ..base import Skill, SkillError, register_skill


@register_skill
class EtaBrokerSkill(Skill):
    @property
    def metadata(self) -> SkillMetadata:
        return SkillMetadata(
            id="eta-broker",
            name="ETA Promise Broker",
            version="1.0.0",
            description="Extracts coordination promises with due times and proposes human-approved ETA relay actions.",
            category="coordination",
            input_schema={
                "type": "object",
                "required": ["employee_id", "update", "update_date", "roster"],
                "properties": {
                    "employee_id": {"type": "integer"},
                    "update": {"type": "object"},
                    "update_date": {"type": "string"},
                    "roster": {"type": "object"},
                    "updates": {"type": "array", "items": {"type": "object"}},
                },
            },
            output_schema={
                "type": "object",
                "properties": {
                    "promises": {"type": "array", "items": {"type": "object"}},
                    "open_asks": {"type": "array", "items": {"type": "object"}},
                },
            },
        )

    def execute(self, payload: dict[str, Any], config: dict[str, Any] | None = None) -> dict[str, Any]:
        employee_id = payload.get("employee_id")
        update_raw = payload.get("update")
        update_date = payload.get("update_date")
        roster_raw = payload.get("roster")
        if (
            not isinstance(employee_id, int)
            or not isinstance(update_raw, dict)
            or not isinstance(update_date, str)
            or not isinstance(roster_raw, dict)
        ):
            raise SkillError("employee_id, update, update_date, and roster are required")
        roster = {int(k): str(v) for k, v in roster_raw.items()}
        ext = ExtractedUpdate.model_validate(update_raw)
        updates = payload.get("updates") or []
        asks = broker.open_asks(updates, roster, employee_id, update_date)
        promises = broker.extract_promises(
            employee_id, ext, update_date, roster, updates=updates, precomputed_asks=asks
        )
        return {"promises": promises, "open_asks": asks}
