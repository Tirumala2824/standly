"""Pydantic v2 models for the Standly AI & Skills microservice.

Deliberately contains NO performance, ranking, or disciplinary fields (CLAUDE.md rule 3).
"""
from __future__ import annotations

import json
from datetime import date
from typing import Any, Literal

from pydantic import BaseModel, Field, field_validator
from standly_extensions import (
    ApprovalProposal,
    ExecutionContext,
    ExtensionHealth,
    LifecycleState,
    PluginExecuteResponse,
    PluginManifest,
)

MAX_TEXT_LENGTH = 100_000
MAX_NAME_LENGTH = 200
MAX_DATE_LENGTH = 32
MAX_COLLECTION_ITEMS = 500
MAX_DICT_KEYS = 64
MAX_SKILL_INPUT_BYTES = 512 * 1024
MAX_SKILL_CONFIG_BYTES = 64 * 1024
MAX_EXTRACTED_DATA_BYTES = 128 * 1024


def _validate_dict_bounds(
    value: dict[str, Any] | None,
    *,
    field_name: str,
    max_keys: int,
    max_bytes: int,
) -> dict[str, Any] | None:
    if value is None:
        return None
    if len(value) > max_keys:
        raise ValueError(f"{field_name} exceeds maximum of {max_keys} keys")
    encoded = json.dumps(value, separators=(",", ":"), default=str).encode("utf-8")
    if len(encoded) > max_bytes:
        raise ValueError(f"{field_name} exceeds maximum serialized size of {max_bytes} bytes")
    return value

CommitmentStatus = Literal["completed", "in_progress", "not_completed", "unknown"]


class ExtractedUpdate(BaseModel):
    """Structured standup update extracted from transcript or Bolna post-call fields."""

    employee_name: str
    yesterday_update: str | None = None
    previous_commitment_status: CommitmentStatus = "unknown"
    today_plan: str | None = None
    blockers: list[str] = Field(default_factory=list)
    dependencies: list[str] = Field(default_factory=list)
    uncertain_dependencies: list[str] = Field(default_factory=list)
    expected_date: str | None = None
    notes: str | None = None

    @field_validator("expected_date")
    @classmethod
    def _valid_iso_date(cls, v: str | None) -> str | None:
        if v is None:
            return None
        date.fromisoformat(v)
        return v


class SkillMetadata(BaseModel):
    """Skill declaration plus live lifecycle state.

    `timeout_seconds` is nullable (None falls back to the service-wide default); `state` and
    `enabled` reflect enable/disable lifecycle; `requires_human_approval` marks consequential skills.
    """

    id: str
    name: str
    version: str
    description: str
    category: str = "standup"
    input_schema: dict[str, Any]
    output_schema: dict[str, Any]
    config_schema: dict[str, Any] = Field(default_factory=dict)
    required_permissions: list[str] = Field(default_factory=lambda: ["skills:run"])
    requires_human_approval: bool = False
    timeout_seconds: float | None = Field(default=None, gt=0)
    enabled: bool = True
    state: LifecycleState = LifecycleState.ENABLED


class SkillExecuteRequest(BaseModel):
    input: dict[str, Any] = Field(default_factory=dict)
    config: dict[str, Any] | None = None
    context: ExecutionContext | None = None

    @field_validator("input")
    @classmethod
    def _bound_input(cls, v: dict[str, Any]) -> dict[str, Any]:
        validated = _validate_dict_bounds(
            v,
            field_name="input",
            max_keys=MAX_DICT_KEYS,
            max_bytes=MAX_SKILL_INPUT_BYTES,
        )
        return validated if validated is not None else {}

    @field_validator("config")
    @classmethod
    def _bound_config(cls, v: dict[str, Any] | None) -> dict[str, Any] | None:
        return _validate_dict_bounds(
            v,
            field_name="config",
            max_keys=MAX_DICT_KEYS,
            max_bytes=MAX_SKILL_CONFIG_BYTES,
        )


class SkillExecuteResponse(BaseModel):
    skill_id: str
    version: str
    ok: bool
    output: dict[str, Any] = Field(default_factory=dict)
    duration_ms: float
    warnings: list[str] = Field(default_factory=list)
    approval_required: bool = False
    approval_proposal: ApprovalProposal | None = None


class PluginConfigureRequest(BaseModel):
    config: dict[str, Any] = Field(default_factory=dict)


class PluginExecuteRequest(BaseModel):
    input: dict[str, Any] = Field(default_factory=dict)
    context: ExecutionContext | None = None


class RedactRequest(BaseModel):
    text: str = Field(..., max_length=MAX_TEXT_LENGTH)


class RedactResponse(BaseModel):
    redacted: str


class ExtractRequest(BaseModel):
    transcript: str = Field(..., max_length=MAX_TEXT_LENGTH)
    employee_name: str = Field(..., max_length=MAX_NAME_LENGTH)
    known_names: list[str] = Field(default_factory=list, max_length=MAX_COLLECTION_ITEMS)
    roster: dict[int, str] | None = None
    aliases: list[tuple[str, int, int | None]] | None = Field(
        default=None, max_length=MAX_COLLECTION_ITEMS
    )
    extracted_data: dict[str, Any] | None = None
    today: str | None = Field(default=None, max_length=MAX_DATE_LENGTH)

    @field_validator("known_names")
    @classmethod
    def _bound_known_names(cls, v: list[str]) -> list[str]:
        for name in v:
            if len(name) > MAX_NAME_LENGTH:
                raise ValueError(f"known_names entries must be <= {MAX_NAME_LENGTH} characters")
        return v

    @field_validator("roster")
    @classmethod
    def _bound_roster(cls, v: dict[int, str] | None) -> dict[int, str] | None:
        if v is None:
            return None
        if len(v) > MAX_COLLECTION_ITEMS:
            raise ValueError(f"roster exceeds maximum of {MAX_COLLECTION_ITEMS} entries")
        for name in v.values():
            if len(name) > MAX_NAME_LENGTH:
                raise ValueError(f"roster values must be <= {MAX_NAME_LENGTH} characters")
        return v

    @field_validator("aliases")
    @classmethod
    def _bound_aliases(
        cls, v: list[tuple[str, int, int | None]] | None
    ) -> list[tuple[str, int, int | None]] | None:
        if v is None:
            return None
        for alias_text, _, _ in v:
            if len(alias_text) > MAX_NAME_LENGTH:
                raise ValueError(f"alias text must be <= {MAX_NAME_LENGTH} characters")
        return v

    @field_validator("extracted_data")
    @classmethod
    def _bound_extracted_data(cls, v: dict[str, Any] | None) -> dict[str, Any] | None:
        return _validate_dict_bounds(
            v,
            field_name="extracted_data",
            max_keys=MAX_DICT_KEYS,
            max_bytes=MAX_EXTRACTED_DATA_BYTES,
        )


class ExtractResponse(BaseModel):
    update: ExtractedUpdate
    method: str
    redacted_transcript: str


__all__ = [
    "ApprovalProposal",
    "CommitmentStatus",
    "ExecutionContext",
    "ExtensionHealth",
    "ExtractRequest",
    "ExtractResponse",
    "ExtractedUpdate",
    "LifecycleState",
    "PluginConfigureRequest",
    "PluginExecuteRequest",
    "PluginExecuteResponse",
    "PluginManifest",
    "RedactRequest",
    "RedactResponse",
    "SkillExecuteRequest",
    "SkillExecuteResponse",
    "SkillMetadata",
]
