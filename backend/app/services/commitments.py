"""Commitment memory (PRD 5.1, FR-05).

Commitments are stored separately from updates. Reported completion is stored as
`reported_done` and only becomes trusted after `verify()` is called by a human.

Per-commitment matching. A follow-up is split into clauses ("I finished the login page, but the
payment API is still blocked on keys" -> two clauses). Each clause gets its own cue
(completed / not_completed / in_progress / blocked) and is matched to open commitments by topical
overlap. Each commitment moves only on the clause that best matches it, so one completion
statement can never close unrelated work.

Ambiguity is never resolved silently:
  * a clause that matches two commitments equally well moves neither;
  * an unmatched follow-up with several open commitments moves nothing;
  * both leave a review note on the update.
With exactly one open commitment the agent asked about it by name, so a bare "yes, done" or
"not yet" applies to it; a completion that names *different* work does not.
"""
from __future__ import annotations

import re
import sqlite3
from collections.abc import Sequence
from dataclasses import dataclass, field
from typing import Any

from ..schemas import ExtractedUpdate
from .extraction import COMPLETE, NOT_DONE, PARTIAL, is_blocker, sentences
from .text import overlap, tokens

UNRESOLVED = ("open", "in_progress")
DUPLICATE_THRESHOLD = 0.6
MATCH_THRESHOLD = 0.5
# Verbs of progress carry no topic ("finished the login page" is about the login page).
MATCH_NOISE = frozenset(
    ["finish", "finished", "finishing", "complete", "completed", "completing", "done", "build", "built", "building", "write", "wrote", "writing", "written", "fix", "fixed", "fixing", "ship", "shipped", "make", "made", "start", "started", "continue", "continued", "continuing", "progress", "implement", "implemented", "implementing", "work", "worked", "also", "then", "still", "able"]
)
CLAUSE_SPLIT = re.compile(r"\s*(?:,\s*(?:but|and|while|whereas|however)?\s*|\s+but\s+|\s+and\s+|\s+while\s+|\s+whereas\s+|\s+however,?\s+)", re.IGNORECASE)
# When two clauses touch one commitment, the safer reading wins (a false "done" is the harmful error).
PRECEDENCE = {"blocked": 0, "not_completed": 1, "in_progress": 2, "completed": 3}


def match_tokens(text: str) -> frozenset[str]:
    return frozenset(t for t in tokens(text) if t not in MATCH_NOISE)


def _cue(clause: str) -> str | None:
    if NOT_DONE.search(clause):
        return "not_completed"
    if is_blocker(clause):
        return "blocked"
    if PARTIAL.search(clause):
        return "in_progress"
    if COMPLETE.search(clause):
        return "completed"
    return None


@dataclass
class Clause:
    text: str
    cue: str | None
    toks: frozenset[str]
    blocker: str | None = None      # the full blocker sentence this clause came from


@dataclass
class FollowupResult:
    changed: list[dict[str, Any]] = field(default_factory=list)
    ambiguous: bool = False
    notes: list[str] = field(default_factory=list)


def _clauses(ext: ExtractedUpdate) -> list[Clause]:
    out: list[Clause] = []
    default = ext.previous_commitment_status if ext.previous_commitment_status != "unknown" else None

    def add(text: str, default_cue: str | None, blocker: str | None = None) -> None:
        for sentence in sentences(text):
            inherited = default_cue
            for part in CLAUSE_SPLIT.split(sentence):
                part = part.strip(" .")
                if not part:
                    continue
                cue = _cue(part) or inherited
                inherited = cue  # "finished X and Y" -> Y is finished too
                if blocker:
                    out.append(Clause(part, "blocked", match_tokens(part), blocker))
                else:
                    out.append(Clause(part, cue, match_tokens(part), part if cue == "blocked" else None))

    if ext.yesterday_update:
        add(ext.yesterday_update, default)
    for b in ext.blockers:
        add(b, "blocked", blocker=b)
    if ext.today_plan:
        for sentence in sentences(ext.today_plan):
            if PARTIAL.search(sentence) or re.search(r"\b(continue|continuing|keep working)\b", sentence, re.IGNORECASE):
                out.append(Clause(sentence, "in_progress", match_tokens(sentence)))
    return out


