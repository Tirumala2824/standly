"""Engineer self-service ("My Standly", MVP plan M5).

An engineer sees exactly what Standly stored about them, corrects it (PATCH /api/updates/{id}),
skips today, withdraws consent, exports their record, sees who viewed their transcripts, and can
request deletion. Deletion is a *request* that a human administrator actions; nothing is deleted
automatically from this endpoint.
"""
from __future__ import annotations

import json
import sqlite3

from fastapi import APIRouter, Depends, HTTPException
from pydantic import BaseModel, Field

from ..config import now_ist, today_ist
from ..db import get_conn
from ..schemas import ConsentIn
from ..services import broker, privacy, rbac
from ..services import commitments as commit_svc

router = APIRouter(prefix="/api/me", tags=["self-service"])


def _employee(conn: sqlite3.Connection, user: dict) -> sqlite3.Row:
    row = conn.execute("SELECT * FROM employees WHERE lower(name) = lower(?)", (user["name"],)).fetchone()
    if row is None:
        raise HTTPException(404, "No engineer record is linked to this account")
    return row


def _record(conn: sqlite3.Connection, emp: sqlite3.Row) -> dict:
    updates = []
    for r in conn.execute("SELECT * FROM updates WHERE employee_id = ? ORDER BY update_date DESC, id DESC", (emp["id"],)):
        d = dict(r)
        for key in ("blockers", "dependencies", "uncertain_dependencies"):
            d[key] = json.loads(d[key])
        updates.append(d)
    return {
        "employee": {
            "id": emp["id"], "name": emp["name"], "role": emp["role"], "consent": bool(emp["consent"]),
            "calling_window_start": emp["calling_window_start"], "calling_window_end": emp["calling_window_end"],
            "timezone": emp["timezone"], "language": emp["language"], "skip_date": emp["skip_date"],
            "skipping_today": emp["skip_date"] == today_ist(),
        },
        "updates": updates,
        "commitments": commit_svc.list_commitments(conn, today_ist(), int(emp["id"])),
        "promises": [p for p in broker.list_promises(conn, today_ist(), now_ist())
                     if p["owner_id"] == emp["id"] or p["beneficiary_id"] == emp["id"]],
        "transcript_views": privacy.transcript_views(conn, int(emp["id"])),
        "never_stored": ["performance scores", "ratings", "sentiment", "rankings"],
    }


@router.get("")
def my_record(user: dict = Depends(rbac.require_session), conn: sqlite3.Connection = Depends(get_conn)) -> dict:
    return _record(conn, _employee(conn, user))


class TextCheckIn(BaseModel):
    yesterday_update: str
    today_plan: str
    blockers: list[str] = Field(default_factory=list)
    call_id: int | None = None
    previous_commitment_status: str | None = None


@router.post("/check-in", status_code=201)
def my_check_in(
    body: TextCheckIn,
    user: dict = Depends(rbac.require_session),
    conn: sqlite3.Connection = Depends(get_conn),
) -> dict:
    emp = _employee(conn, user)
    emp_id = int(emp["id"])
    today = today_ist()

    yesterday = body.yesterday_update.strip()
    today_plan = body.today_plan.strip()
    if not yesterday:
        raise HTTPException(422, "yesterday_update is required")
    if not today_plan:
        raise HTTPException(422, "today_plan is required")

    blockers = [b.strip() for b in body.blockers if b.strip()]
    prev_status = (body.previous_commitment_status or "unknown").strip() or "unknown"
    if prev_status not in ("completed", "partially_completed", "not_completed", "unknown"):
        raise HTTPException(422, "invalid previous_commitment_status")

    existing = conn.execute(
        "SELECT id, extraction_method FROM updates WHERE employee_id = ? AND update_date = ? LIMIT 1",
        (emp_id, today),
    ).fetchone()
    if existing is not None:
        eid = int(existing["id"])
        raise HTTPException(409, f"An update already exists for today (update #{eid}). Edit it instead.")

    if body.call_id is not None:
        call_row = conn.execute("SELECT employee_id FROM calls WHERE id = ?", (body.call_id,)).fetchone()
        if call_row is None:
            raise HTTPException(404, f"call #{body.call_id} not found")
        if int(call_row["employee_id"]) != emp_id:
            raise HTTPException(403, f"Forbidden: call #{body.call_id} does not belong to you")

    cur = conn.execute(
        "INSERT INTO updates (employee_id, call_id, update_date, yesterday_update, previous_commitment_status, "
        "today_plan, blockers, dependencies, uncertain_dependencies, extraction_method) "
        "VALUES (?, ?, ?, ?, ?, ?, ?, '[]', '[]', 'text_checkin')",
        (emp_id, body.call_id, today, yesterday, prev_status, today_plan, json.dumps(blockers)),
    )
    update_id = int(cur.lastrowid or 0)
    detail = f"self-service text check-in for call #{body.call_id}" if body.call_id else "self-service text check-in"
    privacy.audit(conn, user["name"], "text_checkin_submitted", "update", update_id, detail)
    conn.commit()
    return {
        "id": update_id,
        "employee_id": emp_id,
        "employee_name": emp["name"],
        "call_id": body.call_id,
        "update_date": today,
        "yesterday_update": yesterday,
        "previous_commitment_status": prev_status,
        "today_plan": today_plan,
        "blockers": blockers,
        "dependencies": [],
        "uncertain_dependencies": [],
        "extraction_method": "text_checkin",
        "corrected": False,
    }


@router.post("/consent")
def my_consent(body: ConsentIn, user: dict = Depends(rbac.require_session),
               conn: sqlite3.Connection = Depends(get_conn)) -> dict:
    emp = _employee(conn, user)
    conn.execute("UPDATE employees SET consent = ?, consent_updated_at = datetime('now') WHERE id = ?",
                 (int(body.consent), emp["id"]))
    privacy.audit(conn, user["name"], "consent_granted" if body.consent else "consent_withdrawn", "employee", emp["id"], "self-service")
    conn.commit()
    return {"consent": body.consent}


@router.post("/skip-today")
def my_skip_today(user: dict = Depends(rbac.require_session), conn: sqlite3.Connection = Depends(get_conn)) -> dict:
    emp = _employee(conn, user)
    conn.execute("UPDATE employees SET skip_date = ? WHERE id = ?", (today_ist(), emp["id"]))
    privacy.audit(conn, user["name"], "skip_today", "employee", emp["id"], "self-service")
    conn.commit()
    return {"skip_date": today_ist()}


@router.get("/export")
def my_export(user: dict = Depends(rbac.require_session), conn: sqlite3.Connection = Depends(get_conn)) -> dict:
    emp = _employee(conn, user)
    privacy.audit(conn, user["name"], "data_exported", "employee", emp["id"], "self-service")
    conn.commit()
    return {"exported_at": now_ist().isoformat(), **_record(conn, emp)}


@router.post("/deletion-request", status_code=202)
def my_deletion_request(user: dict = Depends(rbac.require_session), conn: sqlite3.Connection = Depends(get_conn)) -> dict:
    emp = _employee(conn, user)
    privacy.audit(conn, user["name"], "deletion_requested", "employee", emp["id"], "self-service")
    conn.commit()
    return {"status": "requested", "detail": "An administrator will action this request. Nothing has been deleted yet."}
