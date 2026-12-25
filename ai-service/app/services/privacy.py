"""Privacy controls (CLAUDE.md rule 8): delegates to shared standly-core PII redaction."""
from __future__ import annotations

from standly_core import redact_pii

redact = redact_pii

__all__ = ["redact", "redact_pii"]
