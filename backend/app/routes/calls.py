import sqlite3

import httpx
from fastapi import APIRouter, Depends, HTTPException

from ..db import get_conn
from ..schemas import CallInitiate
from ..services import bolna_client, rbac

router = APIRouter(prefix="/api/calls", tags=["calls"])


@router.post("/initiate", status_code=201)
def initiate(
    body: CallInitiate,
    user: dict = Depends(rbac.require_permission("calls:initiate")),
    conn: sqlite3.Connection = Depends(get_conn),
) -> dict:
    directory = rbac.build_directory(conn, user)
    if body.employee_id not in directory["allowedBackendIds"]:
        raise HTTPException(
            403,
            f'Forbidden: role "{user["role"]["label"]}" cannot initiate calls for employee {body.employee_id}',
        )
    try:
        return bolna_client.initiate_call(conn, body.employee_id)
    except LookupError as exc:
        raise HTTPException(404, str(exc)) from exc
    except bolna_client.CallNotAllowed as exc:
        raise HTTPException(409, str(exc)) from exc
    except bolna_client.BolnaRequestError as exc:
        raise HTTPException(502, str(exc)) from exc
    except httpx.HTTPError as exc:
        raise HTTPException(502, f"Bolna request failed: {exc}") from exc


@router.get("")
def history(
    user: dict = Depends(rbac.require_session),
    conn: sqlite3.Connection = Depends(get_conn),
) -> list[dict]:
    can_all = rbac.has_permission(user, "calls:read_all")
    can_own = rbac.has_permission(user, "calls:read_own")
    if not can_all and not can_own:
        raise HTTPException(
            403,
            f'Forbidden: role "{user["role"]["label"]}" lacks permission "calls:read_all" or "calls:read_own"',
        )
    rows = conn.execute(
        """SELECT c.id, c.employee_id, e.name AS employee_name, c.execution_id, c.status, c.created_at,
                  c.transcript IS NOT NULL AS has_transcript
           FROM calls c JOIN employees e ON e.id = c.employee_id ORDER BY c.id DESC"""
    ).fetchall()
    if can_all:
        return [dict(r, has_transcript=bool(r["has_transcript"])) for r in rows]
    directory = rbac.build_directory(conn, user)
    allowed_ids = directory["allowedBackendIds"]
    return [
        dict(r, has_transcript=bool(r["has_transcript"]))
        for r in rows
        if int(r["employee_id"]) in allowed_ids
    ]


@router.post("/sync")
def sync_calls(
    user: dict = Depends(rbac.require_session),
    conn: sqlite3.Connection = Depends(get_conn),
) -> dict:
    can_all = rbac.has_permission(user, "calls:read_all")
    can_own = rbac.has_permission(user, "calls:read_own")
    if not can_all and not can_own:
        raise HTTPException(403, f'Forbidden: role "{user["role"]["label"]}" cannot sync calls')
    if can_all:
        return bolna_client.sync_pending_calls(conn)
    directory = rbac.build_directory(conn, user)
    return bolna_client.sync_pending_calls(conn, allowed_employee_ids=directory["allowedBackendIds"])


@router.get("/{call_id}")
def call_detail(
    call_id: int,
    user: dict = Depends(rbac.require_session),
    conn: sqlite3.Connection = Depends(get_conn),
) -> dict:
    can_all = rbac.has_permission(user, "calls:read_all")
    can_own = rbac.has_permission(user, "calls:read_own")
    if not can_all and not can_own:
        raise HTTPException(
            403,
            f'Forbidden: role "{user["role"]["label"]}" lacks permission "calls:read_all" or "calls:read_own"',
        )
    row = conn.execute(
        """SELECT c.id, c.employee_id, e.name AS employee_name, c.execution_id, c.status,
                  c.transcript, c.created_at
           FROM calls c JOIN employees e ON e.id = c.employee_id WHERE c.id = ?""",
        (call_id,),
    ).fetchone()
    if row is None:
        raise HTTPException(404, "call not found")
    if not can_all:
        directory = rbac.build_directory(conn, user)
        if int(row["employee_id"]) not in directory["allowedBackendIds"]:
            raise HTTPException(403, f'Forbidden: role "{user["role"]["label"]}" cannot view call #{call_id}')
    # Opportunistically pull completed transcript from Bolna when still queued locally.
    if row["status"] in bolna_client.PENDING_STATUSES and not row["transcript"] and config_has_bolna():
        try:
            bolna_client.sync_call(conn, row)
            row = conn.execute(
                """SELECT c.id, c.employee_id, e.name AS employee_name, c.execution_id, c.status,
                          c.transcript, c.created_at
                   FROM calls c JOIN employees e ON e.id = c.employee_id WHERE c.id = ?""",
                (call_id,),
            ).fetchone()
        except (bolna_client.BolnaRequestError, httpx.HTTPError):
            pass
    return dict(row, has_transcript=bool(row["transcript"]))


def config_has_bolna() -> bool:
    from .. import config

    return bool(config.settings.bolna_api_key)
