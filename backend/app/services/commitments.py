"""Commitment memory (PRD 5.1, FR-05).

Commitments are stored separately from updates. Reported completion is stored as
`reported_done` and only becomes trusted after `verify()` is called by a human or an
independent check.

A follow-up moves only the commitment(s) it is about (see `_targets`). Matching is lexical for
now; an LLM matcher can replace `_targets` later without changing callers.
"""
from __future__ import annotations

import sqlite3
from typing import Any

from .text import overlap, tokens

UNRESOLVED = ("open", "in_progress")
DUPLICATE_THRESHOLD = 0.6
MATCH_THRESHOLD = 0.5


def _event(conn: sqlite3.Connection, commitment_id: int, status: str, note: str, update_id: int | None) -> None:
    conn.execute(
        "INSERT INTO commitment_events (commitment_id, status, note, source_update_id) VALUES (?, ?, ?, ?)",
        (commitment_id, status, note, update_id),
    )


def create_from_update(
    conn: sqlite3.Connection,
    employee_id: int,
    update_id: int,
    plan: str | None,
    expected_date: str | None,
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
    commitment_id = int(cur.lastrowid)
    _event(conn, commitment_id, "open", "created from plan", update_id)
    return commitment_id


def _targets(
    rows: list[sqlite3.Row],
    status: str,
    blockers: list[str],
    yesterday: str | None,
    plan: str | None,
) -> tuple[list[sqlite3.Row], bool]:
    """Pick the commitments this follow-up is about. Returns (targets, ambiguous).

    One open commitment: the agent asked about it by name, so the answer applies to it.
    Several: commitments whose words appear in what was said move. A completion is matched
    against yesterday's update only, so "done with X, today Y" never closes Y.

    When nothing matches, the policy is asymmetric on purpose. A false "done" is the harmful
    error (rule 4), so an unmatched completion moves nothing and is flagged for review. "Still
    working" or "blocked" closes nothing, so it falls back to every unresolved commitment.
    """
    if len(rows) <= 1:
        return list(rows), False
    said = [yesterday or ""] if status == "completed" else [yesterday or "", *blockers, plan or ""]
    said_tokens = tokens(" ".join(said))
    targets = [r for r in rows if overlap(said_tokens, tokens(r["description"])) >= MATCH_THRESHOLD]
    if targets:
        return targets, False
    if status == "completed":
        return [], True
    return list(rows), False


def apply_followup(
    conn: sqlite3.Connection,
    employee_id: int,
    update_id: int,
    status: str,
    blockers: list[str],
    update_date: str,
    yesterday: str | None = None,
    plan: str | None = None,
) -> bool:
    """Move the earlier unresolved commitments this update is about. Returns True if ambiguous."""
    rows = conn.execute(
        """
        SELECT c.id, c.status, c.description FROM commitments c
        JOIN updates u ON u.id = c.source_update_id
        WHERE c.employee_id = ? AND c.status IN ('open', 'in_progress') AND u.update_date < ?
        ORDER BY c.id
        """,
        (employee_id, update_date),
    ).fetchall()
    targets, ambiguous = _targets(rows, status, blockers, yesterday, plan)
    blocker = blockers[0] if blockers else None

    for row in targets:
        if status == "completed":
            new_status, reported, new_blocker = "reported_done", 1, None
        elif status == "in_progress":
            new_status, reported, new_blocker = "in_progress", 0, blocker
        elif status == "not_completed":
            new_status, reported, new_blocker = ("in_progress" if blocker else "open"), 0, blocker
        else:  # unknown: only escalate to in_progress if a blocker was raised
            new_status = "in_progress" if blocker else row["status"]
            reported, new_blocker = 0, blocker
        conn.execute(
            "UPDATE commitments SET status = ?, reported_done = ?, blocker = ?, updated_at = datetime('now') WHERE id = ?",
            (new_status, reported, new_blocker, row["id"]),
        )
        _event(conn, row["id"], new_status, f"follow-up from update {update_id} (reported: {status})", update_id)
    return ambiguous


def verify(conn: sqlite3.Connection, commitment_id: int, note: str = "verified") -> bool:
    cur = conn.execute("UPDATE commitments SET verified = 1, updated_at = datetime('now') WHERE id = ?", (commitment_id,))
    if cur.rowcount == 0:
        return False
    _event(conn, commitment_id, "verified", note, None)
    conn.commit()
    return True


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

    out: list[dict[str, Any]] = []
    for row in conn.execute(sql, params).fetchall():
        item = dict(row)
        item["reported_done"] = bool(item["reported_done"])
        item["verified"] = bool(item["verified"])
        effective = item["status"]
        if effective in UNRESOLVED and item["expected_date"] and item["expected_date"] < as_of:
            effective = "delayed"
        item["effective_status"] = effective
        out.append(item)
    return out
