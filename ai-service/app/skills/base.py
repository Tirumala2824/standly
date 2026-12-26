"""Core Skill protocol, registry, and auto-discovery for Standly AI skills.

Backed by the shared `standly-extensions` package for schema validation,
timeouts, permissions, human-in-the-loop approval, and lifecycle hooks.
"""
from __future__ import annotations

from standly_extensions import (
    ExecutionContext,
    ExtensionHealth,
    Skill,
    SkillError,
    SkillMetadata,
    SkillNotFoundError,
    SkillPermissionError,
    SkillRegistry as BaseSkillRegistry,
    SkillTimeoutError,
)


class StandlySkillRegistry(BaseSkillRegistry):
    """SkillRegistry wired to auto-discover `ai-service/app/skills/builtins/`."""

    def discover_builtins(self) -> None:
        from . import builtins as builtins_pkg

        self.discover_package(builtins_pkg)

    def list_metadata(self) -> list[SkillMetadata]:
        self.discover_builtins()
        return super().list_metadata()

    def get(self, skill_id: str) -> Skill:
        self.discover_builtins()
        return super().get(skill_id)


registry = StandlySkillRegistry()


def register_skill(cls: type[Skill]) -> type[Skill]:
    """Class decorator that instantiates and registers a Skill automatically on import."""
    registry.register(cls())
    return cls


__all__ = [
    "ExecutionContext",
    "ExtensionHealth",
    "Skill",
    "SkillError",
    "SkillMetadata",
    "SkillNotFoundError",
    "SkillPermissionError",
    "SkillRegistry",
    "SkillTimeoutError",
    "StandlySkillRegistry",
    "register_skill",
    "registry",
]

SkillRegistry = StandlySkillRegistry
