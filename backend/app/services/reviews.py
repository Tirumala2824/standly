"""Human review of insights (rule 5) and the labels behind the precision flywheel (MVP plan M4).

A review is a decision about an *insight* (is this dependency/blocker/delay real and actionable?),
never about a person. Reviews are append-only; the latest state-changing one is current.

Decisions:
  accepted                 real and actionable
  deferred                 not now
  dismissed (+ reason)     wrong; the reason is the label ("not_a_dependency", "wrong_person", ...)
  resolved                 the underlying blocker/dependency is cleared
  clarification_requested  ask the engineer(s) on their next call (see actions.py)
  edited (+ summary)       the lead rewrote the interpretation; state unchanged
"""
from __future__ import annotations

import json
import sqlite3
from collections.abc import Iterable
from typing import Any

DECISIONS = ("accepted", "dismissed", "deferred", "resolved", "clarification_requested", "edited")
REASONS = (
    "not_a_dependency", "not_a_blocker", "already_resolved", "wrong_person", "wrong_commitment",
    "duplicate", "wrong_recommendation", "other",
)


def record_review(
    conn: sqlite3.Connection,
    insight: dict[str, Any],
    decision: str,
    reviewer_id: str,
    reviewer_name: str,
    reason: str | None = None,
    note: str | None = None,
    edited_summary: str | None = None,
    *,
    commit: bool = True,
) -> dict[str, Any]:
    if decision not in DECISIONS:
        raise ValueError(f"decision must be one of {DECISIONS}")
    if reason is not None and reason not in REASONS:
        raise ValueError(f"reason must be one of {REASONS}")
    if decision == "edited" and not (edited_summary or "").strip():
        raise ValueError("an edit needs the corrected summary")
    snapshot = {k: insight.get(k) for k in ("title", "body", "status", "severity", "employees", "evidence")}
    conn.execute(
        """INSERT INTO insight_reviews
           (insight_id, kind, decision, reason, note, edited_summary, reviewer_id, reviewer_name, insight_snapshot)
           VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)""",
        (insight["id"], insight["kind"], decision, reason, note, (edited_summary or "").strip() or None,
         reviewer_id, reviewer_name, json.dumps(snapshot)),
    )
    if commit:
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
            "edited_summary": r["edited_summary"],
            "reviewer_name": r["reviewer_name"],
            "reviewed_at": r["created_at"],
        }
        for r in rows
    }


def quality(conn: sqlite3.Connection, allowed_names: set[str] | None = None) -> list[dict[str, Any]]:
    """Review outcomes per insight kind: the labelled-data view (not a marketing number).

    acceptance = accepted / (accepted + dismissed), using each insight's latest state decision.
    Insights never reviewed are not counted, so a small sample is reported as a small sample.
    """
    rows = conn.execute(
        """SELECT r.kind, r.decision, r.insight_snapshot FROM insight_reviews r
           JOIN (SELECT insight_id, MAX(id) AS last_id FROM insight_reviews
                 WHERE decision != 'edited' GROUP BY insight_id) l ON l.last_id = r.id"""
    ).fetchall()
    allowed_lower = {name.lower() for name in allowed_names} if allowed_names is not None else None
    by_kind: dict[str, dict[str, int]] = {}
    for r in rows:
        if allowed_lower is not None:
            try:
                snapshot = json.loads(r["insight_snapshot"]) if r["insight_snapshot"] else {}
            except (TypeError, json.JSONDecodeError):
                snapshot = {}
            employees = snapshot.get("employees") or []
            if not any(isinstance(e, str) and e.lower() in allowed_lower for e in employees):
                continue
        k = by_kind.setdefault(r["kind"], {d: 0 for d in DECISIONS if d != "edited"})
        k[r["decision"]] += 1
    out = []
    for kind, counts in sorted(by_kind.items()):
        judged = counts["accepted"] + counts["dismissed"]
        out.append({
            "kind": kind,
            "reviewed": sum(counts.values()),
            **counts,
            "acceptance": round(counts["accepted"] / judged, 3) if judged else None,
        })
    return out
