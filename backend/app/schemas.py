"""Pydantic models for API I/O and LLM/rule extraction output.

Deliberately contains NO performance or disciplinary fields (CLAUDE.md rule 3).
"""
from __future__ import annotations

import re
from datetime import date, time
from typing import Literal
from zoneinfo import ZoneInfo, ZoneInfoNotFoundError

from pydantic import BaseModel, Field, field_validator

CommitmentStatus = Literal["completed", "in_progress", "not_completed", "unknown"]
RoleScope = Literal["all", "team", "self"]
ReviewDecision = Literal["accepted", "dismissed", "deferred", "resolved", "clarification_requested", "edited"]
ReviewReason = Literal[
    "not_a_dependency", "not_a_blocker", "already_resolved", "wrong_person", "wrong_commitment",
    "duplicate", "wrong_recommendation", "other",
]
Language = Literal["en", "hi", "hinglish", "ta", "te", "kn", "ml", "mr", "bn"]


def _hhmm(v: str | None) -> str | None:
    if v is None:
        return v
    if not re.fullmatch(r"\d{2}:\d{2}", v):
        raise ValueError("use HH:MM")
    time.fromisoformat(v)
    return v


def _iso_date(v: str | None) -> str | None:
    if v is None or v == "":
        return None
    date.fromisoformat(v)
    return v


def _timezone(v: str | None) -> str | None:
    if v is None:
        return v
    try:
        ZoneInfo(v)
    except (ZoneInfoNotFoundError, ValueError) as exc:
        raise ValueError("unknown IANA timezone") from exc
    return v


class EmployeeIn(BaseModel):
    name: str = Field(min_length=1, max_length=120)
    phone: str = Field(min_length=6, max_length=20)
    role: str | None = None
    team_id: int = 1
    consent: bool = False
    calling_window_start: str = "10:00"
    calling_window_end: str = "18:00"
    timezone: str = "Asia/Kolkata"
    language: Language = "en"

    @field_validator("calling_window_start", "calling_window_end")
    @classmethod
    def _window(cls, v: str | None) -> str | None:
        return _hhmm(v)

    @field_validator("timezone")
    @classmethod
    def _tz_name(cls, v: str | None) -> str | None:
        return _timezone(v)


class EmployeePatch(BaseModel):
    name: str | None = Field(default=None, min_length=1, max_length=120)
    phone: str | None = Field(default=None, min_length=6, max_length=20)
    role: str | None = None
    consent: bool | None = None
    calling_window_start: str | None = None
    calling_window_end: str | None = None
    timezone: str | None = None
    language: Language | None = None
    skip_date: str | None = None

    @field_validator("calling_window_start", "calling_window_end")
    @classmethod
    def _window(cls, v: str | None) -> str | None:
        return _hhmm(v)

    @field_validator("timezone")
    @classmethod
    def _tz_name(cls, v: str | None) -> str | None:
        return _timezone(v)

    @field_validator("skip_date")
    @classmethod
    def _skip(cls, v: str | None) -> str | None:
        return _iso_date(v)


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

    @field_validator("date")
    @classmethod
    def _valid_date(cls, v: str | None) -> str | None:
        return _iso_date(v)


class InsightReviewIn(BaseModel):
    """A lead's decision about an insight (rule 5). Reasons are labels about the insight, not a person."""

    decision: ReviewDecision
    reason: ReviewReason | None = None
    note: str | None = Field(default=None, max_length=300)
    edited_summary: str | None = Field(default=None, max_length=500)
    as_of: str

    @field_validator("as_of")
    @classmethod
    def _iso(cls, v: str) -> str:
        date.fromisoformat(v)
        return v


class ActionDecisionIn(BaseModel):
    decision: Literal["approved", "rejected"]
    note: str | None = Field(default=None, max_length=300)


class CommitmentStatusIn(BaseModel):
    status: Literal["open", "in_progress", "reported_done"]
    note: str | None = Field(default=None, max_length=300)


class UpdateCorrectionIn(BaseModel):
    """Human correction of an extracted update. Only the fields given are changed."""

    yesterday_update: str | None = Field(default=None, max_length=1000)
    today_plan: str | None = Field(default=None, max_length=1000)
    blockers: list[str] | None = None
    dependencies: list[str] | None = None
    uncertain_dependencies: list[str] | None = None
    previous_commitment_status: CommitmentStatus | None = None
    note: str | None = Field(default=None, max_length=300)


class AliasIn(BaseModel):
    alias: str = Field(min_length=2, max_length=60)
    employee_id: int
    speaker_id: int | None = None

    @field_validator("alias")
    @classmethod
    def _strip_non_empty_alias(cls, v: str) -> str:
        cleaned = v.strip()
        if len(cleaned) < 2:
            raise ValueError("alias must contain at least 2 non-whitespace characters")
        return cleaned


class PromiseStateIn(BaseModel):
    state: Literal["open", "delivered", "cancelled"]


class ConsentIn(BaseModel):
    consent: bool


class SimulateCallIn(BaseModel):
    employee_id: int
    scenario_id: str | None = None
    transcript: list[str] | None = Field(default=None, max_length=40)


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
