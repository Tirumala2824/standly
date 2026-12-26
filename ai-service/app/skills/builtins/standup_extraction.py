"""Built-in skill: standup-extraction."""
from __future__ import annotations

from typing import Any

from ...config import load_settings
from ...providers import build_llm_fn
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
                    "roster": {
                        "type": ["object", "null"],
                        "additionalProperties": {"type": "string"},
                    },
                    "aliases": {
                        "type": ["array", "null"],
                        "items": {
                            "type": "array",
                            "prefixItems": [
                                {"type": "string"},
                                {"type": "integer"},
                                {"type": ["integer", "null"]},
                            ],
                            "minItems": 3,
                            "maxItems": 3,
                        },
                    },
                    "extracted_data": {"type": ["object", "null"]},
                    "today": {"type": ["string", "null"]},
                },
            },
            output_schema={
                "type": "object",
                "required": ["update", "method", "redacted_transcript"],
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
        settings = load_settings()
        redacted = privacy.redact(transcript) or ""
        known_names = [str(n) for n in payload.get("known_names") or []]
        roster_raw = payload.get("roster")
        roster = {int(k): str(v) for k, v in roster_raw.items()} if isinstance(roster_raw, dict) else None
        aliases_raw = payload.get("aliases")
        aliases = (
            [(str(a[0]), int(a[1]), int(a[2]) if a[2] is not None else None) for a in aliases_raw]
            if isinstance(aliases_raw, list)
            else None
        )
        category = (config or {}).get("bolna_extraction_category", settings.bolna_extraction_category)
        redacted_extracted_data = privacy.redact_extracted_data(payload.get("extracted_data"))
        structured = extraction.from_bolna(redacted_extracted_data, category=category)
        today = payload.get("today")
        llm = build_llm_fn(settings, known_names=known_names, today=today)
        ext, method = extraction.extract_update(
            redacted,
            employee_name.strip(),
            known_names,
            llm=llm,
            structured=structured,
            roster=roster,
            aliases=aliases,
            today=today,
        )
        return {
            "update": ext.model_dump(),
            "method": method,
            "redacted_transcript": redacted,
        }
