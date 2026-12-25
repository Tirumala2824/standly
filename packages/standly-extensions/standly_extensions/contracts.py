"""Shared contracts and Pydantic v2 schemas for Standly plugins and skills."""
from __future__ import annotations

from datetime import datetime, timezone
from enum import Enum
from typing import Any, Literal

from pydantic import BaseModel, Field


class LifecycleState(str, Enum):
    REGISTERED = "registered"
    INITIALIZED = "initialized"
    ENABLED = "enabled"
    DISABLED = "disabled"
    STOPPED = "stopped"
    ERROR = "error"


class ExecutionContext(BaseModel):
    """Caller identity, RBAC permissions, timeout override, and human-approval metadata."""

    actor: str = "system"
    permissions: list[str] = Field(default_factory=list)
    approved_by: str | None = None
    approval_note: str | None = None
    timeout_seconds: float | None = Field(default=None, gt=0.0, le=120.0)

    def has_permission(self, perm: str) -> bool:
        return "*" in self.permissions or perm in self.permissions

    def is_human_approved(self) -> bool:
        return bool(self.approved_by and self.approved_by.strip())


class ApprovalProposal(BaseModel):
    """Advisory proposal emitted when a consequential extension requires human approval."""

    proposal_id: str
    extension_type: Literal["plugin", "skill", "mcp_tool"]
    extension_id: str
    summary: str
    reason: str
    proposed_input: dict[str, Any] = Field(default_factory=dict)
    required_permission: str
    created_at: str = Field(default_factory=lambda: datetime.now(timezone.utc).isoformat())


class ExtensionHealth(BaseModel):
    """Structured health report for a plugin or skill."""

    id: str
    ok: bool
    state: LifecycleState
    message: str
    checked_at: str = Field(default_factory=lambda: datetime.now(timezone.utc).isoformat())
    details: dict[str, Any] = Field(default_factory=dict)


class SkillMetadata(BaseModel):
    """Declarative metadata, JSON schemas, permissions, and safeguards for a Skill."""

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
    timeout_seconds: float = Field(default=15.0, gt=0.0, le=120.0)
    enabled: bool = True
    state: LifecycleState = LifecycleState.ENABLED


class SkillExecuteResponse(BaseModel):
    skill_id: str
    version: str
    ok: bool
    output: dict[str, Any] = Field(default_factory=dict)
    duration_ms: float
    warnings: list[str] = Field(default_factory=list)
    approval_required: bool = False
    approval_proposal: ApprovalProposal | None = None


class PluginManifest(BaseModel):
    """Declarative manifest for a Standly Plugin."""

    id: str
    name: str
    version: str
    description: str
    category: str = "workflow"
    author: str = "standly"
    config_schema: dict[str, Any] = Field(default_factory=dict)
    input_schema: dict[str, Any] = Field(default_factory=dict)
    output_schema: dict[str, Any] = Field(default_factory=dict)
    required_permissions: list[str] = Field(default_factory=lambda: ["skills:run"])
    requires_human_approval: bool = False
    timeout_seconds: float = Field(default=15.0, gt=0.0, le=120.0)
    enabled: bool = True
    state: LifecycleState = LifecycleState.REGISTERED
    config: dict[str, Any] = Field(default_factory=dict)


class PluginExecuteResponse(BaseModel):
    plugin_id: str
    version: str
    ok: bool
    output: dict[str, Any] = Field(default_factory=dict)
    duration_ms: float
    warnings: list[str] = Field(default_factory=list)
    approval_required: bool = False
    approval_proposal: ApprovalProposal | None = None
