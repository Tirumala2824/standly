"""Approval queue (rule 5). Standly proposes; a Tech Lead decides; nothing runs on its own.

Kinds:
  coordinate_sync     suggest a short sync for a circular dependency. Approving records the decision
                      only: no calendar is connected, so the lead books it. The UI says so.
  follow_up_question  a neutral question for one engineer. Once approved it is added to that
                      engineer's *next* call context (bolna_client.build_context).
  relay_eta           tell a waiting teammate the ETA someone promised. Approved -> added to the
                      beneficiary's next call context as a paraphrase, never a verbatim quote.
"""
from __future__ import annotations

import json
import sqlite3
from typing import Any

KINDS = ("coordinate_sync", "follow_up_question", "relay_eta")
DECISIONS = ("approved", "rejected")


def propose(
    conn: sqlite3.Connection,
    kind: str,
    description: str,
    *,
    insight_id: str | None = None,
    promise_id: int | None = None,
    target_employee_id: int | None = None,
    payload: dict[str, Any] | None = None,
    created_date: str | None = None,
) -> int | None:
    """Idempotent: one proposal per (kind, insight/promise, target)."""
    if kind not in KINDS:
        raise ValueError(f"kind must be one of {KINDS}")
    row = conn.execute(
        """INSERT INTO actions (insight_id, promise_id, kind, description, target_employee_id, payload, created_date)
           VALUES (?, ?, ?, ?, ?, ?, ?)
           ON CONFLICT (kind, COALESCE(insight_id, ''), COALESCE(promise_id, -1), COALESCE(target_employee_id, -1))
           DO NOTHING
           RETURNING id""",
        (insight_id, promise_id, kind, description, target_employee_id, json.dumps(payload or {}), created_date),
    ).fetchone()
    if row is not None:
        return int(row["id"])
    existing = conn.execute(
        """SELECT id FROM actions
           WHERE kind = ? AND COALESCE(insight_id, '') = COALESCE(?, '')
             AND COALESCE(promise_id, -1) = COALESCE(?, -1)
             AND COALESCE(target_employee_id, -1) = COALESCE(?, -1)""",
        (kind, insight_id, promise_id, target_employee_id),
    ).fetchone()
    return int(existing["id"]) if existing is not None else None


def decide(
    conn: sqlite3.Connection,
    action_id: int,
    decision: str,
    actor: str,
    note: str | None = None,
    *,
    commit: bool = True,
) -> dict[str, Any]:
    if decision not in DECISIONS:
        raise ValueError(f"decision must be one of {DECISIONS}")
    row = conn.execute("SELECT state FROM actions WHERE id = ?", (action_id,)).fetchone()
    if row is None:
        raise LookupError("action not found")
    if row["state"] != "proposed":
        raise ValueError(f"action is already {row['state']}")
    conn.execute(
        "UPDATE actions SET state = ?, decided_by = ?, decided_at = datetime('now'), decision_note = ? WHERE id = ?",
        (decision, actor, note, action_id),
    )
    conn.execute(
        "INSERT INTO audit_log (actor, action, target_type, target_id, detail) VALUES (?, ?, 'action', ?, ?)",
        (actor, f"action_{decision}", str(action_id), note),
    )
    if commit:
        conn.commit()
    return get(conn, action_id)


def _row(r: sqlite3.Row) -> dict[str, Any]:
    d = dict(r)
    d["payload"] = json.loads(d["payload"] or "{}")
    d["executes"] = {
        "coordinate_sync": "Records your approval only. No calendar is connected; book the sync yourself.",
        "follow_up_question": "Adds this question to the engineer's next Standly call.",
        "relay_eta": "Adds a short paraphrase of the ETA to the waiting engineer's next Standly call.",
    }[d["kind"]]
    return d


def get(conn: sqlite3.Connection, action_id: int) -> dict[str, Any]:
    r = conn.execute(
        """SELECT a.*, e.name AS target_name FROM actions a LEFT JOIN employees e ON e.id = a.target_employee_id
           WHERE a.id = ?""",
        (action_id,),
    ).fetchone()
    if r is None:
        raise LookupError("action not found")
    return _row(r)


def list_actions(conn: sqlite3.Connection, state: str | None = None) -> list[dict[str, Any]]:
    sql = "SELECT a.*, e.name AS target_name FROM actions a LEFT JOIN employees e ON e.id = a.target_employee_id"
    params: tuple[Any, ...] = ()
    if state:
        sql += " WHERE a.state = ?"
        params = (state,)
    sql += " ORDER BY CASE a.state WHEN 'proposed' THEN 0 ELSE 1 END, a.id DESC"
    return [_row(r) for r in conn.execute(sql, params).fetchall()]


def pending_for_call(conn: sqlite3.Connection, employee_id: int) -> list[dict[str, Any]]:
    """Approved, not-yet-delivered items that belong in this engineer's next call."""
    rows = conn.execute(
        "SELECT * FROM actions WHERE target_employee_id = ? AND state = 'approved' AND kind IN ('follow_up_question', 'relay_eta') "
        "ORDER BY id",
        (employee_id,),
    ).fetchall()
    return [_row(r) for r in rows]


def mark_delivered(conn: sqlite3.Connection, action_ids: list[int], call_id: int) -> None:
    for aid in action_ids:
        conn.execute("UPDATE actions SET state = 'delivered', delivered_call_id = ? WHERE id = ? AND state = 'approved'",
                     (call_id, aid))
