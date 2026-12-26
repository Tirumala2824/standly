"""Privacy controls (CLAUDE.md rule 8): delegates to shared standly-core PII redaction."""
from __future__ import annotations

from standly_core import redact_pii, redact_structure

redact = redact_pii
redact_value = redact_structure

__all__ = ["redact", "redact_pii", "redact_structure", "redact_value"]
