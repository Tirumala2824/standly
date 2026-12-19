import json
import sqlite3

from fastapi import APIRouter, Depends, HTTPException

from ..config import today_ist
from ..db import get_conn
from ..services import commitments as commit_svc
from ..services import reports

router = APIRouter(prefix="/api", tags=["data"])


@router.get("/updates")
def updates(
    employee_id: int | None = None,
    date: str | None = None,
    conn: sqlite3.Connection = Depends(get_conn),
) -> list[dict]:
    sql = "SELECT u.*, e.name AS employee_name FROM updates u JOIN employees e ON e.id = u.employee_id WHERE 1=1"
    params: list = []
    if employee_id is not None:
        sql += " AND u.employee_id = ?"
        params.append(employee_id)
    if date is not None:
        sql += " AND u.update_date = ?"
        params.append(date)
    sql += " ORDER BY u.update_date DESC, u.id DESC"
    out = []
    for r in conn.execute(sql, params).fetchall():
        d = dict(r)
        for key in ("blockers", "dependencies", "uncertain_dependencies"):
            d[key] = json.loads(d[key])
        out.append(d)
    return out


@router.get("/commitments")
def commitments(
    as_of: str | None = None,
    employee_id: int | None = None,
    conn: sqlite3.Connection = Depends(get_conn),
) -> list[dict]:
    return commit_svc.list_commitments(conn, as_of or today_ist(), employee_id)


@router.post("/commitments/{commitment_id}/verify")
def verify_commitment(commitment_id: int, conn: sqlite3.Connection = Depends(get_conn)) -> dict:
    if not commit_svc.verify(conn, commitment_id, note="verified by Tech Lead"):
        raise HTTPException(404, "commitment not found")
    return {"id": commitment_id, "verified": True}


@router.get("/insights")
def insights(as_of: str | None = None, conn: sqlite3.Connection = Depends(get_conn)) -> list[dict]:
    return reports.build_insights(conn, as_of or today_ist())


@router.get("/reports/daily")
def daily_report(date: str | None = None, conn: sqlite3.Connection = Depends(get_conn)) -> dict:
    return reports.build_daily_report(conn, date or today_ist())
