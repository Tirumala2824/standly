"""Built-in skill: standup-extraction."""
from __future__ import annotations

from typing import Any

from ...schemas import SkillMetadata
from ...services import extraction, privacy
from ..base import Skill, SkillError, register_skill


@register_skill
class StandupExtractionSkill(Skill):
    @property
    def metadata(self) -> SkillMetadata:
        return SkillMetadata(
            id="standup-extraction",
            name="Standup Transcript Extraction",
            version="1.0.0",
            description="Redacts PII from a standup transcript and extracts yesterday's progress, today's plan, blockers, and dependencies.",
            category="extraction",
            input_schema={
                "type": "object",
                "required": ["transcript", "employee_name"],
                "properties": {
                    "transcript": {"type": "string"},
                    "employee_name": {"type": "string"},
                    "known_names": {"type": "array", "items": {"type": "string"}},
                    "extracted_data": {"type": ["object", "null"]},
                    "today": {"type": ["string", "null"]},
                },
            },
            output_schema={
                "type": "object",
                "properties": {
                    "update": {"type": "object"},
                    "method": {"type": "string"},
                    "redacted_transcript": {"type": "string"},
                },
            },
            config_schema={
                "type": "object",
                "properties": {
                    "bolna_extraction_category": {"type": "string", "default": "standup"},
                },
            },
        )

    def execute(self, payload: dict[str, Any], config: dict[str, Any] | None = None) -> dict[str, Any]:
        transcript = payload.get("transcript")
        employee_name = payload.get("employee_name")
        if not isinstance(transcript, str) or not isinstance(employee_name, str) or not employee_name.strip():
            raise SkillError("transcript and employee_name are required strings")
        redacted = privacy.redact(transcript) or ""
        known_names = [str(n) for n in payload.get("known_names") or []]
        category = (config or {}).get("bolna_extraction_category", "standup")
        structured = extraction.from_bolna(payload.get("extracted_data"), category=category)
        ext, method = extraction.extract_update(
            redacted,
            employee_name.strip(),
            known_names,
            structured=structured,
            today=payload.get("today"),
        )
        return {
            "update": ext.model_dump(),
            "method": method,
            "redacted_transcript": redacted,
        }
