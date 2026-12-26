"""Core Skill protocol, registry, schema validation, lifecycle, and discovery for Standly AI skills.

Adding a new built-in skill requires a self-contained module inside
`ai-service/app/skills/builtins/` defining a `Skill` subclass decorated with `@register_skill`.
External packages can register skills via Python package entry points in the `standly.skills` group.
"""
from __future__ import annotations

import asyncio
import importlib
import importlib.metadata
import inspect
import logging
import pkgutil
import time
from abc import ABC, abstractmethod
from collections.abc import Awaitable
from dataclasses import dataclass
from typing import Any, Literal

import jsonschema
from jsonschema import Draft202012Validator

from ..schemas import SkillExecuteResponse, SkillMetadata

logger = logging.getLogger("standly.ai.skills")

ENTRYPOINT_GROUP = "standly.skills"
ValidationTarget = Literal["input", "config", "output"]


class SkillError(Exception):
    """Raised when a skill fails validation or execution."""


class SkillNotFoundError(LookupError):
    """Raised when a requested skill id is not registered."""


class SkillRegistrationError(SkillError):
    """Raised when a skill cannot be registered (duplicate id or invalid schema)."""


class DuplicateSkillError(SkillRegistrationError):
    """Raised when attempting to register a skill with an already-registered id."""


class SkillSchemaError(SkillRegistrationError):
    """Raised when a skill declares a malformed JSON Schema."""


class SkillValidationError(SkillError):
    """Raised when a skill payload or config fails JSON Schema validation."""

    def __init__(
        self,
        skill_id: str,
        target: ValidationTarget,
        errors: list[dict[str, Any]],
    ) -> None:
        self.skill_id = skill_id
        self.target = target
        self.errors = errors
        first = errors[0]["message"] if errors else "schema validation failed"
        path = errors[0]["path"] if errors else "$"
        loc = f" at '{path}'" if path and path != "$" else ""
        super().__init__(f"invalid {target} for skill '{skill_id}'{loc}: {first}")


class SkillOutputValidationError(SkillValidationError):
    """Raised when a skill returns output that violates its declared output_schema."""

    def __init__(self, skill_id: str, errors: list[dict[str, Any]]) -> None:
        super().__init__(skill_id, "output", errors)


class SkillTimeoutError(SkillError):
    """Raised when a skill execution exceeds its configured timeout."""

    def __init__(self, skill_id: str, timeout_seconds: float) -> None:
        self.skill_id = skill_id
        self.timeout_seconds = timeout_seconds
        super().__init__(f"skill '{skill_id}' timed out after {timeout_seconds}s")


@dataclass(frozen=True)
class _CompiledValidators:
    input_validator: Draft202012Validator
    output_validator: Draft202012Validator
    config_validator: Draft202012Validator


def _compile_schema(schema: Any, *, skill_id: str, label: str) -> Draft202012Validator:
    if not isinstance(schema, dict):
        raise SkillSchemaError(f"skill '{skill_id}' {label} must be a JSON Schema object")
    try:
        Draft202012Validator.check_schema(schema)
    except jsonschema.SchemaError as exc:
        raise SkillSchemaError(f"skill '{skill_id}' has invalid {label}: {exc.message}") from exc
    return Draft202012Validator(schema)


def _safe_error_message(err: jsonschema.ValidationError) -> str:
    """Build a human-readable schema error message without echoing raw user values or PII."""
    validator = str(err.validator)
    vval = err.validator_value
    if validator == "required":
        if isinstance(vval, list) and isinstance(err.instance, dict):
            missing = [str(k) for k in vval if k not in err.instance]
            if len(missing) == 1:
                return f"'{missing[0]}' is a required property"
            if missing:
                joined = ", ".join(f"'{k}'" for k in missing)
                return f"missing required properties: {joined}"
        return "missing required property"
    if validator == "type":
        return f"expected type {vval!r}"
    if validator == "enum":
        return f"value must be one of {vval!r}"
    if validator == "const":
        return f"value must equal {vval!r}"
    if validator in (
        "minimum",
        "maximum",
        "exclusiveMinimum",
        "exclusiveMaximum",
        "minLength",
        "maxLength",
        "minItems",
        "maxItems",
        "minProperties",
        "maxProperties",
    ):
        return f"violates {validator} constraint ({vval})"
    if validator == "pattern":
        return "does not match required pattern"
    if validator == "format":
        return f"does not match required format {vval!r}"
    if validator == "additionalProperties":
        return "unexpected additional property"
    return f"failed schema constraint '{validator}'"


def _format_validation_errors(
    errors: list[jsonschema.ValidationError],
    *,
    target: ValidationTarget,
) -> list[dict[str, Any]]:
    formatted: list[dict[str, Any]] = []
    for err in sorted(errors, key=lambda e: (list(e.absolute_path), str(e.validator))):
        path = ".".join(str(p) for p in err.absolute_path) or "$"
        formatted.append(
            {
                "target": target,
                "path": path,
                "validator": str(err.validator),
                "message": _safe_error_message(err),
            }
        )
    return formatted


