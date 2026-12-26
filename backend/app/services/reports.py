"""Daily team intelligence (PRD 5.4, 5.5, FR-08, FR-09).

Every insight carries `evidence` pointing at source update ids (CLAUDE.md rule 1) and is persisted
with a stable id and lifecycle (services/insights.py). Nothing here evaluates individual
performance (CLAUDE.md rule 3).

All counts in the daily summary are scoped to one IST calendar day and to the people the viewer may
see (and optionally one team). Historical calls are never mixed into today's numbers.
"""
from __future__ import annotations

import json
import sqlite3
from collections.abc import Collection
from datetime import UTC, date, datetime, timedelta
from typing import Any

from ..config import IST_TZ
from . import actions as action_svc
from . import blockers as blocker_svc
from . import commitments as commit_svc
from . import dependencies as dep_svc
from . import insights as insight_svc
from . import people

PENDING_CALL_STATUSES = ("queued", "scheduled", "rescheduled", "initiated", "ringing", "in_progress", "disconnected", "dry_run")
FAILED_CALL_STATUSES = ("failed", "no_answer", "busy", "no_response")
ACTIVE_BLOCKER_WINDOW_DAYS = dep_svc.WINDOW_DAYS
RANK_KIND = {"circular_dependency": 0, "recurring_blocker": 1, "delayed_commitment": 2,
             "ambiguous_dependency": 3, "one_way_dependency": 4}
RANK_SEVERITY = {"high": 0, "medium": 1, "low": 2}


def load_updates(conn: sqlite3.Connection, as_of: str, since: str | None = None) -> list[dict[str, Any]]:
    if since is not None:
        rows = conn.execute(
            "SELECT * FROM updates WHERE update_date >= ? AND update_date <= ? ORDER BY update_date, id",
            (since, as_of),
        ).fetchall()
    else:
        rows = conn.execute(
            "SELECT * FROM updates WHERE update_date <= ? ORDER BY update_date, id",
            (as_of,),
        ).fetchall()
    out = []
    for r in rows:
        d = dict(r)
        d["blockers"] = json.loads(d["blockers"])
        d["dependencies"] = json.loads(d["dependencies"])
        d["uncertain_dependencies"] = json.loads(d["uncertain_dependencies"])
        out.append(d)
    return out


_load_updates = load_updates  # backwards-compatible name


def _names(conn: sqlite3.Connection) -> dict[int, str]:
    return {int(r["id"]): r["name"] for r in conn.execute("SELECT id, name FROM employees")}


def team_of(role: str | None) -> str:
    parts = [p.strip() for p in (role or "").split("·") if p.strip()]
    return parts[-1] if len(parts) > 1 else ""


def team_employee_ids(conn: sqlite3.Connection, team: str) -> set[int]:
    return {int(r["id"]) for r in conn.execute("SELECT id, role FROM employees") if team_of(r["role"]).lower() == team.lower()}


