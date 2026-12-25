"""Production Skill protocol, registry, lifecycle, validation, and timeout execution."""
from __future__ import annotations

import concurrent.futures
import importlib
import pkgutil
import time
from abc import ABC, abstractmethod
from types import ModuleType
from typing import Any

from standly_core import ProductRuleViolation, assert_no_performance_scoring

from .approval import build_approval_proposal, requires_approval_gate
from .contracts import (
    ExecutionContext,
    ExtensionHealth,
    LifecycleState,
    SkillExecuteResponse,
    SkillMetadata,
)
from .validation import SchemaValidationError, validate_json_schema


class SkillError(Exception):
    """Raised when a skill fails validation, permission checks, timeout, or execution."""


class SkillPermissionError(PermissionError):
    """Raised when caller lacks required permission for a skill."""


class SkillTimeoutError(TimeoutError):
    """Raised when skill execution exceeds its configured timeout."""


class SkillNotFoundError(LookupError):
    """Raised when a requested skill id is not registered."""


class Skill(ABC):
    """Base protocol for all Standly AI skills with lifecycle hooks."""

    @property
    @abstractmethod
    def metadata(self) -> SkillMetadata:
        """Declarative metadata and JSON schemas for this skill."""

    def initialize(self) -> None:
        """Optional startup initialization hook."""

    def shutdown(self) -> None:
        """Optional cleanup hook called on service shutdown."""

    def health_check(self) -> ExtensionHealth:
        """Default health check reporting the skill's current readiness."""
        meta = self.metadata
        return ExtensionHealth(
            id=meta.id,
            ok=True,
            state=LifecycleState.ENABLED,
            message=f"Skill '{meta.name}' is ready.",
        )

    @abstractmethod
    def execute(self, payload: dict[str, Any], config: dict[str, Any] | None = None) -> dict[str, Any]:
        """Execute the skill with validated input and return structured JSON output."""


