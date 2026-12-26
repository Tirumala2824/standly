"""Live Standup Broker, first slice (MVP plan M1 + M2): asks, promises, relays.

1. Open asks. When Priya's latest blocker names Rahul ("waiting for the backend API documentation from
   Rahul Mehta"), Rahul has an open ask. Only dependencies stated in a *blocking* context count (rule 2),
   and only the short subject is shared, never Priya's verbatim quote.
2. The ask goes into Rahul's next call context, so the agent can ask him for an ETA.
3. Promise. If Rahul answers "I can share the backend API documentation with Priya by 3 PM", a promise
   is recorded: owner Rahul, beneficiary Priya, subject, due 15:00, evidence = that update.
4. Relay. A relay of that ETA to Priya is *proposed* for Tech Lead approval; once approved it is added to
   Priya's next call. Nothing is sent anywhere automatically (rule 5).

Promises describe coordination between people. They are never aggregated into per-person scores.
"""
from __future__ import annotations

import json
import re
import sqlite3
from datetime import date, datetime, timedelta
from typing import Any

from ..schemas import ExtractedUpdate
from . import actions, dependencies, people
from .extraction import HANDOFF, sentences
from .text import overlap, tokens

PROMISE = re.compile(
    r"\b(i'?ll|i will|i can(?!'?t|not)|i'?m going to|i am going to|will)\b", re.IGNORECASE
)
DUE = re.compile(
    r"\bby\s+(?P<when>\d{1,2}(?::\d{2})?\s*(?:am|pm|a\.m\.|p\.m\.)|noon|eod|end of (?:the )?day|tonight|today|tomorrow|\d{4}-\d{2}-\d{2})",
    re.IGNORECASE,
)


def _parse_due(when: str, base: str) -> tuple[str | None, str | None]:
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


def _updates_as_of(conn: sqlite3.Connection, as_of: str) -> list[dict[str, Any]]:
    out = []
    for r in conn.execute("SELECT * FROM updates WHERE update_date <= ? ORDER BY update_date, id", (as_of,)):
        d = dict(r)
        d["blockers"] = json.loads(d["blockers"])
        d["dependencies"] = json.loads(d["dependencies"])
        out.append(d)
    return out


def names(conn: sqlite3.Connection) -> dict[int, str]:
    return {int(r["id"]): r["name"] for r in conn.execute("SELECT id, name FROM employees")}


def open_asks(conn: sqlite3.Connection, employee_id: int, as_of: str) -> list[dict[str, Any]]:
    """Teammates whose latest blocker (inside the dependency window) is waiting on `employee_id`."""
    roster = names(conn)
    resolved, _ = dependencies.edges(_updates_as_of(conn, as_of), roster, as_of,
                                     aliases=people.load_aliases(conn))
    asks = []
    for (waiting, waited_on), evidence in resolved.items():
        if waited_on != employee_id:
            continue
        ev = evidence[0]
        asks.append({
            "from_id": waiting,
            "from_name": roster[waiting],
            "subject": ev["subject"] or "their input",
            "since": ev["update_date"],
            "update_id": ev["update_id"],
        })
    return sorted(asks, key=lambda a: (a["since"], a["from_name"]))


def record_promises(
    conn: sqlite3.Connection,
    employee_id: int,
    update_id: int,
    ext: ExtractedUpdate,
    update_date: str,
) -> list[int]:
    """Find "I'll send X to Y by <time>" statements and store them as promises with evidence."""
    text = " ".join(t for t in (ext.today_plan, ext.yesterday_update, ext.notes) if t)
    candidates = [s for s in sentences(text) if PROMISE.search(s) and HANDOFF.search(s) and DUE.search(s)]
    if not candidates:
        return []
    roster = names(conn)
    asks = open_asks(conn, employee_id, update_date)
    aliases = people.load_aliases(conn)
    matcher = people.PersonMatcher(roster, aliases)
    created: list[int] = []
    for sentence in candidates:
        mentioned = {m.employee_id for m in matcher.resolve(sentence, employee_id) if not m.ambiguous}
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
            subject = re.sub(r"^.*?\b(share|send|give|deliver|provide|hand over|publish)\s+(the\s+)?", "", sentence, flags=re.IGNORECASE)
            subject = DUE.split(people.strip_mentions(subject, matcher.resolve(subject, employee_id)))[0]
            subject = subject.strip(" .,")
        else:
            continue
        due_date, due_time = _parse_due(DUE.search(sentence).group("when"), update_date)  # type: ignore[union-attr]
        exists = conn.execute(
            "SELECT id FROM promises WHERE owner_id = ? AND beneficiary_id = ? AND subject = ? AND source_update_id = ?",
            (employee_id, beneficiary, subject, update_id),
        ).fetchone()
        if exists:
            continue
        cur = conn.execute(
            """INSERT INTO promises (owner_id, beneficiary_id, subject, due_date, due_time, source_update_id, quote,
                                     created_date, updated_at)
               VALUES (?, ?, ?, ?, ?, ?, ?, ?, datetime('now'))""",
            (employee_id, beneficiary, subject, due_date, due_time, update_id, sentence, update_date),
        )
        assert cur.lastrowid is not None
        pid = int(cur.lastrowid)
        created.append(pid)
        when = f"{due_time} on {due_date}" if due_time else f"{due_date}"
        message = f"{roster[employee_id]} expects to share the {subject} with you by {when}."
        actions.propose(
            conn, "relay_eta",
            f"Tell {roster[beneficiary]}: {message}",
            promise_id=pid, target_employee_id=beneficiary,
            payload={"message": message, "owner": roster[employee_id], "subject": subject},
            created_date=update_date,
        )
    return created


