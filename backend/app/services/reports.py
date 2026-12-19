"""Daily team intelligence (PRD 5.4, 5.5, FR-08, FR-09).

Every insight carries `evidence` pointing at source update ids (CLAUDE.md rule 1).
Nothing here evaluates individual performance (CLAUDE.md rule 3).
"""
from __future__ import annotations

import hashlib
import json
import sqlite3
from typing import Any

from . import blockers as blocker_svc
from . import commitments as commit_svc
from . import dependencies as dep_svc


def _load_updates(conn: sqlite3.Connection, as_of: str) -> list[dict[str, Any]]:
    rows = conn.execute(
        "SELECT * FROM updates WHERE update_date <= ? ORDER BY update_date, id", (as_of,)
    ).fetchall()
    out = []
    for r in rows:
        d = dict(r)
        d["blockers"] = json.loads(d["blockers"])
        d["dependencies"] = json.loads(d["dependencies"])
        d["uncertain_dependencies"] = json.loads(d["uncertain_dependencies"])
        out.append(d)
    return out


def _names(conn: sqlite3.Connection) -> dict[int, str]:
    return {int(r["id"]): r["name"] for r in conn.execute("SELECT id, name FROM employees")}


def _insight_id(kind: str, evidence: list[dict[str, Any]]) -> str:
    key = kind + ":" + ",".join(sorted(str(e["update_id"]) for e in evidence))
    return hashlib.sha1(key.encode()).hexdigest()[:12]


def build_insights(conn: sqlite3.Connection, as_of: str) -> list[dict[str, Any]]:
    updates = _load_updates(conn, as_of)
    names = _names(conn)
    by_id = {u["id"]: u for u in updates}

    def ev(update_id: int, quote: str) -> dict[str, Any]:
        u = by_id.get(update_id, {})
        return {
            "update_id": update_id,
            "employee": names.get(u.get("employee_id", -1), "unknown"),
            "update_date": u.get("update_date"),
            "quote": quote,
        }

    insights: list[dict[str, Any]] = []

    for dep in dep_svc.detect(updates, names, as_of=as_of):
        insights.append(dep)

    for rb in blocker_svc.recurring(updates, names):
        if not rb["unresolved"]:
            continue
        evidence = [ev(uid, rb["blocker"]) for uid in rb["update_ids"]]
        insights.append(
            {
                "kind": "recurring_blocker",
                "status": "confirmed",
                "severity": rb["severity"],
                "employees": [rb["employee"]],
                "title": f"Recurring blocker for {rb['employee']}",
                "body": (
                    f"\"{rb['blocker']}\" has been reported on {rb['days_reported']} days "
                    f"({rb['first_seen']} to {rb['last_seen']}) and is still unresolved. "
                    "This may affect the work that depends on it."
                ),
                "evidence": evidence,
                "recommended_action": "Tech Lead should resolve this blocker or name an owner for it.",
            }
        )

    for c in commit_svc.list_commitments(conn, as_of):
        if c["effective_status"] != "delayed" or c["source_update_id"] is None:
            continue
        insights.append(
            {
                "kind": "delayed_commitment",
                "status": "confirmed",
                "severity": "high",
                "employees": [c["employee_name"]],
                "title": f"Delayed: {c['description']}",
                "body": (
                    f"{c['employee_name']} committed to this by {c['expected_date']} and it is still unresolved. "
                    "Reported status only; not verified."
                ),
                "evidence": [ev(c["source_update_id"], c["description"])],
                "recommended_action": f"Tech Lead to check progress with {c['employee_name']} and reset the date if needed.",
            }
        )

    for ins in insights:
        ins["id"] = _insight_id(ins["kind"], ins["evidence"])
    # Guard: an insight without traceable evidence is never shown (CLAUDE.md rule 1).
    return [i for i in insights if i["evidence"]]


def build_daily_report(conn: sqlite3.Connection, report_date: str) -> dict[str, Any]:
    names = _names(conn)
    updates_today = conn.execute("SELECT * FROM updates WHERE update_date = ?", (report_date,)).fetchall()
    blockers_reported = sum(len(json.loads(r["blockers"])) for r in updates_today)

    calls_completed = conn.execute("SELECT COUNT(*) FROM calls WHERE status = 'completed'").fetchone()[0]
    calls_pending = conn.execute(
        "SELECT COUNT(*) FROM calls WHERE status IN ('queued', 'ringing', 'in_progress', 'dry_run')"
    ).fetchone()[0]

    all_commitments = commit_svc.list_commitments(conn, report_date)
    incomplete = [c for c in all_commitments if c["effective_status"] in ("open", "in_progress", "delayed")]
    insights = build_insights(conn, report_date)

    latest_by_emp: dict[int, dict[str, Any]] = {}
    for r in _load_updates(conn, report_date):
        latest_by_emp[r["employee_id"]] = r

    team = [
        {
            "employee_id": emp_id,
            "employee": names[emp_id],
            "latest_update_date": u["update_date"],
            "yesterday_update": u["yesterday_update"],
            "today_plan": u["today_plan"],
            "blockers": u["blockers"],
            "source_update_id": u["id"],
        }
        for emp_id, u in sorted(latest_by_emp.items())
    ]

    return {
        "date": report_date,
        "summary": {
            "employees_registered": len(names),
            "calls_completed": calls_completed,
            "calls_pending": calls_pending,
            "blockers_reported_today": blockers_reported,
            "commitments_incomplete": len(incomplete),
            "insight_count": len(insights),
        },
        "key_insights": [i["title"] for i in insights],
        "recommended_actions": [i["recommended_action"] for i in insights],
        "insights": insights,
        "team": team,
    }
