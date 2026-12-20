import sqlite3

from fastapi import APIRouter, Depends, HTTPException

from ..db import get_conn
from ..schemas import EmployeeIn, EmployeePatch
from ..services import rbac

router = APIRouter(prefix="/api/employees", tags=["employees"])
EDITABLE = {"name", "phone", "role", "consent", "calling_window_start", "calling_window_end"}


def _row(conn: sqlite3.Connection, emp_id: int) -> dict:
    row = conn.execute("SELECT * FROM employees WHERE id = ?", (emp_id,)).fetchone()
    if row is None:
        raise HTTPException(404, "employee not found")
    d = dict(row)
    d["consent"] = bool(d["consent"])
    return d


@router.post("", status_code=201)
def create_employee(
    body: EmployeeIn,
    _: dict = Depends(rbac.require_permission("team:manage")),
    conn: sqlite3.Connection = Depends(get_conn),
) -> dict:
    try:
        cur = conn.execute(
            """INSERT INTO employees (team_id, name, phone, role, consent, calling_window_start, calling_window_end)
               VALUES (?, ?, ?, ?, ?, ?, ?)""",
            (
                body.team_id,
                body.name,
                body.phone,
                body.role,
                int(body.consent),
                body.calling_window_start,
                body.calling_window_end,
            ),
        )
    except sqlite3.IntegrityError as exc:
        raise HTTPException(409, "phone already registered") from exc
    conn.commit()
    return _row(conn, int(cur.lastrowid))


@router.get("")
def list_employees(
    user: dict = Depends(rbac.require_session),
    conn: sqlite3.Connection = Depends(get_conn),
) -> list[dict]:
    directory = rbac.build_directory(conn, user)
    allowed_ids = directory["allowedBackendIds"]
    rows = conn.execute("SELECT * FROM employees ORDER BY id").fetchall()
    return [dict(r, consent=bool(r["consent"])) for r in rows if int(r["id"]) in allowed_ids]


@router.patch("/{emp_id}")
def edit_employee(
    emp_id: int,
    body: EmployeePatch,
    _: dict = Depends(rbac.require_permission("team:manage")),
    conn: sqlite3.Connection = Depends(get_conn),
) -> dict:
    _row(conn, emp_id)
    changes = {
        k: (int(v) if isinstance(v, bool) else v)
        for k, v in body.model_dump(exclude_none=True).items()
        if k in EDITABLE
    }
    if changes:
        assignments = ", ".join(f"{k} = ?" for k in changes)
        conn.execute(f"UPDATE employees SET {assignments} WHERE id = ?", (*changes.values(), emp_id))
        conn.commit()
    return _row(conn, emp_id)