def _effective(p: dict[str, Any], now: datetime) -> str:
    if p["state"] != "open" or not p["due_date"]:
        return p["state"]
    due = f"{p['due_date']}T{p['due_time'] or '23:59'}"
    return "past_due" if due < now.strftime("%Y-%m-%dT%H:%M") else "open"


def list_promises(conn: sqlite3.Connection, as_of: str, now: datetime) -> list[dict[str, Any]]:
    rows = conn.execute(
        """SELECT p.*, o.name AS owner_name, b.name AS beneficiary_name, u.update_date AS source_date,
                  u.call_id AS source_call_id
           FROM promises p JOIN employees o ON o.id = p.owner_id JOIN employees b ON b.id = p.beneficiary_id
           LEFT JOIN updates u ON u.id = p.source_update_id
           WHERE p.created_date IS NULL OR p.created_date <= ?
           ORDER BY p.id DESC""",
        (as_of,),
    ).fetchall()
    out = []
    for r in rows:
        d = dict(r)
        d["effective_state"] = _effective(d, now)
        d["evidence"] = [{"update_id": d["source_update_id"], "employee": d["owner_name"],
                          "update_date": d["source_date"], "quote": d["quote"]}]
        out.append(d)
    return out


def set_promise_state(
    conn: sqlite3.Connection,
    promise_id: int,
    state: str,
    actor: str,
    *,
    allowed_employee_ids: set[int] | None = None,
) -> bool:
    if state not in ("open", "delivered", "cancelled"):
        raise ValueError("state must be open, delivered or cancelled")
    row = conn.execute("SELECT owner_id, beneficiary_id FROM promises WHERE id = ?", (promise_id,)).fetchone()
    if row is None:
        return False
    if allowed_employee_ids is not None and (
        int(row["owner_id"]) not in allowed_employee_ids
        and int(row["beneficiary_id"]) not in allowed_employee_ids
    ):
        return False
    cur = conn.execute("UPDATE promises SET state = ?, updated_at = datetime('now') WHERE id = ?", (state, promise_id))
    if cur.rowcount:
        conn.execute("INSERT INTO audit_log (actor, action, target_type, target_id, detail) VALUES (?, ?, 'promise', ?, NULL)",
                     (actor, f"promise_{state}", str(promise_id)))
    conn.commit()
    return bool(cur.rowcount)


def call_context_additions(conn: sqlite3.Connection, employee_id: int, as_of: str) -> dict[str, Any]:
    """What the broker adds to an engineer's next call. Paraphrased subjects only, no quotes."""
    asks = open_asks(conn, employee_id, as_of)
    pending = actions.pending_for_call(conn, employee_id)
    own_promises = conn.execute(
        """SELECT p.subject, p.due_date, p.due_time, b.name AS beneficiary FROM promises p
           JOIN employees b ON b.id = p.beneficiary_id WHERE p.owner_id = ? AND p.state = 'open'""",
        (employee_id,),
    ).fetchall()
    return {
        "teammates_waiting_on_you": [
            {"name": a["from_name"], "waiting_for": a["subject"], "since": a["since"]} for a in asks
        ],
        "approved_follow_up_questions": [a["payload"].get("question") or a["description"]
                                          for a in pending if a["kind"] == "follow_up_question"],
        "updates_for_you": [a["payload"].get("message") for a in pending if a["kind"] == "relay_eta"],
        "your_open_promises": [
            {"to": p["beneficiary"], "subject": p["subject"], "due": f"{p['due_date']} {p['due_time'] or ''}".strip()}
            for p in own_promises
        ],
        "_action_ids": [a["id"] for a in pending],
    }
