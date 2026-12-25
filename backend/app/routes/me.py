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
