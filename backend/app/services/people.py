"""Who is a sentence talking about? Entity resolution for teammates (PRD 5.2, rule 2).

Indian teams routinely share first names (the demo org has two Rahuls, two Priyas, two Snehas),
so a first name alone must never fan out into an edge to everyone called that.

Resolution order for each mention in a piece of text:
  1. full name ("Priya Nair")                        -> that person
  2. a glossary alias (person_aliases, set by leads) -> that person
  3. a first name held by exactly one teammate       -> that person
  4. a first name held by several teammates          -> ambiguous: candidates listed, no edge

The speaker is never a candidate for their own mention.
"""
from __future__ import annotations

import re
import sqlite3
from dataclasses import dataclass, field


@dataclass(frozen=True)
class Mention:
    text: str                                   # what was said, e.g. "Priya" or "Priya Nair"
    employee_id: int | None                     # resolved person, None when ambiguous
    candidates: tuple[int, ...] = field(default=())
    method: str = "full_name"                   # full_name | alias | first_name | ambiguous

    @property
    def ambiguous(self) -> bool:
        return self.employee_id is None


def _word(text: str) -> str:
    return rf"(?<![\w-]){re.escape(text)}(?![\w-])"


def load_aliases(conn: sqlite3.Connection | None) -> list[tuple[str, int, int | None]]:
    if conn is None:
        return []
    try:
        rows = conn.execute("SELECT alias, employee_id, speaker_id FROM person_aliases").fetchall()
    except sqlite3.OperationalError:  # older schema without the glossary table
        return []
    return [(r["alias"], int(r["employee_id"]), r["speaker_id"]) for r in rows]


def resolve(
    text: str,
    names: dict[int, str],
    speaker_id: int | None = None,
    aliases: list[tuple[str, int, int | None]] | None = None,
) -> list[Mention]:
    """Every teammate mention in `text`, resolved or flagged ambiguous. Order of appearance."""
    if not text:
        return []
    others = {i: n for i, n in names.items() if i != speaker_id}
    taken: list[tuple[int, int]] = []           # spans already explained by a longer match
    found: list[tuple[int, Mention]] = []

    def free(start: int, end: int) -> bool:
        return all(end <= s or start >= e for s, e in taken)

    # 1. Full names, longest first so "Priya Nair" wins over "Priya".
    for emp_id, name in sorted(others.items(), key=lambda kv: -len(kv[1])):
        if len(name.split()) < 2:
            continue
        for m in re.finditer(_word(name), text, re.IGNORECASE):
            if free(m.start(), m.end()):
                taken.append((m.start(), m.end()))
                found.append((m.start(), Mention(m.group(0), emp_id, (emp_id,), "full_name")))

    # 2. Glossary aliases (speaker-specific aliases beat global ones).
    for alias, emp_id, alias_speaker in sorted(aliases or [], key=lambda a: (a[2] is None, -len(a[0]))):
        if emp_id not in others or (alias_speaker is not None and alias_speaker != speaker_id):
            continue
        for m in re.finditer(_word(alias), text, re.IGNORECASE):
            if free(m.start(), m.end()):
                taken.append((m.start(), m.end()))
                found.append((m.start(), Mention(m.group(0), emp_id, (emp_id,), "alias")))

    # 3/4. First names.
    by_first: dict[str, list[int]] = {}
    for emp_id, name in others.items():
        by_first.setdefault(name.split()[0].lower(), []).append(emp_id)
    for first, ids in by_first.items():
        if len(first) < 2:
            continue
        for m in re.finditer(_word(first), text, re.IGNORECASE):
            if not free(m.start(), m.end()):
                continue
            taken.append((m.start(), m.end()))
            if len(ids) == 1:
                found.append((m.start(), Mention(m.group(0), ids[0], (ids[0],), "first_name")))
            else:
                found.append((m.start(), Mention(m.group(0), None, tuple(sorted(ids)), "ambiguous")))

    found.sort(key=lambda x: x[0])
    return [m for _, m in found]


def strip_mentions(text: str, mentions: list[Mention]) -> str:
    """Remove the names (and a leading from/by/on/with) so the remainder reads as the subject."""
    out = text
    for m in mentions:
        out = re.sub(rf"\s*\b(from|by|on|with|to)?\s*{_word(m.text)}('s)?", "", out, flags=re.IGNORECASE)
    return out
