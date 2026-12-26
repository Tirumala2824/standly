"""Live Standup ETA Broker (MVP M1 + M2): promise extraction & relay proposals.

Nothing is sent automatically; relays are proposed for human approval (CLAUDE.md rule 5).
"""
from __future__ import annotations

import re
from datetime import date, timedelta
from typing import Any

from ..schemas import ExtractedUpdate
from . import dependencies, people
from .extraction import HANDOFF, sentences
from .text import overlap, tokens

PROMISE = re.compile(r"\b(i'?ll|i will|i can(?!'?t|not)|i'?m going to|i am going to|will)\b", re.IGNORECASE)
DUE = re.compile(
    r"\bby\s+(?P<when>\d{1,2}(?::\d{2})?\s*(?:am|pm|a\.m\.|p\.m\.)|noon|eod|end of (?:the )?day|tonight|today|tomorrow|\d{4}-\d{2}-\d{2})",
    re.IGNORECASE,
)


def parse_due(when: str, base: str) -> tuple[str | None, str | None]:
    w = when.strip().lower().replace(".", "")
    day = date.fromisoformat(base)
    if re.fullmatch(r"\d{4}-\d{2}-\d{2}", w):
        return w, None
    if w == "tomorrow":
        return (day + timedelta(days=1)).isoformat(), None
    if w in ("today", "tonight", "eod", "end of day", "end of the day"):
        return day.isoformat(), None
    if w == "noon":
        return day.isoformat(), "12:00"
    m = re.fullmatch(r"(\d{1,2})(?::(\d{2}))?\s*(am|pm)", w)
    if m:
        hour = int(m.group(1)) % 12 + (12 if m.group(3) == "pm" else 0)
        return day.isoformat(), f"{hour:02d}:{int(m.group(2) or 0):02d}"
    return None, None


def open_asks(
    updates: list[dict[str, Any]],
    roster: dict[int, str],
    employee_id: int,
    as_of: str,
    aliases: list[tuple[str, int, int | None]] | None = None,
) -> list[dict[str, Any]]:
    resolved, _ = dependencies.edges(updates, roster, as_of, aliases=aliases)
    asks = []
    for (waiting, waited_on), evidence in resolved.items():
        if waited_on != employee_id:
            continue
        ev = evidence[0]
        asks.append(
            {
                "from_id": waiting,
                "from_name": roster[waiting],
                "subject": ev["subject"] or "their input",
                "since": ev["update_date"],
                "update_id": ev["update_id"],
            }
        )
    return sorted(asks, key=lambda a: (a["since"], a["from_name"]))


def extract_promises(
    employee_id: int,
    ext: ExtractedUpdate,
    update_date: str,
    roster: dict[int, str],
    updates: list[dict[str, Any]] | None = None,
    aliases: list[tuple[str, int, int | None]] | None = None,
    precomputed_asks: list[dict[str, Any]] | None = None,
) -> list[dict[str, Any]]:
    """Find 'I'll send X to Y by <time>' statements and propose ETA relays for human approval."""
    text = " ".join(t for t in (ext.today_plan, ext.yesterday_update, ext.notes) if t)
    candidates = [s for s in sentences(text) if PROMISE.search(s) and HANDOFF.search(s) and DUE.search(s)]
    if not candidates:
        return []
    asks = (
        precomputed_asks
        if precomputed_asks is not None
        else open_asks(updates or [], roster, employee_id, update_date, aliases)
    )
    out: list[dict[str, Any]] = []
    for sentence in candidates:
        mentioned = {m.employee_id for m in people.resolve(sentence, roster, employee_id, aliases) if not m.ambiguous}
        s_toks = tokens(sentence)
        best = None
        for ask in asks:
            score = overlap(s_toks, tokens(ask["subject"])) + (1.0 if ask["from_id"] in mentioned else 0.0)
            if score >= 0.5 and (best is None or score > best[0]):
                best = (score, ask)
        if best is not None:
            beneficiary, subject = best[1]["from_id"], best[1]["subject"]
        elif len(mentioned) == 1:
            beneficiary = next(iter(mentioned))
            subject = re.sub(
                r"^.*?\b(share|send|give|deliver|provide|hand over|publish)\s+(the\s+)?", "", sentence, flags=re.IGNORECASE
            )
            subject = DUE.split(people.strip_mentions(subject, people.resolve(subject, roster, employee_id, aliases)))[0]
            subject = subject.strip(" .,")
        else:
            continue
        due_match = DUE.search(sentence)
        if not due_match or beneficiary is None:
            continue
        due_date, due_time = parse_due(due_match.group("when"), update_date)
        when = f"{due_time} on {due_date}" if due_time else f"{due_date}"
        owner_name = roster.get(employee_id, ext.employee_name)
        beneficiary_name = roster.get(beneficiary, f"Employee {beneficiary}")
        message = f"{owner_name} expects to share the {subject} with you by {when}."
        out.append(
            {
                "owner_id": employee_id,
                "owner_name": owner_name,
                "beneficiary_id": beneficiary,
                "beneficiary_name": beneficiary_name,
                "subject": subject,
                "due_date": due_date,
                "due_time": due_time,
                "quote": sentence,
                "proposed_relay": {
                    "kind": "relay_eta",
                    "description": f"Tell {beneficiary_name}: {message}",
                    "target_employee_id": beneficiary,
                    "requires_approval": True,
                    "message": message,
                },
            }
        )
    return out
