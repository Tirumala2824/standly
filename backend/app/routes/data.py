import json
import sqlite3

from fastapi import APIRouter, Depends, HTTPException

from ..config import today_ist
from ..db import get_conn
from ..services import commitments as commit_svc
from ..schemas import InsightReviewIn
from ..services import rbac, reports, reviews

router = APIRouter(prefix="/api", tags=["data"])


@router.get("/updates")
def updates(
    employee_id: int | None = None,
    date: str | None = None,
    user: dict = Depends(rbac.require_session),
    conn: sqlite3.Connection = Depends(get_conn),
) -> list[dict]:
    directory = rbac.build_directory(conn, user)
    allowed_ids = directory["allowedBackendIds"]
    sql = "SELECT u.*, e.name AS employee_name FROM updates u JOIN employees e ON e.id = u.employee_id WHERE 1=1"
    params: list = []
    if employee_id is not None:
        if employee_id not in allowed_ids:
            raise HTTPException(
                403,
                f'Forbidden: role "{user["role"]["label"]}" cannot read updates for employee {employee_id}',
            )
        sql += " AND u.employee_id = ?"
        params.append(employee_id)
    if date is not None:
        sql += " AND u.update_date = ?"
        params.append(date)
    sql += " ORDER BY u.update_date DESC, u.id DESC"
    out = []
    for r in conn.execute(sql, params).fetchall():
        if int(r["employee_id"]) not in allowed_ids:
            continue
        d = dict(r)
        for key in ("blockers", "dependencies", "uncertain_dependencies"):
            d[key] = json.loads(d[key])
        out.append(d)
    return out


@router.get("/commitments")
def commitments(
    as_of: str | None = None,
    employee_id: int | None = None,
    user: dict = Depends(rbac.require_session),
    conn: sqlite3.Connection = Depends(get_conn),
) -> list[dict]:
    directory = rbac.build_directory(conn, user)
    allowed_ids = directory["allowedBackendIds"]
    if employee_id is not None and employee_id not in allowed_ids:
        raise HTTPException(
            403,
            f'Forbidden: role "{user["role"]["label"]}" cannot view commitments for employee {employee_id}',
        )
    rows = commit_svc.list_commitments(conn, as_of or today_ist(), employee_id)
    return [c for c in rows if int(c["employee_id"]) in allowed_ids]


@router.post("/commitments/{commitment_id}/verify")
def verify_commitment(
    commitment_id: int,
    user: dict = Depends(rbac.require_permission("commitments:verify")),
    conn: sqlite3.Connection = Depends(get_conn),
) -> dict:
    row = conn.execute("SELECT employee_id FROM commitments WHERE id = ?", (commitment_id,)).fetchone()
    if row is None:
        raise HTTPException(404, "commitment not found")
    directory = rbac.build_directory(conn, user)
    if int(row["employee_id"]) not in directory["allowedBackendIds"]:
        raise HTTPException(403, f'Forbidden: role "{user["role"]["label"]}" cannot verify commitment {commitment_id}')
    if not commit_svc.verify(conn, commitment_id, note=f"verified by {user['name']}"):
        raise HTTPException(404, "commitment not found")
    return {"id": commitment_id, "verified": True}


@router.get("/insights")
def insights(
    as_of: str | None = None,
    user: dict = Depends(rbac.require_session),
    conn: sqlite3.Connection = Depends(get_conn),
) -> list[dict]:
    directory = rbac.build_directory(conn, user)
    allowed_names = directory["allowedNames"]
    rows = reports.build_insights(conn, as_of or today_ist())
    return [i for i in rows if any(e.lower() in allowed_names for e in i["employees"])]


@router.post("/insights/{insight_id}/review", status_code=201)
def review_insight(
    insight_id: str,
    body: InsightReviewIn,
    user: dict = Depends(rbac.require_permission("commitments:verify")),
    conn: sqlite3.Connection = Depends(get_conn),
) -> dict:
    """Record a lead's accept / dismiss / defer. Advisory only: nothing is sent to anyone (rule 5)."""
    allowed_names = rbac.build_directory(conn, user)["allowedNames"]
    insight = next((i for i in reports.build_insights(conn, body.as_of) if i["id"] == insight_id), None)
    if insight is None or not any(e.lower() in allowed_names for e in insight["employees"]):
        raise HTTPException(404, "insight not found for that date")
    return reviews.record_review(
        conn, insight, body.decision,
        reviewer_id=user["accountId"], reviewer_name=user["name"], reason=body.reason, note=body.note,
    )


@router.get("/reports/daily")
def daily_report(
    date: str | None = None,
    user: dict = Depends(rbac.require_session),
    conn: sqlite3.Connection = Depends(get_conn),
) -> dict:
    report_date = date or today_ist()
    directory = rbac.build_directory(conn, user)
    allowed_names = directory["allowedNames"]
    allowed_ids = directory["allowedBackendIds"]

    full = reports.build_daily_report(conn, report_date, employee_ids=allowed_ids)
    scoped_insights = [i for i in full["insights"] if any(e.lower() in allowed_names for e in i["employees"])]
    scoped_team = [t for t in full["team"] if int(t["employee_id"]) in allowed_ids]
    scoped_blockers = sum(len(t["blockers"]) for t in scoped_team if t["latest_update_date"] == report_date)
    return {
        "date": report_date,
        "summary": {
            **full["summary"],
            "employees_registered": len(directory["visibleUsers"]),
            "blockers_reported_today": scoped_blockers,
            "insight_count": len(scoped_insights),
        },
        "insights": scoped_insights,
        "team": scoped_team,
    }