def _event(
    conn: sqlite3.Connection,
    commitment_id: int,
    status: str,
    note: str,
    update_id: int | None,
    event_date: str | None = None,
    actor: str = "standly",
) -> None:
    conn.execute(
        "INSERT INTO commitment_events (commitment_id, status, note, source_update_id, event_date, actor) "
        "VALUES (?, ?, ?, ?, ?, ?)",
        (commitment_id, status, note, update_id, event_date, actor),
    )


def create_from_update(
    conn: sqlite3.Connection,
    employee_id: int,
    update_id: int,
    plan: str | None,
    expected_date: str | None,
    update_date: str | None = None,
) -> int | None:
    """Create a commitment from today's plan unless an unresolved one already covers it."""
    if not plan:
        return None
    plan_tokens = tokens(plan)
    existing = conn.execute(
        "SELECT description FROM commitments WHERE employee_id = ? AND status IN ('open', 'in_progress')",
        (employee_id,),
    ).fetchall()
    if any(overlap(plan_tokens, tokens(row["description"])) >= DUPLICATE_THRESHOLD for row in existing):
        return None
    cur = conn.execute(
        "INSERT INTO commitments (employee_id, source_update_id, description, expected_date, status) "
        "VALUES (?, ?, ?, ?, 'open')",
        (employee_id, update_id, plan, expected_date),
    )
    assert cur.lastrowid is not None
    commitment_id = int(cur.lastrowid)
    _event(conn, commitment_id, "open", "created from today's plan", update_id, update_date)
    return commitment_id


def _transition(cue: str, blocker: str | None, current: str) -> tuple[str, int, str | None]:
    if cue == "completed":
        return "reported_done", 1, None
    if cue == "blocked":
        return "in_progress", 0, blocker
    if cue == "in_progress":
        return "in_progress", 0, blocker
    if cue == "not_completed":
        return ("in_progress" if blocker else "open"), 0, blocker
    return current, 0, blocker


def plan_followup(rows: list[sqlite3.Row], ext: ExtractedUpdate) -> FollowupResult:
    """Pure matching step: which commitment moves to what, and why. No writes."""
    result = FollowupResult()
    if not rows:
        return result
    clauses = [c for c in _clauses(ext) if c.cue]
    commit_toks = {int(r["id"]): match_tokens(r["description"]) for r in rows}
    best: dict[int, tuple[float, Clause]] = {}

    for clause in clauses:
        if not clause.toks:
            continue
        scores = {cid: overlap(clause.toks, ct) for cid, ct in commit_toks.items()}
        top = max(scores.values())
        if top < MATCH_THRESHOLD:
            continue
        winners = [cid for cid, s in scores.items() if s >= top - 1e-9]
        if len(winners) > 1:
            result.ambiguous = True
            result.notes.append(f"“{clause.text}” matches {len(winners)} open commitments equally; none changed.")
            continue
        cid = winners[0]
        prev = best.get(cid)
        if prev is None or PRECEDENCE[clause.cue] < PRECEDENCE[prev[1].cue]:  # type: ignore[index]
            best[cid] = (top, clause)

    if best:
        for row in rows:
            hit = best.get(int(row["id"]))
            if hit:
                result.changed.append({"row": row, "cue": hit[1].cue, "clause": hit[1].text, "blocker": hit[1].blocker})
        return result

    # Nothing matched by topic.
    status = ext.previous_commitment_status
    topical = any(c.toks for c in clauses if c.cue == "completed")
    first_blocker = ext.blockers[0] if ext.blockers else None
    if len(rows) == 1 and status != "unknown" and not (status == "completed" and topical):
        result.changed.append({"row": rows[0], "cue": status, "clause": "answer to the direct follow-up question",
                               "blocker": first_blocker})
    elif len(rows) == 1 and status == "unknown" and first_blocker:
        result.changed.append({"row": rows[0], "cue": "blocked", "clause": first_blocker, "blocker": first_blocker})
    elif status != "unknown" or ext.blockers:
        result.ambiguous = True
        result.notes.append(
            f"Follow-up reported '{status}' but did not name a specific open commitment; "
            "commitments left unchanged for review."
        )
    return result


