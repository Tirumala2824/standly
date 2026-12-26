"""Pydantic v2 models for the Standly AI & Skills microservice.

Deliberately contains NO performance, ranking, or disciplinary fields (CLAUDE.md rule 3).
"""
from __future__ import annotations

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
    text: str


class RedactResponse(BaseModel):
    redacted: str


class ExtractRequest(BaseModel):
    transcript: str
    employee_name: str
    known_names: list[str] = Field(default_factory=list)
    roster: dict[int, str] | None = None
    aliases: list[tuple[str, int, int | None]] | None = None
    extracted_data: dict[str, Any] | None = None
    today: str | None = None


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
