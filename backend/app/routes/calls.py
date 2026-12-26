"""Call operations: initiate, history, detail (conversation explorer), sync, context preview."""
from __future__ import annotations

import json
import logging
import sqlite3

import httpx
from fastapi import APIRouter, Depends, HTTPException

from .. import config
from ..config import today_ist
from ..db import get_conn
from ..schemas import CallInitiate
from ..services import bolna_client, privacy, rbac, webhooks

log = logging.getLogger("standly.calls")
router = APIRouter(prefix="/api/calls", tags=["calls"])

CALL_COLUMNS = """c.id, c.employee_id, e.name AS employee_name, c.execution_id, c.status, c.provider_status, c.source,
                  c.call_date, c.duration_seconds, c.error, c.processing_status, c.processing_error,
                  c.last_synced_at, c.updated_at, c.created_at, c.transcript_purged_at,
                  c.transcript IS NOT NULL AS has_transcript,
                  u.update_id AS update_id"""
CALL_FROM = """FROM calls c
               JOIN employees e ON e.id = c.employee_id
               LEFT JOIN (
                   SELECT call_id, MIN(id) AS update_id
                   FROM updates
                   WHERE call_id IS NOT NULL
                   GROUP BY call_id
               ) u ON u.call_id = c.id"""
CALL_DETAIL_FROM = """FROM calls c
                      JOIN employees e ON e.id = c.employee_id
                      LEFT JOIN (
                          SELECT call_id, MIN(id) AS update_id
                          FROM updates
                          WHERE call_id = ?
                          GROUP BY call_id
                      ) u ON u.call_id = c.id"""
RETRYABLE = ("failed", "no_answer", "busy", "no_response")


def _require_call_read(user: dict) -> None:
    if not rbac.has_permission(user, "calls:read_all") and not rbac.has_permission(user, "calls:read_own"):
        raise HTTPException(403, f'Forbidden: role "{user["role"]["label"]}" lacks permission "calls:read_all" or "calls:read_own"')


def _shape(row: sqlite3.Row) -> dict:
    d = dict(row)
    d["has_transcript"] = bool(d["has_transcript"])
    d["is_simulated"] = d["source"] != "live"
    d["retry_eligible"] = d["status"] in RETRYABLE and d["call_date"] == today_ist()
    return d


@router.post("/initiate", status_code=201)
def initiate(
    body: CallInitiate,
    user: dict = Depends(rbac.require_permission("calls:initiate")),
    conn: sqlite3.Connection = Depends(get_conn),
) -> dict:
    directory = rbac.build_directory(conn, user)
    if body.employee_id not in directory["allowedBackendIds"]:
        raise HTTPException(403, f'Forbidden: role "{user["role"]["label"]}" cannot initiate calls for employee {body.employee_id}')
    try:
        result = bolna_client.initiate_call(conn, body.employee_id)
    except LookupError as exc:
        raise HTTPException(404, str(exc)) from exc
    except bolna_client.CallNotAllowed as exc:
        raise HTTPException(409, str(exc)) from exc
    except (bolna_client.BolnaRequestError, httpx.HTTPError) as exc:
        log.warning(
            "call initiation failed employee_id=%s error_type=%s error=%s",
            body.employee_id, type(exc).__name__, exc,
        )
        raise HTTPException(502, "voice provider request failed") from exc
    privacy.audit(conn, user["name"], "call_initiated", "call", result["call_id"], result["source"])
    conn.commit()
    return result


@router.get("")
def history(
    date: str | None = None,
    user: dict = Depends(rbac.require_session),
    conn: sqlite3.Connection = Depends(get_conn),
) -> list[dict]:
    _require_call_read(user)
    sql = f"SELECT {CALL_COLUMNS} {CALL_FROM}"
    params: tuple = ()
    if date:
        sql += " WHERE c.call_date = ?"
        params = (date,)
    rows = conn.execute(sql + " ORDER BY c.id DESC", params).fetchall()
    allowed_ids = rbac.build_directory(conn, user)["allowedBackendIds"]
    return [_shape(r) for r in rows if int(r["employee_id"]) in allowed_ids]


@router.post("/sync")
def sync_calls(user: dict = Depends(rbac.require_session), conn: sqlite3.Connection = Depends(get_conn)) -> dict:
    """Recover from missed webhooks by pulling execution state from Bolna (live calls only)."""
    _require_call_read(user)
    directory = rbac.build_directory(conn, user)
    return bolna_client.sync_pending_calls(conn, allowed_employee_ids=directory["allowedBackendIds"])


@router.get("/context/{employee_id}")
def context_preview(employee_id: int, user: dict = Depends(rbac.require_permission("calls:initiate")),
                    conn: sqlite3.Connection = Depends(get_conn)) -> dict:
    """Exactly what the next call would send to Bolna as `user_data` (nothing is sent by this request)."""
    if employee_id not in rbac.build_directory(conn, user)["allowedBackendIds"]:
        raise HTTPException(404, "employee not found")
    ctx = bolna_client.build_context(conn, employee_id, today_ist())
    ctx.pop("_action_ids", None)
    return {"as_of": today_ist(), "live": config.settings.bolna_live, "user_data": ctx}