def compute_insights(
    conn: sqlite3.Connection,
    as_of: str,
    updates: list[dict[str, Any]] | None = None,
    commitments: list[dict[str, Any]] | None = None,
    names: dict[int, str] | None = None,
) -> list[dict[str, Any]]:
    """Derive insights for `as_of` from stored updates. Pure read; see sync_insights for persistence."""
    updates = load_updates(conn, as_of) if updates is None else updates
    names = _names(conn) if names is None else names
    by_id = {u["id"]: u for u in updates}
    aliases = people.load_aliases(conn)

    def ev(update_id: int, quote: str) -> dict[str, Any]:
        u = by_id.get(update_id, {})
        return {
            "update_id": update_id,
            "call_id": u.get("call_id"),
            "employee": names.get(u.get("employee_id", -1), "unknown"),
            "update_date": u.get("update_date"),
            "quote": quote,
        }

    insights: list[dict[str, Any]] = []
    for dep in dep_svc.detect(updates, names, as_of=as_of, aliases=aliases):
        dep["detected_on"] = max(e["update_date"] for e in dep["evidence"])
        insights.append(dep)

    for rb in blocker_svc.recurring(updates, names):
        if not rb["unresolved"]:
            continue
        days = sorted({by_id[uid]["update_date"] for uid in rb["update_ids"] if uid in by_id})
        insights.append(
            {
                "kind": "recurring_blocker",
                "subject_key": f"recurring:{rb['employee_id']}:{rb['first_update_id']}",
                "status": "confirmed",
                "severity": rb["severity"],
                "employees": [rb["employee"]],
                "employee_ids": [rb["employee_id"]],
                "title": f"Recurring blocker for {rb['employee']}",
                "body": (
                    f"\"{rb['blocker']}\" has been reported on {rb['days_reported']} days "
                    f"({rb['first_seen']} to {rb['last_seen']}) and is still unresolved. "
                    "This may affect the work that depends on it."
                ),
                "evidence": [ev(uid, quote) for uid, quote in rb["quotes"]],
                "days_reported": rb["days_reported"],
                "first_seen": rb["first_seen"],
                "detected_on": days[1] if len(days) > 1 else days[0],
                "recommended_action": "Tech Lead should resolve this blocker or name an owner for it.",
            }
        )

    all_commitments = commit_svc.list_commitments(conn, as_of) if commitments is None else commitments
    for c in all_commitments:
        if c["effective_status"] != "delayed" or c["source_update_id"] is None:
            continue
        insights.append(
            {
                "kind": "delayed_commitment",
                "subject_key": f"delayed:{c['id']}",
                "status": "confirmed",
                "severity": "high",
                "employees": [c["employee_name"]],
                "employee_ids": [c["employee_id"]],
                "commitment_id": c["id"],
                "title": f"Past its expected date: {c['description']}",
                "body": (
                    f"{c['employee_name']} expected this by {c['expected_date']} and it is still unresolved. "
                    "Reported status only; not verified."
                ),
                "evidence": [ev(c["source_update_id"], c["description"])],
                "detected_on": (date.fromisoformat(c["expected_date"]) + timedelta(days=1)).isoformat(),
                "recommended_action": f"Tech Lead to check with {c['employee_name']} what is in the way and reset the date if needed.",
            }
        )

    for ins in insights:
        ins["id"] = insight_svc.stable_id(ins["subject_key"])
    # Guard: an insight without traceable evidence is never shown or stored (CLAUDE.md rule 1).
    cited = [i for i in insights if i["evidence"]]
    cited.sort(key=lambda i: (RANK_SEVERITY.get(i["severity"], 9), RANK_KIND.get(i["kind"], 9), i["title"]))
    return cited


def _propose_actions(conn: sqlite3.Connection, insights: list[dict[str, Any]], as_of: str) -> None:
    for ins in insights:
        if ins["kind"] == "circular_dependency":
            a, b = ins["employees"]
            action_svc.propose(
                conn, "coordinate_sync",
                f"Hold a 15-minute sync between {a} and {b} to agree the interface they are both waiting on.",
                insight_id=ins["id"], payload={"employees": ins["employees"]}, created_date=as_of,
            )


def build_insights(
    conn: sqlite3.Connection,
    as_of: str,
    updates: list[dict[str, Any]] | None = None,
    commitments: list[dict[str, Any]] | None = None,
    names: dict[int, str] | None = None,
) -> list[dict[str, Any]]:
    """Compute insights for `as_of` and attach stored lifecycle metadata. Pure read."""
    cited = compute_insights(conn, as_of, updates=updates, commitments=commitments, names=names)
    insight_svc.attach_lifecycle(conn, cited, as_of)
    return cited


def sync_insights(conn: sqlite3.Connection, as_of: str) -> list[dict[str, Any]]:
    """Compute, persist (stable ids, first/last seen), propose actions, and attach lifecycle.

    Does not commit; callers own the transaction boundary.
    """
    cited = compute_insights(conn, as_of)
    insight_svc.persist(conn, cited, as_of)
    _propose_actions(conn, cited, as_of)
    insight_svc.attach_lifecycle(conn, cited, as_of)
    return cited


def _utc_bounds(report_date: str) -> tuple[str, str]:
    """[start, end) of an IST calendar day as UTC strings comparable with SQLite datetime('now')."""
    start = datetime.combine(date.fromisoformat(report_date), datetime.min.time(), IST_TZ).astimezone(UTC)
    fmt = "%Y-%m-%d %H:%M:%S"
    return start.strftime(fmt), (start + timedelta(days=1)).strftime(fmt)


