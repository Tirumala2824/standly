"""Persisted insights: stable identity + lifecycle (rule 1, rule 5, MVP plan M4).

Identity. An insight's id is a hash of its *subject* (the pair of people in a dependency, the first
update of a blocker cluster, the commitment that slipped), not of its evidence. New evidence on a
later day therefore updates the same insight instead of creating a new one, and reviews stay attached.

Evidence for a given day is always recomputed from the stored updates (so a past day shows the
quotes that were true then); the row keeps first/last seen dates and the union of every cited update.

Lifecycle. The state comes from the append-only review log:
  open -> accepted | deferred | dismissed | resolved | clarification_requested
New evidence after a *dismissed* or *resolved* decision reopens the insight (the blocker came back);
after accepted/deferred it is only flagged, so a lead is not asked twice about the same thing.
"""
from __future__ import annotations

import hashlib
import json
import sqlite3
from typing import Any

STATE_DECISIONS = ("accepted", "deferred", "dismissed", "resolved", "clarification_requested")
REOPEN_ON_NEW_EVIDENCE = ("dismissed", "resolved")


def stable_id(subject_key: str) -> str:
    return hashlib.sha1(subject_key.encode()).hexdigest()[:12]


def _ids(evidence: list[dict[str, Any]]) -> set[int]:
    return {int(e["update_id"]) for e in evidence}


def persist(conn: sqlite3.Connection, computed: list[dict[str, Any]], as_of: str) -> None:
    """Atomically upsert every computed insight without committing; callers own the transaction."""
    for ins in computed:
        detected = ins.get("detected_on") or as_of
        conn.execute(
            """INSERT INTO insights (id, subject_key, kind, title, severity, employees, evidence_ids,
                                     recommended_action, first_seen_date, last_seen_date)
               VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
               ON CONFLICT(id) DO UPDATE SET
                   title = excluded.title,
                   severity = excluded.severity,
                   employees = excluded.employees,
                   evidence_ids = COALESCE(
                       (
                           SELECT json_group_array(val)
                           FROM (
                               SELECT DISTINCT CAST(value AS INTEGER) AS val
                               FROM json_each(insights.evidence_ids)
                               UNION
                               SELECT DISTINCT CAST(value AS INTEGER) AS val
                               FROM json_each(excluded.evidence_ids)
                               ORDER BY val
                           )
                       ),
                       '[]'
                   ),
                   recommended_action = excluded.recommended_action,
                   first_seen_date = MIN(insights.first_seen_date, excluded.first_seen_date),
                   last_seen_date = MAX(insights.last_seen_date, excluded.last_seen_date),
                   updated_at = datetime('now')""",
            (ins["id"], ins["subject_key"], ins["kind"], ins["title"], ins["severity"],
             json.dumps(ins["employees"]), json.dumps(sorted(_ids(ins["evidence"]))),
             ins["recommended_action"], detected, as_of),
        )


def _reviews(conn: sqlite3.Connection, ids: list[str]) -> dict[str, list[sqlite3.Row]]:
    if not ids:
        return {}
    placeholders = ",".join("?" for _ in ids)
    rows = conn.execute(
        f"SELECT * FROM insight_reviews WHERE insight_id IN ({placeholders}) ORDER BY id", ids
    ).fetchall()
    out: dict[str, list[sqlite3.Row]] = {}
    for r in rows:
        out.setdefault(r["insight_id"], []).append(r)
    return out


def _review_dict(r: sqlite3.Row) -> dict[str, Any]:
    return {
        "decision": r["decision"],
        "reason": r["reason"],
        "note": r["note"],
        "edited_summary": r["edited_summary"],
        "reviewer_name": r["reviewer_name"],
        "reviewed_at": r["created_at"],
    }


def attach_lifecycle(conn: sqlite3.Connection, computed: list[dict[str, Any]], as_of: str) -> None:
    """Add state, review, history, first_seen_date and flags to each computed insight (in place)."""
    ids = [i["id"] for i in computed]
    reviews = _reviews(conn, ids)
    meta = {}
    if ids:
        placeholders = ",".join("?" for _ in ids)
        meta = {r["id"]: r for r in conn.execute(
            f"SELECT id, first_seen_date, last_seen_date FROM insights WHERE id IN ({placeholders})", ids)}
    for ins in computed:
        history = reviews.get(ins["id"], [])
        state_rows = [r for r in history if r["decision"] in STATE_DECISIONS]
        edits = [r for r in history if r["edited_summary"]]
        latest = state_rows[-1] if state_rows else None
        state = latest["decision"] if latest else "open"
        new_evidence = False
        if latest is not None:
            snap = json.loads(latest["insight_snapshot"])
            new_evidence = bool(_ids(ins["evidence"]) - _ids(snap.get("evidence") or []))
            if new_evidence and state in REOPEN_ON_NEW_EVIDENCE:
                state = "open"
        m = meta.get(ins["id"])
        first_seen = m["first_seen_date"] if m else (ins.get("detected_on") or as_of)
        ins["state"] = state
        ins["review"] = _review_dict(history[-1]) if history else None
        ins["review_history"] = [_review_dict(r) for r in history]
        ins["edited_summary"] = edits[-1]["edited_summary"] if edits else None
        ins["new_evidence_since_review"] = new_evidence
        ins["first_seen_date"] = first_seen
        ins["is_new"] = first_seen == as_of
        ins["needs_review"] = state in ("open", "clarification_requested")


def get(conn: sqlite3.Connection, insight_id: str) -> sqlite3.Row | None:
    return conn.execute("SELECT * FROM insights WHERE id = ?", (insight_id,)).fetchone()
