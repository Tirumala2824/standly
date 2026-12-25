"""Demo endpoints: status for every mode; reset and simulate only in STANDLY_MODE=demo."""
from __future__ import annotations

import sqlite3

from fastapi import APIRouter, Depends, HTTPException

from .. import config, seed
from ..config import now_ist
from ..db import get_conn
from ..schemas import SimulateCallIn
from ..services import demo, privacy, rbac

router = APIRouter(prefix="/api/demo", tags=["demo"])


@router.get("/status")
def demo_status(user: dict = Depends(rbac.require_session)) -> dict:
    s = config.settings
    return {
        "mode": s.mode,
        "is_demo": s.is_demo,
        "clock": now_ist().isoformat(),
        "clock_pinned": bool(s.is_demo and s.demo_now),
        "bolna_live": s.bolna_live,
        "scenarios": [
            {k: v for k, v in sc.items() if k != "transcript"} | {"lines": len(sc["transcript"])}
            for sc in demo.scenarios()
        ] if s.is_demo else [],
    }


@router.get("/scenarios/{scenario_id}")
def demo_scenario(scenario_id: str, user: dict = Depends(rbac.require_session)) -> dict:
    try:
        demo.require_demo()
    except demo.DemoDisabled as exc:
        raise HTTPException(404, str(exc)) from exc
    found = next((s for s in demo.scenarios() if s["id"] == scenario_id), None)
    if found is None:
        raise HTTPException(404, "scenario not found")
    return found


@router.post("/simulate-call", status_code=201)
def simulate_call(body: SimulateCallIn, user: dict = Depends(rbac.require_permission("calls:initiate")),
                  conn: sqlite3.Connection = Depends(get_conn)) -> dict:
    try:
        demo.require_demo()
    except demo.DemoDisabled as exc:
        raise HTTPException(404, str(exc)) from exc
    if body.employee_id not in rbac.build_directory(conn, user)["allowedBackendIds"]:
        raise HTTPException(404, "employee not found")
    lines, duration = body.transcript, 60
    if body.scenario_id:
        sc = next((s for s in demo.scenarios() if s["id"] == body.scenario_id), None)
        if sc is None:
            raise HTTPException(404, "scenario not found")
        lines, duration = sc["transcript"], int(sc.get("duration_seconds", 60))
    if not lines:
        raise HTTPException(422, "give a scenario_id or transcript lines")
    try:
        result = demo.simulate_call(conn, body.employee_id, lines, duration)
    except demo.bolna_client.CallNotAllowed as exc:
        raise HTTPException(409, str(exc)) from exc
    privacy.audit(conn, user["name"], "demo_call_simulated", "call", result["call_id"], body.scenario_id)
    conn.commit()
    return result


@router.post("/reset")
def reset(user: dict = Depends(rbac.require_permission("commitments:verify")),
          conn: sqlite3.Connection = Depends(get_conn)) -> dict:
    try:
        demo.require_demo()
    except demo.DemoDisabled as exc:
        raise HTTPException(404, str(exc)) from exc
    result = seed.reset(conn)
    return {"reset": True, **result, "clock": now_ist().isoformat()}