async def _invoke_maybe_async(fn: Any, *args: Any, **kwargs: Any) -> Any:
    """Run an async callable directly or offload a legacy synchronous callable to a worker thread."""
    if inspect.iscoroutinefunction(fn):
        return await fn(*args, **kwargs)
    result = await asyncio.to_thread(fn, *args, **kwargs)
    if inspect.isawaitable(result):
        return await result
    return result


class Skill(ABC):
    """Base protocol for all Standly AI skills.

    Subclasses may implement `execute`, `init`, `health_check`, and `shutdown` as either
    `async def` coroutines or synchronous `def` methods (offloaded automatically to a worker thread).
    """

    @property
    @abstractmethod
    def metadata(self) -> SkillMetadata:
        """Declarative metadata and JSON schemas for this skill."""

    @abstractmethod
    def execute(
        self,
        payload: dict[str, Any],
        config: dict[str, Any] | None = None,
    ) -> dict[str, Any] | Awaitable[dict[str, Any]]:
        """Execute the skill with validated input and return structured JSON output."""

    async def init(self) -> None:
        """Optional startup lifecycle hook invoked during FastAPI lifespan startup."""
        return

    async def health_check(self) -> bool | dict[str, Any]:
        """Optional readiness/health hook returning a boolean or dict with a 'healthy' key."""
        return True

    async def shutdown(self) -> None:
        """Optional teardown lifecycle hook invoked during FastAPI lifespan shutdown."""
        return