def apply_followup(
    conn: sqlite3.Connection,
    employee_id: int,
    update_id: int,
    ext: ExtractedUpdate,
    update_date: str,
) -> FollowupResult:
    """Move the earlier unresolved commitments this update is about."""
    rows = conn.execute(
        """
        SELECT c.id, c.status, c.description, c.blocker FROM commitments c
        JOIN updates u ON u.id = c.source_update_id
        WHERE c.employee_id = ? AND c.status IN ('open', 'in_progress') AND u.update_date < ?
        ORDER BY c.id
        """,
        (employee_id, update_date),
    ).fetchall()
    result = plan_followup(rows, ext)
    labels = {"completed": "reported done", "blocked": "blocked", "in_progress": "in progress",
              "not_completed": "not completed"}
    for change in result.changed:
        row = change["row"]
        new_status, reported, new_blocker = _transition(change["cue"], change["blocker"], row["status"])
        conn.execute(
            "UPDATE commitments SET status = ?, reported_done = ?, blocker = ?, updated_at = datetime('now') WHERE id = ?",
            (new_status, reported, new_blocker, row["id"]),
        )
        event_status = "blocked" if change["cue"] == "blocked" else new_status
        _event(conn, row["id"], event_status, f"{labels.get(change['cue'], change['cue'])}: “{change['clause']}”",
               update_id, update_date)
    return result


def verify(
    conn: sqlite3.Connection,
    commitment_id: int,
    note: str = "verified",
    *,
    verified_by: str = "Tech Lead",
    event_date: str | None = None,
    commit: bool = True,
) -> bool:
    """Lead verification (rule 4). Only a reported-done commitment can be verified."""
    row = conn.execute("SELECT status FROM commitments WHERE id = ?", (commitment_id,)).fetchone()
    if row is None:
        return False
    if row["status"] != "reported_done":
        raise ValueError("only a commitment reported done can be verified")
    conn.execute(
        "UPDATE commitments SET verified = 1, verification_method = 'lead', verified_by = ?, "
        "verified_at = datetime('now'), updated_at = datetime('now') WHERE id = ?",
        (verified_by, commitment_id),
    )
    _event(conn, commitment_id, "verified", note, None, event_date, actor=verified_by)
    if commit:
        conn.commit()
    return True


def correct_status(
    conn: sqlite3.Connection,
    commitment_id: int,
    status: str,
    actor: str,
    note: str | None = None,
    event_date: str | None = None,
    *,
    commit: bool = True,
) -> bool:
    """A lead fixes a wrong match (feedback loop, MVP M4). Stored as an event and a correction label."""
    if status not in ("open", "in_progress", "reported_done"):
        raise ValueError("status must be open, in_progress or reported_done")
    row = conn.execute("SELECT status, source_update_id FROM commitments WHERE id = ?", (commitment_id,)).fetchone()
    if row is None:
        return False
    conn.execute(
        "UPDATE commitments SET status = ?, reported_done = ?, verified = CASE WHEN ? = 'reported_done' THEN verified ELSE 0 END, "
        "updated_at = datetime('now') WHERE id = ?",
        (status, int(status == "reported_done"), status, commitment_id),
    )
    _event(conn, commitment_id, status, f"corrected by {actor}" + (f": {note}" if note else ""), None, event_date, actor)
    if row["source_update_id"] is not None:
        conn.execute(
            "INSERT INTO corrections (update_id, field, old_value, new_value, corrected_by) VALUES (?, ?, ?, ?, ?)",
            (row["source_update_id"], f"commitment:{commitment_id}:status", row["status"], status, actor),
        )
    if commit:
        conn.commit()
    return True


SQLITE_IN_CHUNK_SIZE = 500


def events(conn: sqlite3.Connection, commitment_id: int) -> list[dict[str, Any]]:
    rows = conn.execute(
        """SELECT ce.*, COALESCE(ce.event_date, u.update_date) AS day FROM commitment_events ce
           LEFT JOIN updates u ON u.id = ce.source_update_id
           WHERE ce.commitment_id = ? ORDER BY ce.id""",
        (commitment_id,),
    ).fetchall()
    return [dict(r) for r in rows]


def events_for_commitments(
    conn: sqlite3.Connection,
    commitment_ids: Sequence[int],
) -> dict[int, list[dict[str, Any]]]:
    """Batch-load commitment events for multiple commitment IDs, ordered by ce.id per commitment."""
    unique_ids = list(dict.fromkeys(int(cid) for cid in commitment_ids))
    if not unique_ids:
        return {}
    by_id: dict[int, list[dict[str, Any]]] = {cid: [] for cid in unique_ids}
    for start in range(0, len(unique_ids), SQLITE_IN_CHUNK_SIZE):
        chunk = unique_ids[start : start + SQLITE_IN_CHUNK_SIZE]
        placeholders = ",".join("?" for _ in chunk)
        rows = conn.execute(
            f"""SELECT ce.*, COALESCE(ce.event_date, u.update_date) AS day
                FROM commitment_events ce
                LEFT JOIN updates u ON u.id = ce.source_update_id
                WHERE ce.commitment_id IN ({placeholders})
                ORDER BY ce.commitment_id, ce.id""",
            chunk,
        ).fetchall()
        for r in rows:
            by_id[int(r["commitment_id"])].append(dict(r))
    return by_id


