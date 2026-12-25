"""Core Skill protocol, registry, and auto-discovery for Standly AI skills.

Adding a new skill requires only a single self-contained module inside
`ai-service/app/skills/builtins/` defining a `Skill` subclass decorated with `@register_skill`.
"""
from __future__ import annotations

import importlib
import pkgutil
import time
from abc import ABC, abstractmethod
from typing import Any

from ..schemas import SkillExecuteResponse, SkillMetadata


class SkillError(Exception):
    """Raised when a skill fails validation or execution."""


class SkillNotFoundError(LookupError):
    """Raised when a requested skill id is not registered."""


class Skill(ABC):
    """Base protocol for all Standly AI skills."""

    @property
    @abstractmethod
    def metadata(self) -> SkillMetadata:
        """Declarative metadata and JSON schemas for this skill."""

    @abstractmethod
    def execute(self, payload: dict[str, Any], config: dict[str, Any] | None = None) -> dict[str, Any]:
        """Execute the skill with validated input and return structured JSON output."""


class SkillRegistry:
    def __init__(self) -> None:
        self._skills: dict[str, Skill] = {}
        self._discovered = False

    def register(self, skill: Skill) -> Skill:
        meta = skill.metadata
        self._skills[meta.id] = skill
        return skill

    def discover_builtins(self) -> None:
        if self._discovered:
            return
        from . import builtins as builtins_pkg

        for module_info in pkgutil.iter_modules(builtins_pkg.__path__):
            if not module_info.name.startswith("_"):
                importlib.import_module(f"{builtins_pkg.__name__}.{module_info.name}")
        self._discovered = True

    def list_metadata(self) -> list[SkillMetadata]:
        self.discover_builtins()
        return [s.metadata for s in sorted(self._skills.values(), key=lambda x: x.metadata.id)]

    def get(self, skill_id: str) -> Skill:
        self.discover_builtins()
        skill = self._skills.get(skill_id)
        if skill is None:
            raise SkillNotFoundError(f"skill '{skill_id}' not found")
        return skill

    def execute(
        self,
        skill_id: str,
        payload: dict[str, Any],
        config: dict[str, Any] | None = None,
    ) -> SkillExecuteResponse:
        skill = self.get(skill_id)
        meta = skill.metadata
        if not meta.enabled:
            raise SkillError(f"skill '{skill_id}' is disabled")
        started = time.perf_counter()
        output = skill.execute(payload, config=config)
        duration_ms = round((time.perf_counter() - started) * 1000.0, 2)
        return SkillExecuteResponse(
            skill_id=meta.id,
            version=meta.version,
            ok=True,
            output=output,
            duration_ms=duration_ms,
        )


registry = SkillRegistry()


def register_skill(cls: type[Skill]) -> type[Skill]:
    """Class decorator that instantiates and registers a Skill automatically on import."""
    registry.register(cls())
    return cls