class SkillRegistry:
    def __init__(
        self,
        *,
        default_timeout_seconds: float = 10.0,
        health_check_timeout_seconds: float = 2.0,
        entrypoint_group: str = ENTRYPOINT_GROUP,
    ) -> None:
        self._skills: dict[str, Skill] = {}
        self._validators: dict[str, _CompiledValidators] = {}
        self._initialized: list[str] = []
        self._builtins_discovered = False
        self._entrypoints_discovered = False
        self._default_timeout_seconds = default_timeout_seconds
        self._health_check_timeout_seconds = health_check_timeout_seconds
        self._entrypoint_group = entrypoint_group

    def configure(
        self,
        *,
        default_timeout_seconds: float | None = None,
        health_check_timeout_seconds: float | None = None,
    ) -> None:
        if default_timeout_seconds is not None:
            if default_timeout_seconds <= 0:
                raise ValueError("default_timeout_seconds must be positive")
            self._default_timeout_seconds = default_timeout_seconds
        if health_check_timeout_seconds is not None:
            if health_check_timeout_seconds <= 0:
                raise ValueError("health_check_timeout_seconds must be positive")
            self._health_check_timeout_seconds = health_check_timeout_seconds

    def register(self, skill: Skill) -> Skill:
        if not isinstance(skill, Skill):
            raise SkillRegistrationError(f"expected a Skill instance, got {type(skill).__name__}")
        meta = skill.metadata
        if not isinstance(meta.id, str) or not meta.id.strip():
            raise SkillRegistrationError("skill metadata.id must be a non-empty string")
        if meta.id in self._skills:
            raise DuplicateSkillError(f"skill '{meta.id}' is already registered")
        validators = _CompiledValidators(
            input_validator=_compile_schema(meta.input_schema, skill_id=meta.id, label="input_schema"),
            output_validator=_compile_schema(meta.output_schema, skill_id=meta.id, label="output_schema"),
            config_validator=_compile_schema(meta.config_schema, skill_id=meta.id, label="config_schema"),
        )
        self._skills[meta.id] = skill
        self._validators[meta.id] = validators
        return skill

    def discover_builtins(self) -> None:
        if self._builtins_discovered:
            return
        from . import builtins as builtins_pkg

        for module_info in pkgutil.iter_modules(builtins_pkg.__path__):
            if not module_info.name.startswith("_"):
                importlib.import_module(f"{builtins_pkg.__name__}.{module_info.name}")
        self._builtins_discovered = True

    def discover_entrypoints(self, group: str | None = None) -> int:
        if self._entrypoints_discovered and group is None:
            return 0
        target_group = group or self._entrypoint_group
        eps = importlib.metadata.entry_points(group=target_group)
        loaded_count = 0
        for ep in eps:
            loaded = ep.load()
            if isinstance(loaded, Skill):
                if any(existing is loaded for existing in self._skills.values()):
                    continue
                self.register(loaded)
                loaded_count += 1
            elif isinstance(loaded, type) and issubclass(loaded, Skill):
                if any(type(existing) is loaded for existing in self._skills.values()):
                    continue
                self.register(loaded())
                loaded_count += 1
            elif callable(loaded):
                instance = loaded()
                if not isinstance(instance, Skill):
                    raise SkillRegistrationError(
                        f"entry point '{ep.name}' in group '{target_group}' did not return a Skill"
                    )
                self.register(instance)
                loaded_count += 1
            else:
                raise SkillRegistrationError(
                    f"entry point '{ep.name}' in group '{target_group}' is not a Skill or factory"
                )
        if group is None:
            self._entrypoints_discovered = True
        return loaded_count

    def discover(self) -> None:
        self.discover_builtins()
        self.discover_entrypoints()

    async def startup(self) -> None:
        self.discover()
        for skill_id in sorted(self._skills.keys()):
            if skill_id in self._initialized:
                continue
            skill = self._skills[skill_id]
            try:
                await _invoke_maybe_async(skill.init)
            except Exception:
                await self.shutdown()
                raise
            self._initialized.append(skill_id)

    async def shutdown(self) -> None:
        for skill_id in reversed(self._initialized):
            skill = self._skills.get(skill_id)
            if skill is None:
                continue
            try:
                await _invoke_maybe_async(skill.shutdown)
            except Exception as exc:  # noqa: BLE001
                logger.warning(
                    "skill_shutdown_failed skill_id=%s error_type=%s",
                    skill_id,
                    type(exc).__name__,
                )
        self._initialized.clear()

    async def check_health(self) -> dict[str, dict[str, Any]]:
        self.discover()
        results: dict[str, dict[str, Any]] = {}
        for skill_id in sorted(self._skills.keys()):
            skill = self._skills[skill_id]
            meta = skill.metadata
            healthy = True
            extra: dict[str, Any] = {}
            try:
                raw = await asyncio.wait_for(
                    _invoke_maybe_async(skill.health_check),
                    timeout=self._health_check_timeout_seconds,
                )
                if isinstance(raw, bool):
                    healthy = raw
                elif isinstance(raw, dict):
                    healthy = bool(raw.get("healthy", True))
                    extra = {
                        k: v
                        for k, v in raw.items()
                        if k not in ("healthy", "status", "version", "enabled")
                    }
                else:
                    healthy = bool(raw)
            except TimeoutError:
                healthy = False
                extra = {"reason": "health_check_timeout"}
                logger.warning("skill_health_timeout skill_id=%s", skill_id)
            except Exception as exc:  # noqa: BLE001
                healthy = False
                extra = {"reason": type(exc).__name__}
                logger.warning(
                    "skill_health_failed skill_id=%s error_type=%s",
                    skill_id,
                    type(exc).__name__,
                )
            results[skill_id] = {
                "healthy": healthy,
                "status": "ok" if healthy else "unhealthy",
                "version": meta.version,
                "enabled": meta.enabled,
                **extra,
            }
        return results

    def list_metadata(self) -> list[SkillMetadata]:
        self.discover()
        return [s.metadata for s in sorted(self._skills.values(), key=lambda x: x.metadata.id)]

    def get(self, skill_id: str) -> Skill:
        self.discover()
        skill = self._skills.get(skill_id)
        if skill is None:
            raise SkillNotFoundError(f"skill '{skill_id}' not found")
        return skill

    async def execute(
        self,
        skill_id: str,
        payload: dict[str, Any],
        config: dict[str, Any] | None = None,
        *,
        timeout_seconds: float | None = None,
    ) -> SkillExecuteResponse:
        skill = self.get(skill_id)
        meta = skill.metadata
        if not meta.enabled:
            raise SkillError(f"skill '{skill_id}' is disabled")

        validators = self._validators[meta.id]

        input_errors = list(validators.input_validator.iter_errors(payload))
        if input_errors:
            raise SkillValidationError(
                meta.id,
                "input",
                _format_validation_errors(input_errors, target="input"),
            )

        config_value = {} if config is None else config
        config_errors = list(validators.config_validator.iter_errors(config_value))
        if config_errors:
            raise SkillValidationError(
                meta.id,
                "config",
                _format_validation_errors(config_errors, target="config"),
            )

        effective_timeout = (
            timeout_seconds
            if timeout_seconds is not None
            else (meta.timeout_seconds if meta.timeout_seconds is not None else self._default_timeout_seconds)
        )

        started = time.perf_counter()
        try:
            output = await asyncio.wait_for(
                _invoke_maybe_async(skill.execute, payload, config=config),
                timeout=effective_timeout,
            )
        except TimeoutError as exc:
            logger.warning(
                "skill_timeout skill_id=%s timeout_seconds=%.3f",
                meta.id,
                effective_timeout,
            )
            raise SkillTimeoutError(meta.id, effective_timeout) from exc

        if not isinstance(output, dict):
            logger.error(
                "skill_output_invalid_type skill_id=%s actual_type=%s",
                meta.id,
                type(output).__name__,
            )
            raise SkillOutputValidationError(
                meta.id,
                [
                    {
                        "target": "output",
                        "path": "$",
                        "validator": "type",
                        "message": "expected type 'object'",
                    }
                ],
            )

        output_errors = list(validators.output_validator.iter_errors(output))
        if output_errors:
            formatted = _format_validation_errors(output_errors, target="output")
            logger.error(
                "skill_output_schema_violation skill_id=%s error_count=%d",
                meta.id,
                len(formatted),
            )
            raise SkillOutputValidationError(meta.id, formatted)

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