QUOTED = re.compile(r"“(.+)”")


def _history_as_of(conn: sqlite3.Connection, ids: list[int], as_of: str) -> dict[int, dict[str, Any]]:
    """For commitments that changed after `as_of`, replay Standly's update-driven events up to that day.

    Human decisions are not replayed: a lead's verification or status correction is shown on every
    date, so verifying from yesterday's view does not appear to vanish.
    """
    if not ids:
        return {}
    by_id: dict[int, list[sqlite3.Row]] = {}
    for start in range(0, len(ids), SQLITE_IN_CHUNK_SIZE):
        chunk = ids[start : start + SQLITE_IN_CHUNK_SIZE]
        placeholders = ",".join("?" for _ in chunk)
        rows = conn.execute(
            f"""SELECT ce.commitment_id, ce.status, ce.note, ce.actor,
                       COALESCE(ce.event_date, u.update_date, date(ce.created_at)) AS day
                FROM commitment_events ce LEFT JOIN updates u ON u.id = ce.source_update_id
                WHERE ce.commitment_id IN ({placeholders}) ORDER BY ce.commitment_id, ce.id""",
            chunk,
        ).fetchall()
        for r in rows:
            by_id.setdefault(int(r["commitment_id"]), []).append(r)
    out: dict[int, dict[str, Any]] = {}
    for cid, evs in by_id.items():
        derived = [e for e in evs if e["actor"] == "standly"]
        if any(e["actor"] != "standly" and e["status"] != "verified" for e in evs):
            continue  # a lead corrected the status: the stored row is authoritative
        if all((e["day"] or "") <= as_of for e in derived):
            continue  # nothing after as_of: the stored row is already the state on that day
        state: dict[str, Any] = {"status": "open", "reported_done": 0, "blocker": None}
        for e in derived:
            if (e["day"] or "") > as_of:
                break
            if e["status"] == "blocked":
                quoted = QUOTED.search(e["note"] or "")
                state.update(status="in_progress", reported_done=0, blocker=quoted.group(1) if quoted else None)
            elif e["status"] in ("open", "in_progress", "reported_done"):
                state.update(status=e["status"], reported_done=int(e["status"] == "reported_done"))
                if e["status"] != "in_progress":
                    state["blocker"] = None
        out[cid] = state
    return out


def list_commitments(conn: sqlite3.Connection, as_of: str, employee_id: int | None = None) -> list[dict[str, Any]]:
    """Commitments with an effective status. Past-due unresolved items are reported as 'delayed'."""
    sql = """
        SELECT c.*, e.name AS employee_name, u.update_date AS source_date
        FROM commitments c
        JOIN employees e ON e.id = c.employee_id
        LEFT JOIN updates u ON u.id = c.source_update_id
    """
    # A commitment made after `as_of` did not exist yet on that day.
    sql += " WHERE (u.update_date IS NULL OR u.update_date <= ?)"
    params: tuple[Any, ...] = (as_of,)
    if employee_id is not None:
        sql += " AND c.employee_id = ?"
        params += (employee_id,)
    sql += " ORDER BY c.employee_id, c.id"

    rows = conn.execute(sql, params).fetchall()
    history = _history_as_of(conn, [int(r["id"]) for r in rows], as_of)

    out: list[dict[str, Any]] = []
    for row in rows:
        item = dict(row)
        replay = history.get(int(row["id"]))
        if replay is not None:  # later events exist: show the state as it was on `as_of`
            item.update(replay)
            if item["status"] != "reported_done":
                item["verified"] = 0  # cannot be verified before it was reported done
        item["reported_done"] = bool(item["reported_done"])
        item["verified"] = bool(item["verified"])
        effective = item["status"]
        if effective in UNRESOLVED and item["expected_date"] and item["expected_date"] < as_of:
            effective = "delayed"
        item["effective_status"] = effective
        item["verification_label"] = (
            "Lead verified" if item["verified"] else ("Reported done · not verified" if item["reported_done"] else None)
        )
        out.append(item)
    return out
