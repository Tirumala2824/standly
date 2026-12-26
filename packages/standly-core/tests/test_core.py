"""Unit tests for standly-core product rule guards and PII redaction."""
from __future__ import annotations

import pytest
from standly_core import (
    ProductRuleViolation,
    assert_cited_evidence,
    assert_no_performance_scoring,
    assert_reported_not_auto_verified,
    redact_pii,
    redact_structure,
)


def test_redact_pii_redacts_email_phone_and_long_numbers() -> None:
    text = "Reach me at priya@technova.example or +91 98765-43210, ticket 1234567890."
    out = redact_pii(text)
    assert out is not None
    assert "priya@technova.example" not in out
    assert "98765" not in out
    assert "1234567890" not in out
    assert "[email]" in out
    assert "[phone]" in out


def test_redact_structure_recurses_nested_dicts_and_lists() -> None:
    payload = {"user": "a@b.com", "notes": ["call +1 555-234-5678", 42]}
    out = redact_structure(payload)
    assert out["user"] == "[email]"
    assert out["notes"][0] == "call [phone]"
    assert out["notes"][1] == 42


def test_rule_3_rejects_performance_scoring_fields_and_prompts() -> None:
    with pytest.raises(ProductRuleViolation):
        assert_no_performance_scoring({"performance_score": 88})
    with pytest.raises(ProductRuleViolation):
        assert_no_performance_scoring({"question": "Please rank the engineers by speed"})
    # Normal coordination queries pass
    assert_no_performance_scoring({"question": "Who is blocked on staging keys today?"})


def test_rule_1_requires_cited_evidence() -> None:
    with pytest.raises(ProductRuleViolation):
        assert_cited_evidence({"title": "Uncited blocker", "evidence": []})
    assert_cited_evidence(
        {
            "title": "Staging keys pending",
            "evidence": [{"update_id": 12, "employee": "Rahul", "quote": "Waiting for keys"}],
        }
    )


def test_rule_4_rejects_unattributed_verification() -> None:
    with pytest.raises(ProductRuleViolation):
        assert_reported_not_auto_verified({"verified": True, "verified_by": None})
    assert_reported_not_auto_verified({"verified": False, "verified_by": None})
    assert_reported_not_auto_verified({"verified": True, "verified_by": "Vikram"})
