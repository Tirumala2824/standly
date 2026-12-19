import sqlite3

import httpx
from fastapi import APIRouter, Depends, HTTPException

from ..db import get_conn
from ..schemas import CallInitiate
from ..services import bolna_client

router = APIRouter(prefix="/api/calls", tags=["calls"])


@router.post("/initiate", status_code=201)
def initiate(body: CallInitiate, conn: sqlite3.Connection = Depends(get_conn)) -> dict:
    try:
        return bolna_client.initiate_call(conn, body.employee_id)
    except LookupError as exc:
        raise HTTPException(404, str(exc)) from exc
    except bolna_client.CallNotAllowed as exc:
        raise HTTPException(409, str(exc)) from exc
    except httpx.HTTPError as exc:
        raise HTTPException(502, f"Bolna request failed: {exc}") from exc


@router.get("")
def history(conn: sqlite3.Connection = Depends(get_conn)) -> list[dict]:
    rows = conn.execute(
        """SELECT c.id, c.employee_id, e.name AS employee_name, c.execution_id, c.status, c.created_at,
                  c.transcript IS NOT NULL AS has_transcript
           FROM calls c JOIN employees e ON e.id = c.employee_id ORDER BY c.id DESC"""
    ).fetchall()
    return [dict(r, has_transcript=bool(r["has_transcript"])) for r in rows]