@router.get("/{call_id}")
def call_detail(
    call_id: int,
    user: dict = Depends(rbac.require_session),
    conn: sqlite3.Connection = Depends(get_conn),
) -> dict:
    _require_call_read(user)
    row = conn.execute(f"SELECT {CALL_COLUMNS}, c.transcript {CALL_DETAIL_FROM} "
                       "WHERE c.id = ?", (call_id, call_id)).fetchone()
    if row is None:
        raise HTTPException(404, "call not found")
    if int(row["employee_id"]) not in rbac.build_directory(conn, user)["allowedBackendIds"]:
        raise HTTPException(403, f'Forbidden: role "{user["role"]["label"]}" cannot view call #{call_id}')
    # Recover a missed webhook for a live call that is still pending locally (bounded fast check).
    if row["status"] in bolna_client.PENDING_STATUSES and row["source"] == "live" and config.settings.bolna_live:
        try:
            bolna_client.sync_call(
                conn,
                row,
                timeout=config.settings.bolna_detail_sync_timeout,
                max_retries=0,
            )
            row = conn.execute(f"SELECT {CALL_COLUMNS}, c.transcript {CALL_DETAIL_FROM} "
                               "WHERE c.id = ?", (call_id, call_id)).fetchone()
        except (bolna_client.BolnaRequestError, httpx.HTTPError, ValueError) as exc:
            log.warning(
                "call detail sync skipped call_id=%s execution_id=%s error_type=%s error=%s",
                call_id, row["execution_id"], type(exc).__name__, exc,
            )
    out = _shape(row)
    if row["transcript"]:
        privacy.audit(conn, user["name"], "transcript_viewed", "call", call_id)
        conn.commit()
    update = conn.execute("SELECT * FROM updates WHERE call_id = ?", (call_id,)).fetchone()
    if update is not None:
        u = dict(update)
        for key in ("blockers", "dependencies", "uncertain_dependencies"):
            u[key] = json.loads(u[key])
        out["update"] = u
        out["commitment_events"] = [dict(r) for r in conn.execute(
            "SELECT ce.*, c.description FROM commitment_events ce JOIN commitments c ON c.id = ce.commitment_id "
            "WHERE ce.source_update_id = ? ORDER BY ce.id", (u["id"],))]
        out["promises"] = [dict(r) for r in conn.execute(
            "SELECT p.*, b.name AS beneficiary_name FROM promises p JOIN employees b ON b.id = p.beneficiary_id "
            "WHERE p.source_update_id = ?", (u["id"],))]
        out["corrections"] = [dict(r) for r in conn.execute("SELECT * FROM corrections WHERE update_id = ? ORDER BY id", (u["id"],))]
    else:
        out["update"] = None
    out["webhook_events"] = [dict(r) for r in conn.execute(
        "SELECT event_id, provider_status, result, received_at FROM webhook_events WHERE execution_id = ? ORDER BY received_at",
        (row["execution_id"],))]
    return out


@router.post("/{call_id}/cancel")
def cancel_call(
    call_id: int,
    user: dict = Depends(rbac.require_session),
    conn: sqlite3.Connection = Depends(get_conn),
) -> dict:
    row = conn.execute(
        "SELECT c.id, c.employee_id, c.status, e.name AS employee_name "
        "FROM calls c JOIN employees e ON e.id = c.employee_id WHERE c.id = ?",
        (call_id,),
    ).fetchone()
    if row is None:
        raise HTTPException(404, "call not found")
    eid = int(row["employee_id"])
    is_owner = str(row["employee_name"]).lower() == str(user["name"]).lower() and (
        rbac.has_permission(user, "calls:read_own") or rbac.has_permission(user, "calls:read_all")
    )
    can_lead_cancel = rbac.has_permission(user, "calls:initiate") and (
        eid in rbac.build_directory(conn, user)["allowedBackendIds"]
    )
    if not is_owner and not can_lead_cancel:
        raise HTTPException(403, f'Forbidden: role "{user["role"]["label"]}" cannot cancel call #{call_id}')
    prev_status = str(row["status"])
    if prev_status in webhooks.TERMINAL:
        raise HTTPException(409, f'call #{call_id} is already in terminal status "{prev_status}"')
    conn.execute(
        "UPDATE calls SET status = 'cancelled', processing_status = 'no_update', updated_at = datetime('now') WHERE id = ?",
        (call_id,),
    )
    privacy.audit(conn, user["name"], "call_cancelled", "call", call_id, f"cancelled from {prev_status}")
    conn.commit()
    return {
        "id": call_id,
        "call_id": call_id,
        "status": "cancelled",
        "previous_status": prev_status,
        "processing_status": "no_update",
    }
