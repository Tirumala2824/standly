"""Pydantic models for API I/O and LLM/rule extraction output.

Deliberately contains NO performance or disciplinary fields (CLAUDE.md rule 3).
"""
from __future__ import annotations

from datetime import date
from typing import Literal

from pydantic import BaseModel, Field, field_validator

CommitmentStatus = Literal["completed", "in_progress", "not_completed", "unknown"]
RoleScope = Literal["all", "team", "self"]


class EmployeeIn(BaseModel):
    name: str = Field(min_length=1, max_length=120)
    phone: str = Field(min_length=6, max_length=20)
    role: str | None = None
    team_id: int = 1
    consent: bool = False
    calling_window_start: str = "10:00"
    calling_window_end: str = "18:00"


class EmployeePatch(BaseModel):
    name: str | None = None
    phone: str | None = None
    role: str | None = None
    consent: bool | None = None
    calling_window_start: str | None = None
    calling_window_end: str | None = None


class CallInitiate(BaseModel):
    employee_id: int


class LoginIn(BaseModel):
    email: str = Field(min_length=3, max_length=200)
    passcode: str = Field(min_length=1, max_length=200)


class RoleIn(BaseModel):
    id: str = Field(min_length=1, max_length=60)
    label: str = Field(min_length=1, max_length=80)
    group: str = "custom"
    tier: int = 50
    inherits: list[str] = Field(default_factory=list)
    scope: RoleScope = "team"
    visibleRoleIds: list[str] = Field(default_factory=list)
    tone: str = "#c8ff3e"
    permissions: list[str] = Field(default_factory=list)


class VoiceQueryIn(BaseModel):
    question: str = Field(min_length=1, max_length=500)
    date: str | None = None


class InsightReviewIn(BaseModel):
    """A lead's decision about an insight (rule 5). Reasons are labels about the insight, not a person."""

    decision: Literal["accepted", "dismissed", "deferred"]
    reason: Literal["not_a_dependency", "already_resolved", "wrong_person", "duplicate", "other"] | None = None
    note: str | None = Field(default=None, max_length=300)
    as_of: str

    @field_validator("as_of")
    @classmethod
    def _iso(cls, v: str) -> str:
        date.fromisoformat(v)
        return v


class ExtractedUpdate(BaseModel):
    """FR-04 structured update. Output of rules or validated LLM JSON."""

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
        date.fromisoformat(v)  # raises ValueError -> ValidationError
        return v
