"""Entity resolution for teammates (PRD 5.2, rule 2): full name > alias > unique first name > ambiguous."""
from __future__ import annotations

import re
from dataclasses import dataclass, field


@dataclass(frozen=True)
class Mention:
    text: str
    employee_id: int | None
    candidates: tuple[int, ...] = field(default=())
    method: str = "full_name"

    @property
    def ambiguous(self) -> bool:
        return self.employee_id is None


def _word(text: str) -> str:
    return rf"(?<![\w-]){re.escape(text)}(?![\w-])"


def resolve(
    text: str,
    names: dict[int, str],
    speaker_id: int | None = None,
    aliases: list[tuple[str, int, int | None]] | None = None,
) -> list[Mention]:
    if not text:
        return []
    others = {i: n for i, n in names.items() if i != speaker_id}
    taken: list[tuple[int, int]] = []
    found: list[tuple[int, Mention]] = []

    def free(start: int, end: int) -> bool:
        return all(end <= s or start >= e for s, e in taken)

    for emp_id, name in sorted(others.items(), key=lambda kv: -len(kv[1])):
        if len(name.split()) < 2:
            continue
        for m in re.finditer(_word(name), text, re.IGNORECASE):
            if free(m.start(), m.end()):
                taken.append((m.start(), m.end()))
                found.append((m.start(), Mention(m.group(0), emp_id, (emp_id,), "full_name")))

    for alias, emp_id, alias_speaker in sorted(aliases or [], key=lambda a: (a[2] is None, -len(a[0]))):
        if emp_id not in others or (alias_speaker is not None and alias_speaker != speaker_id):
            continue
        for m in re.finditer(_word(alias), text, re.IGNORECASE):
            if free(m.start(), m.end()):
                taken.append((m.start(), m.end()))
                found.append((m.start(), Mention(m.group(0), emp_id, (emp_id,), "alias")))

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
    out = text
    for m in mentions:
        out = re.sub(rf"\s*\b(from|by|on|with|to)?\s*{_word(m.text)}('s)?", "", out, flags=re.IGNORECASE)
    return out
