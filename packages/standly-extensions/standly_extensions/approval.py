"""Human-in-the-loop (HITL) approval policy (CLAUDE.md rule 5).

Consequential plugins, skills, and MCP tools may never execute side effects
without explicit human approval. When unapproved, Standly returns an advisory
ApprovalProposal describing the intended action.
"""
from __future__ import annotations

import uuid
from typing import Any, Literal

from standly_core import redact_structure

from .contracts import ApprovalProposal, ExecutionContext


def build_approval_proposal(
    *,
    extension_type: Literal["plugin", "skill", "mcp_tool"],
    extension_id: str,
    summary: str,
    payload: dict[str, Any],
    required_permission: str,
    reason: str = "Consequential action requires explicit human approval before execution (CLAUDE.md rule 5).",
) -> ApprovalProposal:
    redacted_input = redact_structure(payload)
    return ApprovalProposal(
        proposal_id=f"prop-{uuid.uuid4().hex[:10]}",
        extension_type=extension_type,
        extension_id=extension_id,
        summary=summary,
        reason=reason,
        proposed_input=redacted_input if isinstance(redacted_input, dict) else {},
        required_permission=required_permission,
    )


def requires_approval_gate(
    *,
    requires_human_approval: bool,
    context: ExecutionContext | None,
) -> bool:
    """Return True when execution must pause for human approval."""
    if not requires_human_approval:
        return False
    if context is not None and context.is_human_approved():
        return False
    return True
