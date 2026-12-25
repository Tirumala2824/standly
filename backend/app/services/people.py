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
from collections.abc import Iterable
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


def _compile_alternation(terms: Iterable[str]) -> re.Pattern[str] | None:
    ordered = sorted(set(terms), key=len, reverse=True)
    if not ordered:
        return None
    joined = "|".join(re.escape(t) for t in ordered)
    return re.compile(rf"(?<![\w-])(?:{joined})(?![\w-])", re.IGNORECASE)


def load_aliases(conn: sqlite3.Connection | None) -> list[tuple[str, int, int | None]]:
    if conn is None:
        return []
    try:
        rows = conn.execute("SELECT alias, employee_id, speaker_id FROM person_aliases").fetchall()
    except sqlite3.OperationalError:  # older schema without the glossary table
        return []
    return [(r["alias"], int(r["employee_id"]), r["speaker_id"]) for r in rows]


class PersonMatcher:
    """Compiled person-mention matcher reusable across many texts for a fixed roster and alias snapshot."""

    def __init__(
        self,
        names: dict[int, str],
        aliases: list[tuple[str, int, int | None]] | None = None,
    ) -> None:
        full_names: dict[str, list[int]] = {}
        by_first_lists: dict[str, list[int]] = {}
        for emp_id, name in names.items():
            parts = name.split()
            if not parts:
                continue
            if len(parts) >= 2:
                full_names.setdefault(name.lower(), []).append(emp_id)
            first = parts[0].lower()
            if len(first) >= 2:
                by_first_lists.setdefault(first, []).append(emp_id)

        self._full_names: dict[str, list[int]] = full_names
        self._full_name_re: re.Pattern[str] | None = _compile_alternation(full_names)

        speaker_aliases: dict[int, dict[str, list[int]]] = {}
        global_aliases: dict[str, list[int]] = {}
        for alias, emp_id, alias_speaker in aliases or []:
            if not alias or emp_id not in names:
                continue
            key = alias.lower()
            if alias_speaker is not None:
                speaker_aliases.setdefault(alias_speaker, {}).setdefault(key, []).append(emp_id)
            else:
                global_aliases.setdefault(key, []).append(emp_id)

        self._speaker_alias_res: dict[int, tuple[re.Pattern[str], dict[str, list[int]]]] = {}
        for spk_id, mapping in speaker_aliases.items():
            pat = _compile_alternation(mapping)
            if pat is not None:
                self._speaker_alias_res[spk_id] = (pat, mapping)

        self._global_aliases: dict[str, list[int]] = global_aliases
        self._global_alias_re: re.Pattern[str] | None = _compile_alternation(global_aliases)

        self._by_first: dict[str, tuple[int, ...]] = {
            first: tuple(sorted(ids)) for first, ids in by_first_lists.items()
        }
        self._first_name_re: re.Pattern[str] | None = _compile_alternation(self._by_first)

    def resolve(self, text: str, speaker_id: int | None = None) -> list[Mention]:
        """Every teammate mention in `text`, resolved or flagged ambiguous. Order of appearance."""
        if not text:
            return []
        taken: list[tuple[int, int]] = []       # spans already explained by a longer match
        found: list[tuple[int, Mention]] = []

        def free(start: int, end: int) -> bool:
            return all(end <= s or start >= e for s, e in taken)

        def scan_mapped(
            pattern: re.Pattern[str] | None,
            mapping: dict[str, list[int]],
            method: str,
        ) -> None:
            if pattern is None:
                return
            for m in pattern.finditer(text):
                emp_id = next((i for i in mapping[m.group(0).lower()] if i != speaker_id), None)
                if emp_id is not None and free(m.start(), m.end()):
                    taken.append((m.start(), m.end()))
                    found.append((m.start(), Mention(m.group(0), emp_id, (emp_id,), method)))

        # 1. Full names, longest first so "Priya Nair" wins over "Priya".
        scan_mapped(self._full_name_re, self._full_names, "full_name")

        # 2. Glossary aliases (speaker-specific aliases beat global ones).
        if speaker_id is not None and speaker_id in self._speaker_alias_res:
            spk_pat, spk_map = self._speaker_alias_res[speaker_id]
            scan_mapped(spk_pat, spk_map, "alias")
        scan_mapped(self._global_alias_re, self._global_aliases, "alias")

        # 3/4. First names.
        if self._first_name_re is not None:
            for m in self._first_name_re.finditer(text):
                if not free(m.start(), m.end()):
                    continue
                ids = [i for i in self._by_first[m.group(0).lower()] if i != speaker_id]
                if not ids:
                    continue
                taken.append((m.start(), m.end()))
                if len(ids) == 1:
                    found.append((m.start(), Mention(m.group(0), ids[0], (ids[0],), "first_name")))
                else:
                    found.append((m.start(), Mention(m.group(0), None, tuple(ids), "ambiguous")))

        found.sort(key=lambda x: x[0])
        return [m for _, m in found]


def resolve(
    text: str,
    names: dict[int, str],
    speaker_id: int | None = None,
    aliases: list[tuple[str, int, int | None]] | None = None,
) -> list[Mention]:
    """Every teammate mention in `text`, resolved or flagged ambiguous. Order of appearance."""
    if not text:
        return []
    return PersonMatcher(names, aliases).resolve(text, speaker_id)


def strip_mentions(text: str, mentions: list[Mention]) -> str:
    """Remove the names (and a leading from/by/on/with) so the remainder reads as the subject."""
    out = text
    for m in mentions:
        out = re.sub(rf"\s*\b(from|by|on|with|to)?\s*{_word(m.text)}('s)?", "", out, flags=re.IGNORECASE)
    return out
