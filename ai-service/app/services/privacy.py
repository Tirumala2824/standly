"""Privacy controls (CLAUDE.md rule 8): delegates to shared standly-core PII redaction."""
from __future__ import annotations

from typing import Any

from standly_core import redact_pii

redact = redact_pii

PRESERVED_EXTRACTED_KEYS = frozenset(
    {"employee_name", "previous_commitment_status", "expected_date"}
)


def redact_extracted_data(value: Any) -> Any:
    """Recursively redact PII in extracted_data while preserving canonical keys."""
    if value is None:
        return None
    if isinstance(value, str):
        return redact_pii(value)
    if isinstance(value, list):
        return [redact_extracted_data(item) for item in value]
    if isinstance(value, tuple):
        return tuple(redact_extracted_data(item) for item in value)
    if isinstance(value, dict):
        return {
            k: v if k in PRESERVED_EXTRACTED_KEYS else redact_extracted_data(v)
            for k, v in value.items()
        }
    return value


__all__ = ["PRESERVED_EXTRACTED_KEYS", "redact", "redact_extracted_data", "redact_pii"]
