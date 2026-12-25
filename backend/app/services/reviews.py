"""Human review of insights (rule 5) and the labels behind the precision flywheel (MVP plan M4).

A review is a decision about an *insight* (is this dependency/blocker/delay real and actionable?),
never about a person. Reviews are append-only; the latest one per insight is current.

Insight ids hash the kind and the cited update ids, so when new evidence arrives (a blocker
reported for one more day) the insight gets a new id and comes back for review. That is deliberate.
"""
from __future__ import annotations

import json
import sqlite3
from collections.abc import Iterable
from typing import Any

DECISIONS = ("accepted", "dismissed", "deferred")
REASONS = ("not_a_dependency", "already_resolved", "wrong_person", "duplicate", "other")


def record_review(
    conn: sqlite3.Connection,
    insight: dict[str, Any],
    decision: str,
    reviewer_id: str,
    reviewer_name: str,
    reason: str | None = None,
    note: str | None = None,
) -> dict[str, Any]:
    if decision not in DECISIONS:
        raise ValueError(f"decision must be one of {DECISIONS}")
    if reason is not None and reason not in REASONS:
        raise ValueError(f"reason must be one of {REASONS}")
    snapshot = {k: insight.get(k) for k in ("title", "body", "status", "severity", "employees", "evidence")}
    conn.execute(
        """INSERT INTO insight_reviews
           (insight_id, kind, decision, reason, note, reviewer_id, reviewer_name, insight_snapshot)
           VALUES (?, ?, ?, ?, ?, ?, ?, ?)""",
        (insight["id"], insight["kind"], decision, reason, note, reviewer_id, reviewer_name, json.dumps(snapshot)),
    )
    conn.commit()
    return latest_reviews(conn, [insight["id"]])[insight["id"]]


def latest_reviews(conn: sqlite3.Connection, insight_ids: Iterable[str]) -> dict[str, dict[str, Any]]:
    ids = list(dict.fromkeys(insight_ids))
    if not ids:
        return {}
    placeholders = ",".join("?" for _ in ids)
    rows = conn.execute(
        f"""SELECT r.* FROM insight_reviews r
            JOIN (SELECT insight_id, MAX(id) AS last_id FROM insight_reviews
                  WHERE insight_id IN ({placeholders}) GROUP BY insight_id) latest
              ON latest.last_id = r.id""",
        ids,
    ).fetchall()
    return {
        r["insight_id"]: {
            "decision": r["decision"],
            "reason": r["reason"],
            "note": r["note"],
            "reviewer_name": r["reviewer_name"],
            "reviewed_at": r["created_at"],
        }
        for r in rows
    }