class SkillRegistry:
    """Thread-safe skill registry with discovery, validation, timeouts, permissions, and lifecycle."""

    def __init__(self) -> None:
        self._skills: dict[str, Skill] = {}
        self._states: dict[str, LifecycleState] = {}
        self._discovered_packages: set[str] = set()
        self._executor = concurrent.futures.ThreadPoolExecutor(
            max_workers=8, thread_name_prefix="standly-skill"
        )

    def register(self, skill: Skill) -> Skill:
        meta = skill.metadata
        self._skills[meta.id] = skill
        self._states[meta.id] = (
            LifecycleState.ENABLED if meta.enabled else LifecycleState.DISABLED
        )
        return skill

    def unregister(self, skill_id: str) -> None:
        skill = self._skills.pop(skill_id, None)
        if skill is not None:
            try:
                skill.shutdown()
            except Exception:
                pass
        self._states.pop(skill_id, None)

    def discover_package(self, package: ModuleType) -> None:
        pkg_name = package.__name__
        if pkg_name in self._discovered_packages:
            return
        if hasattr(package, "__path__"):
            for module_info in pkgutil.iter_modules(package.__path__):
                if not module_info.name.startswith("_"):
                    importlib.import_module(f"{pkg_name}.{module_info.name}")
        self._discovered_packages.add(pkg_name)

    def initialize_all(self) -> None:
        for skill_id, skill in self._skills.items():
            try:
                skill.initialize()
                if self._states.get(skill_id) in (
                    LifecycleState.REGISTERED,
                    LifecycleState.STOPPED,
                ):
                    self._states[skill_id] = (
                        LifecycleState.ENABLED
                        if skill.metadata.enabled
                        else LifecycleState.DISABLED
                    )
            except Exception:
                self._states[skill_id] = LifecycleState.ERROR

    def shutdown_all(self) -> None:
        for skill_id, skill in self._skills.items():
            try:
                skill.shutdown()
            finally:
                self._states[skill_id] = LifecycleState.STOPPED

    def enable(self, skill_id: str) -> SkillMetadata:
        skill = self.get(skill_id)
        self._states[skill_id] = LifecycleState.ENABLED
        return self._metadata_with_state(skill)

    def disable(self, skill_id: str) -> SkillMetadata:
        skill = self.get(skill_id)
        self._states[skill_id] = LifecycleState.DISABLED
        return self._metadata_with_state(skill)

    def health_check(self, skill_id: str) -> ExtensionHealth:
        skill = self.get(skill_id)
        state = self._states.get(skill_id, LifecycleState.ENABLED)
        if state == LifecycleState.DISABLED:
            return ExtensionHealth(
                id=skill_id,
                ok=False,
                state=LifecycleState.DISABLED,
                message=f"Skill '{skill_id}' is disabled.",
            )
        if state == LifecycleState.STOPPED:
            return ExtensionHealth(
                id=skill_id,
                ok=False,
                state=LifecycleState.STOPPED,
                message=f"Skill '{skill_id}' is stopped.",
            )
        try:
            health = skill.health_check()
            health.state = state
            return health
        except Exception as exc:
            self._states[skill_id] = LifecycleState.ERROR
            return ExtensionHealth(
                id=skill_id,
                ok=False,
                state=LifecycleState.ERROR,
                message=f"Health check failed: {exc}",
            )

    def _metadata_with_state(self, skill: Skill) -> SkillMetadata:
        meta = skill.metadata
        state = self._states.get(meta.id, LifecycleState.ENABLED)
        return meta.model_copy(
            update={
                "enabled": state == LifecycleState.ENABLED,
                "state": state,
            }
        )

    def list_metadata(self) -> list[SkillMetadata]:
        return [
            self._metadata_with_state(s)
            for s in sorted(self._skills.values(), key=lambda x: x.metadata.id)
        ]

    def get(self, skill_id: str) -> Skill:
        skill = self._skills.get(skill_id)
        if skill is None:
            raise SkillNotFoundError(f"skill '{skill_id}' not found")
        return skill

    def execute(
        self,
        skill_id: str,
        payload: dict[str, Any],
        config: dict[str, Any] | None = None,
        context: ExecutionContext | None = None,
    ) -> SkillExecuteResponse:
        skill = self.get(skill_id)
        meta = self._metadata_with_state(skill)

        if not meta.enabled or meta.state != LifecycleState.ENABLED:
            raise SkillError(f"skill '{skill_id}' is disabled (state={meta.state.value})")

        # Enforce RBAC permission boundaries when an explicit context is provided.
        if context is not None and context.permissions:
            for perm in meta.required_permissions:
                if not context.has_permission(perm):
                    raise SkillPermissionError(
                        f"Caller '{context.actor}' lacks required permission '{perm}' for skill '{skill_id}'."
                    )

        # Enforce CLAUDE.md Rule 3 (no performance scoring / rankings / disciplinary fields).
        try:
            assert_no_performance_scoring(payload)
        except ProductRuleViolation as exc:
            raise SkillError(str(exc)) from exc

        # Validate input and config schemas.
        try:
            validate_json_schema(payload, meta.input_schema, path="input")
            if config is not None and meta.config_schema:
                validate_json_schema(config, meta.config_schema, path="config")
        except SchemaValidationError as exc:
            raise SkillError(f"schema validation failed: {exc}") from exc

        # Enforce CLAUDE.md Rule 5 (human-in-the-loop approval for consequential skills).
        if requires_approval_gate(
            requires_human_approval=meta.requires_human_approval,
            context=context,
        ):
            proposal = build_approval_proposal(
                extension_type="skill",
                extension_id=meta.id,
                summary=f"Run consequential skill '{meta.name}'",
                payload=payload,
                required_permission=meta.required_permissions[0] if meta.required_permissions else "skills:run",
            )
            return SkillExecuteResponse(
                skill_id=meta.id,
                version=meta.version,
                ok=False,
                output={"status": "pending_approval", "proposal": proposal.model_dump()},
                duration_ms=0.0,
                warnings=["Execution paused pending explicit human approval."],
                approval_required=True,
                approval_proposal=proposal,
            )

        timeout = (
            context.timeout_seconds
            if context is not None and context.timeout_seconds is not None
            else meta.timeout_seconds
        )

        started = time.perf_counter()
        future = self._executor.submit(skill.execute, payload, config)
        try:
            output = future.result(timeout=timeout)
        except concurrent.futures.TimeoutError as exc:
            future.cancel()
            raise SkillTimeoutError(
                f"skill '{skill_id}' exceeded timeout of {timeout:.1f}s"
            ) from exc

        duration_ms = round((time.perf_counter() - started) * 1000.0, 2)
        return SkillExecuteResponse(
            skill_id=meta.id,
            version=meta.version,
            ok=True,
            output=output,
            duration_ms=duration_ms,
        )