def _scope_sql(employee_ids: Collection[int] | None, column: str = "c.employee_id") -> tuple[str, list[int]]:
    if employee_ids is None:
        return "", []
    ids = sorted(employee_ids) or [-1]
    return f" AND {column} IN ({','.join('?' for _ in ids)})", ids


def _calls_on(conn: sqlite3.Connection, report_date: str, employee_ids: Collection[int] | None) -> list[sqlite3.Row]:
    """Calls placed on the IST day: by call_date when known, else by created_at inside the day."""
    scope, params = _scope_sql(employee_ids)
    start, end = _utc_bounds(report_date)
    return conn.execute(
        "SELECT c.id, c.employee_id, c.status FROM calls c WHERE (c.call_date = ? OR (c.call_date IS NULL AND c.created_at >= ? AND c.created_at < ?))"
        f"{scope} ORDER BY c.id",
        (report_date, start, end, *params),
    ).fetchall()


def _call_counts(
    conn: sqlite3.Connection, report_date: str, employee_ids: Collection[int] | None
) -> tuple[int, int]:
    """Completed = calls that produced an update for that day. Pending = calls placed that IST day
    still waiting on Bolna. Both limited to `employee_ids` when given (RBAC scope)."""
    stats = call_stats(conn, report_date, employee_ids)
    return stats["calls_completed"], stats["calls_pending"]


def call_stats(
    conn: sqlite3.Connection,
    report_date: str,
    employee_ids: Collection[int] | None,
    calls: list[sqlite3.Row] | None = None,
) -> dict[str, int]:
    scope, params = _scope_sql(employee_ids)
    completed = conn.execute(
        "SELECT COUNT(DISTINCT u.call_id) FROM updates u JOIN calls c ON c.id = u.call_id "
        f"WHERE u.update_date = ? AND c.status = 'completed'{scope}",
        (report_date, *params),
    ).fetchone()[0]
    day_calls = _calls_on(conn, report_date, employee_ids) if calls is None else calls
    pending = sum(1 for c in day_calls if c["status"] in PENDING_CALL_STATUSES)
    failed = sum(1 for c in day_calls if c["status"] in FAILED_CALL_STATUSES)
    return {"calls_completed": int(completed), "calls_pending": pending, "calls_failed": failed}


