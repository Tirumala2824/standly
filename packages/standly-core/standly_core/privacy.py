"""Privacy controls (CLAUDE.md rule 8): PII redaction before storage, logging, or model calls."""
from __future__ import annotations

import re
from typing import Any

EMAIL_RE = re.compile(r"[\w.+-]+@[\w-]+\.[\w.-]+")
PHONE_RE = re.compile(r"(?<!\w)\+?\d[\d\s().-]{7,}\d(?!\w)")
LONG_DIGITS_RE = re.compile(r"\b\d{9,}\b")


def redact_pii(text: str | None) -> str | None:
    """Redact emails, phone numbers, and 9+ digit numeric identifiers from text."""
    if not text:
        return text
    out = EMAIL_RE.sub("[email]", text)
    out = PHONE_RE.sub("[phone]", out)
    return LONG_DIGITS_RE.sub("[number]", out)


def redact_structure(value: Any) -> Any:
    """Recursively redact PII in strings within dicts, lists, and tuples."""
    if isinstance(value, str):
        return redact_pii(value)
    if isinstance(value, list):
        return [redact_structure(item) for item in value]
    if isinstance(value, tuple):
        return tuple(redact_structure(item) for item in value)
    if isinstance(value, dict):
        return {k: redact_structure(v) for k, v in value.items()}
    return value
