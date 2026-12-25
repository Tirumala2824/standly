"""Small text helpers shared by extraction, commitments, and blocker clustering."""
from __future__ import annotations

import re
from collections.abc import Iterable

# Words that carry no topical signal for matching blockers or commitments.
GENERIC = frozenset(
    ["a", "an", "the", "and", "or", "of", "to", "on", "for", "from", "by", "with", "in", "into", "without", "after", "until", "because", "that", "this", "it", "i", "im", "i'm", "am", "is", "are", "be", "been", "was", "were", "will", "would", "can", "cant", "can't", "couldn", "didn", "don", "not", "yet", "still", "pending", "need", "needs", "needing", "unable", "cannot", "waiting", "wait", "waits", "blocked", "blocker", "blocking", "today", "yesterday", "tomorrow", "working", "work", "my", "our", "we", "you", "ll"]
)


def tokens(text: str) -> frozenset[str]:
    return frozenset(t for t in re.findall(r"[a-z0-9]+", text.lower()) if len(t) > 1 and t not in GENERIC)


def overlap(a: frozenset[str], b: frozenset[str]) -> float:
    """Overlap coefficient: shared tokens / size of the smaller set."""
    if not a or not b:
        return 0.0
    return len(a & b) / min(len(a), len(b))


def dedupe(items: Iterable[str]) -> list[str]:
    seen: set[str] = set()
    out: list[str] = []
    for item in items:
        cleaned = item.strip()
        key = cleaned.lower()
        if cleaned and key not in seen:
            seen.add(key)
            out.append(cleaned)
    return out