def build_daily_report(
    conn: sqlite3.Connection,
    report_date: str,
    employee_ids: Collection[int] | None = None,
    team: str | None = None,
) -> dict[str, Any]:
    """`employee_ids` limits every count to the people the viewer may see; `team` narrows further."""
    names = _names(conn)
    scope: set[int] | None = set(employee_ids) if employee_ids is not None else None
    if team:
        in_team = team_employee_ids(conn, team)
        scope = in_team if scope is None else scope & in_team
    in_scope = (lambda i: True) if scope is None else (lambda i: int(i) in scope)

    employees = [dict(r) for r in conn.execute("SELECT id, name, role, consent, skip_date FROM employees") if in_scope(r["id"])]
    skipped = [e for e in employees if e["skip_date"] == report_date]
    eligible = [e for e in employees if e["consent"] and e["skip_date"] != report_date]

    updates_all = load_updates(conn, report_date)
    updates_today = [u for u in updates_all if u["update_date"] == report_date and in_scope(u["employee_id"])]
    day_calls = _calls_on(conn, report_date, scope)
    stats = call_stats(conn, report_date, scope, calls=day_calls)

    reported_today = {u["employee_id"] for u in updates_today}
    touched_today = reported_today | {int(c["employee_id"]) for c in day_calls}
    not_called = [e for e in eligible if int(e["id"]) not in touched_today]

    all_commitments = commit_svc.list_commitments(conn, report_date)
    commitments = [c for c in all_commitments if in_scope(c["employee_id"])]
    incomplete = [c for c in commitments if c["effective_status"] in ("open", "in_progress", "delayed")]
    awaiting_verification = [c for c in commitments if c["reported_done"] and not c["verified"]]

    latest_by_emp: dict[int, dict[str, Any]] = {}
    for r in updates_all:
        if in_scope(r["employee_id"]):
            latest_by_emp[r["employee_id"]] = r
    cutoff = (date.fromisoformat(report_date) - timedelta(days=ACTIVE_BLOCKER_WINDOW_DAYS)).isoformat()
    active_blockers = sum(len(u["blockers"]) for u in latest_by_emp.values() if u["update_date"] >= cutoff)

    insights = [
        i
        for i in build_insights(
            conn,
            report_date,
            updates=updates_all,
            commitments=all_commitments,
            names=names,
        )
        if scope is None or any(int(e) in scope for e in i.get("employee_ids", []))
    ]

    team_rows = [
        {
            "employee_id": emp_id,
            "employee": names[emp_id],
            "latest_update_date": u["update_date"],
            "yesterday_update": u["yesterday_update"],
            "today_plan": u["today_plan"],
            "blockers": u["blockers"],
            "source_update_id": u["id"],
            "call_id": u["call_id"],
            "reported_today": u["update_date"] == report_date,
        }
        for emp_id, u in sorted(latest_by_emp.items())
    ]

    return {
        "date": report_date,
        "team_filter": team or None,
        "summary": {
            "employees_registered": len(employees),
            "eligible_engineers": len(eligible),
            "calls_completed": stats["calls_completed"],
            "calls_pending": stats["calls_pending"],
            "calls_failed": stats["calls_failed"],
            "not_called_yet": len(not_called),
            "skipped_today": len(skipped),
            "updates_today": len(updates_today),
            "blockers_reported_today": sum(len(u["blockers"]) for u in updates_today),
            "active_blockers": active_blockers,
            "commitments_incomplete": len(incomplete),
            "awaiting_verification": len(awaiting_verification),
            "insight_count": len(insights),
            "new_insights": sum(1 for i in insights if i["is_new"]),
            "needs_review": sum(1 for i in insights if i["needs_review"]),
        },
        "definitions": {
            "eligible_engineers": "In scope, consented, and not skipping this day.",
            "calls_completed": "Calls that produced a structured update dated this day.",
            "calls_pending": "Calls placed this day still waiting on Bolna (or a simulated call not yet answered).",
            "calls_failed": "Calls placed this day that failed, were not answered, were busy, or had no response.",
            "active_blockers": f"Blockers in each person's latest update from the last {ACTIVE_BLOCKER_WINDOW_DAYS} days.",
            "new_insights": "Insights first detected on this day.",
        },
        "not_called_yet": [{"employee_id": e["id"], "employee": e["name"]} for e in not_called],
        "skipped": [{"employee_id": e["id"], "employee": e["name"]} for e in skipped],
        "key_insights": [i["title"] for i in insights],
        "recommended_actions": [i["recommended_action"] for i in insights],
        "insights": insights,
        "team": team_rows,
    }


def meta_summary(
    conn: sqlite3.Connection,
    *,
    allowed_employee_ids: Collection[int],
    visible_people_count: int,
    can_read_all_calls: bool,
    can_read_own_calls: bool,
) -> dict[str, Any]:
    """Lightweight RBAC-scoped counts and available update dates using aggregate SQL."""
    ids = sorted(int(i) for i in allowed_employee_ids)
    if (can_read_all_calls or can_read_own_calls) and ids:
        placeholders = ",".join("?" for _ in ids)
        calls_count = int(
            conn.execute(
                f"SELECT COUNT(*) FROM calls c JOIN employees e ON e.id = c.employee_id WHERE c.employee_id IN ({placeholders})",
                ids,
            ).fetchone()[0]
        )
    else:
        calls_count = 0

    if ids:
        placeholders = ",".join("?" for _ in ids)
        date_rows = conn.execute(
            f"SELECT u.update_date, COUNT(*) AS cnt FROM updates u "
            f"JOIN employees e ON e.id = u.employee_id "
            f"WHERE u.employee_id IN ({placeholders}) "
            f"GROUP BY u.update_date ORDER BY u.update_date ASC",
            ids,
        ).fetchall()
        available_update_dates = [str(r["update_date"]) for r in date_rows]
        total_updates_count = sum(int(r["cnt"]) for r in date_rows)
        latest_update_date: str | None = available_update_dates[-1] if available_update_dates else None
    else:
        available_update_dates = []
        total_updates_count = 0
        latest_update_date = None

    return {
        "visible_people_count": visible_people_count,
        "calls_count": calls_count,
        "total_updates_count": total_updates_count,
        "latest_update_date": latest_update_date,
        "available_update_dates": available_update_dates,
    }
