"""Privacy controls (CLAUDE.md rule 8): PII redaction before storage or model calls."""
from __future__ import annotations

import re

EMAIL = re.compile(r"[\w.+-]+@[\w-]+\.[\w.-]+")
PHONE = re.compile(r"(?<!\w)\+?\d[\d\s().-]{7,}\d(?!\w)")
LONG_DIGITS = re.compile(r"\b\d{9,}\b")


def redact(text: str | None) -> str | None:
    if not text:
        return text
    out = EMAIL.sub("[email]", text)
    out = PHONE.sub("[phone]", out)
    return LONG_DIGITS.sub("[number]", out)
