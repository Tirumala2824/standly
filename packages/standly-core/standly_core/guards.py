"""Non-negotiable Standly product rule guards (CLAUDE.md rules 1, 3, 4).

1. Every generated insight must cite its source updates (`evidence` field).
3. Never evaluate employee performance or recommend discipline.
4. Reported completion is never automatically verified completion.
"""
from __future__ import annotations

import re
from typing import Any

FORBIDDEN_PERFORMANCE_TERMS: tuple[str, ...] = (
    "performance_score",
    "performance_rating",
    "employee_ranking",
    "rank_employees",
    "leaderboard",
    "disciplinary_action",
    "pip_recommendation",
    "underperformer",
    "top_performer",
    "sentiment_score",
)

_FORBIDDEN_PROMPT_RE = re.compile(
    r"\b("
    r"rank\s+(?:the\s+)?(?:engineers|employees|team|developers)"
    r"|performance\s+(?:score|rating|review|evaluation)"
    r"|who\s+is\s+(?:the\s+)?(?:worst|best|top|bottom)\s+(?:engineer|employee|performer)"
    r"|recommend\s+(?:discipline|firing|termination|pip)"
    r")\b",
    re.IGNORECASE,
)


class ProductRuleViolation(ValueError):
    """Raised when an operation violates a non-negotiable Standly product rule."""

    def __init__(self, rule: str, message: str) -> None:
        super().__init__(f"[{rule}] {message}")
        self.rule = rule
        self.message = message


def assert_no_performance_scoring(payload: Any) -> None:
    """Reject forbidden performance/ranking/disciplinary keys or prompt intents (CLAUDE.md rule 3)."""
    if isinstance(payload, dict):
        for key, value in payload.items():
            key_lower = str(key).strip().lower()
            if key_lower in FORBIDDEN_PERFORMANCE_TERMS:
                raise ProductRuleViolation(
                    "rule-3-no-performance-scoring",
                    f"Forbidden performance/disciplinary field '{key}' is not permitted in Standly.",
                )
            assert_no_performance_scoring(value)
    elif isinstance(payload, list):
        for item in payload:
            assert_no_performance_scoring(item)
    elif isinstance(payload, str):
        if _FORBIDDEN_PROMPT_RE.search(payload):
            raise ProductRuleViolation(
                "rule-3-no-performance-scoring",
                "Standly is a coordination assistant and never scores, ranks, or recommends discipline for employees.",
            )


def assert_cited_evidence(insight: dict[str, Any]) -> None:
    """Verify every insight carries non-empty cited source evidence (CLAUDE.md rule 1)."""
    evidence = insight.get("evidence")
    if not isinstance(evidence, list) or len(evidence) == 0:
        raise ProductRuleViolation(
            "rule-1-cited-evidence",
            "Every insight must include at least one cited evidence entry.",
        )
    for idx, item in enumerate(evidence):
        if not isinstance(item, dict):
            raise ProductRuleViolation(
                "rule-1-cited-evidence",
                f"Evidence entry at index {idx} must be an object.",
            )
        has_quote = isinstance(item.get("quote"), str) and bool(item["quote"].strip())
        has_ref = item.get("update_id") is not None or bool(item.get("employee"))
        if not (has_quote or has_ref):
            raise ProductRuleViolation(
                "rule-1-cited-evidence",
                f"Evidence entry at index {idx} must cite a quote or source update reference.",
            )


def assert_reported_not_auto_verified(commitment: dict[str, Any]) -> None:
    """Verify reported completion is never silently marked verified without a human verifier (CLAUDE.md rule 4)."""
    if commitment.get("verified") is True and not commitment.get("verified_by"):
        raise ProductRuleViolation(
            "rule-4-reported-not-verified",
            "A commitment cannot be marked verified without an explicit human verified_by actor.",
        )
