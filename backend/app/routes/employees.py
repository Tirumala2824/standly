"""Team and engineer management (FR-01). Consent changes are audit-logged (rule 6)."""
from __future__ import annotations

import sqlite3

from fastapi import APIRouter, Depends, HTTPException

from ..config import today_ist
from ..db import get_conn
from ..schemas import EmployeeIn, EmployeePatch
from ..services import privacy, rbac, reports

router = APIRouter(prefix="/api/employees", tags=["employees"])
EDITABLE = {"name", "phone", "role", "consent", "calling_window_start", "calling_window_end", "timezone", "language", "skip_date"}
_SQLITE_IN_CHUNK_SIZE = 450


def _row(conn: sqlite3.Connection, emp_id: int) -> dict:
    row = conn.execute("SELECT * FROM employees WHERE id = ?", (emp_id,)).fetchone()
    if row is None:
        raise HTTPException(404, "employee not found")
    d = dict(row)
    d["consent"] = bool(d["consent"])
    d["team"] = reports.team_of(d["role"])
    d["skipping_today"] = d["skip_date"] == today_ist()
    last = conn.execute("SELECT status, call_date, source FROM calls WHERE employee_id = ? ORDER BY id DESC LIMIT 1",
                        (emp_id,)).fetchone()
    d["last_call"] = dict(last) if last else None
    return d


@router.post("", status_code=201)
def create_employee(
    body: EmployeeIn,
    user: dict = Depends(rbac.require_permission("team:manage")),
    conn: sqlite3.Connection = Depends(get_conn),
) -> dict:
    if conn.execute("SELECT 1 FROM teams WHERE id = ?", (body.team_id,)).fetchone() is None:
        raise HTTPException(422, "team not found")
    cur = conn.execute(
        """INSERT INTO employees (team_id, name, phone, role, consent, calling_window_start, calling_window_end,
                                  timezone, language, consent_updated_at)
           VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, datetime('now'))""",
        (body.team_id, body.name, body.phone, body.role, int(body.consent), body.calling_window_start,
         body.calling_window_end, body.timezone, body.language),
    )
    assert cur.lastrowid is not None
    privacy.audit(conn, user["name"], "consent_set" if body.consent else "consent_not_given", "employee", cur.lastrowid)
    conn.commit()
    return _row(conn, int(cur.lastrowid))


@router.get("")
def list_employees(
    user: dict = Depends(rbac.require_any_permission("team:read_all", "team:read_own")),
    scope: dict = Depends(rbac.require_scope),
    conn: sqlite3.Connection = Depends(get_conn),
) -> list[dict]:
    allowed_ids = sorted(int(i) for i in scope["allowedBackendIds"])
    if not allowed_ids:
        return []
    today = today_ist()
    out: list[dict] = []
    for start in range(0, len(allowed_ids), _SQLITE_IN_CHUNK_SIZE):
        chunk = allowed_ids[start : start + _SQLITE_IN_CHUNK_SIZE]
        placeholders = ",".join("?" for _ in chunk)
        rows = conn.execute(
            f"""SELECT e.*,
                       lc.id AS _last_call_id,
                       lc.status AS _last_call_status,
                       lc.call_date AS _last_call_date,
                       lc.source AS _last_call_source
                FROM employees e
                LEFT JOIN (
                    SELECT employee_id, MAX(id) AS max_id
                    FROM calls
                    WHERE employee_id IN ({placeholders})
                    GROUP BY employee_id
                ) latest ON latest.employee_id = e.id
                LEFT JOIN calls lc ON lc.id = latest.max_id
                WHERE e.id IN ({placeholders})
                ORDER BY e.id""",
            (*chunk, *chunk),
        ).fetchall()
        for row in rows:
            d = dict(row)
            last_call_id = d.pop("_last_call_id")
            last_call_status = d.pop("_last_call_status")
            last_call_date = d.pop("_last_call_date")
            last_call_source = d.pop("_last_call_source")
            d["consent"] = bool(d["consent"])
            d["team"] = reports.team_of(d["role"])
            d["skipping_today"] = d["skip_date"] == today
            d["last_call"] = (
                {
                    "status": last_call_status,
                    "call_date": last_call_date,
                    "source": last_call_source,
                }
                if last_call_id is not None
                else None
            )
            out.append(d)
    return out


@router.get("/{emp_id}/calls")
def employee_calls(
    emp_id: int,
    user: dict = Depends(rbac.require_any_permission("calls:read_all", "calls:read_own")),
    scope: dict = Depends(rbac.require_scope),
    conn: sqlite3.Connection = Depends(get_conn),
) -> list[dict]:
    rbac.require_employee_in_scope(conn, user, emp_id, scope=scope)
    rows = conn.execute(
        "SELECT id, execution_id, status, source, call_date, duration_seconds, processing_status FROM calls "
        "WHERE employee_id = ? ORDER BY id DESC", (emp_id,)
    ).fetchall()
    return [dict(r) for r in rows]


@router.patch("/{emp_id}")
def edit_employee(
    emp_id: int,
    body: EmployeePatch,
    user: dict = Depends(rbac.require_permission("team:manage")),
    scope: dict = Depends(rbac.require_scope),
    conn: sqlite3.Connection = Depends(get_conn),
) -> dict:
    rbac.require_employee_in_scope(conn, user, emp_id, scope=scope)
    before = _row(conn, emp_id)
    changes = {
        k: (int(v) if isinstance(v, bool) else v)
        for k, v in body.model_dump(exclude_unset=True).items()
        if k in EDITABLE and (v is not None or k == "skip_date")
    }
    if changes:
        if "role" in changes:
            rbac.require_role_update_in_scope(
                conn,
                user,
                body.role,
                str(changes.get("name", before["name"])),
            )
        if "consent" in changes:
            changes["consent_updated_at"] = "now"
        assignments = ", ".join(f"{k} = datetime('now')" if k == "consent_updated_at" else f"{k} = ?" for k in changes)
        values = [v for k, v in changes.items() if k != "consent_updated_at"]
        conn.execute(f"UPDATE employees SET {assignments} WHERE id = ?", (*values, emp_id))
        if "consent" in changes and bool(changes["consent"]) != before["consent"]:
            privacy.audit(conn, user["name"], "consent_granted" if changes["consent"] else "consent_withdrawn", "employee", emp_id)
        conn.commit()
    return _row(conn, emp_id)


@router.post("/{emp_id}/skip-today")
def skip_today(
    emp_id: int,
    user: dict = Depends(rbac.require_permission("calls:initiate")),
    scope: dict = Depends(rbac.require_scope),
    conn: sqlite3.Connection = Depends(get_conn),
) -> dict:
    """Mark today as skipped: no call is placed and the person is not counted as missing."""
    rbac.require_employee_in_scope(conn, user, emp_id, scope=scope)
    _row(conn, emp_id)
    conn.execute("UPDATE employees SET skip_date = ? WHERE id = ?", (today_ist(), emp_id))
    privacy.audit(conn, user["name"], "skip_today", "employee", emp_id)
    conn.commit()
    return _row(conn, emp_id)
