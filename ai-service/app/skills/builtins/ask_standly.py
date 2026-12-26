"""Built-in skill: ask-standly."""
from __future__ import annotations

from typing import Any

from ...schemas import SkillMetadata
from ...services import ask
from ..base import Skill, SkillError, register_skill


@register_skill
class AskStandlySkill(Skill):
    @property
    def metadata(self) -> SkillMetadata:
        return SkillMetadata(
            id="ask-standly",
            name="Ask Standly (Cited Q&A)",
            version="1.0.0",
            description="Answers natural-language standup questions deterministically with cited update evidence and no guessing.",
            category="qa",
            required_permissions=["skills:run", "voice:use"],
            input_schema={
                "type": "object",
                "required": ["question", "date"],
                "properties": {
                    "question": {"type": "string"},
                    "date": {"type": "string"},
                    "updates": {"type": "array", "items": {"type": "object"}},
                    "insights": {"type": "array", "items": {"type": "object"}},
                    "commitments": {"type": "array", "items": {"type": "object"}},
                },
            },
            output_schema={
                "type": "object",
                "properties": {
                    "question": {"type": "string"},
                    "lead": {"type": "string"},
                    "spoken": {"type": "string"},
                    "items": {"type": "array", "items": {"type": "string"}},
                    "sources": {"type": "array", "items": {"type": "object"}},
                    "grounded": {"type": "boolean"},
                },
            },
        )

    def execute(self, payload: dict[str, Any], config: dict[str, Any] | None = None) -> dict[str, Any]:
        question = payload.get("question")
        day = payload.get("date")
        if not isinstance(question, str) or not question.strip() or not isinstance(day, str):
            raise SkillError("question and date are required strings")
        return ask.answer_question(
            question=question,
            day=day,
            updates=payload.get("updates") or [],
            insights=payload.get("insights") or [],
            commitments=payload.get("commitments") or [],
        )
