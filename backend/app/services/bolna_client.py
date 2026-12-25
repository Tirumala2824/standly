"""Outbound calling through Bolna (FR-02).

Guard rails run before any HTTP request:
  * the employee must have given consent (rule 6)
  * the employee must not have chosen "skip today"
  * current time, in the employee's timezone (IST by default), must fall inside their calling window

Without a live Bolna configuration (no BOLNA_API_KEY, or STANDLY_MODE=demo) the client never contacts
Bolna: a call row is created with status 'dry_run' and source 'simulated', so the pipeline can be
demonstrated offline and nobody mistakes it for a real call.

Endpoints follow Bolna's public API: POST /call (agent_id, recipient_phone_number, user_data) and
GET /executions/{id} (docs.bolna.ai, checked Dec 2026).
"""
from __future__ import annotations

import json
import re
import sqlite3
import uuid
from datetime import datetime, time
from typing import Any

import httpx

from .. import config
from ..config import IST_TZ, _tz, now_ist
from . import actions as action_svc
from . import broker
from . import commitments as commit_svc

SCRUM_QUESTIONS = [
    "What did you complete yesterday?",
    "What are you planning to work on today?",
    "Are you facing any blockers?",
]
OPEN_STATES = ("open", "in_progress", "delayed")
PENDING_STATUSES = ("queued", "scheduled", "rescheduled", "initiated", "ringing", "in_progress", "disconnected")


class CallNotAllowed(Exception):
    """Consent, skip-today, calling-window, or non-dialable placeholder rule blocked the call."""


class BolnaRequestError(Exception):
    """Bolna API rejected the call request or returned an HTTP error."""


def is_dialable_phone(phone: str) -> bool:
    return bool(re.fullmatch(r"\+\d{6,15}", phone.strip()))


def within_window(now: datetime, start: str, end: str, tz_name: str = config.TIMEZONE) -> bool:
    tz = _tz(tz_name) if tz_name else IST_TZ
    local = now.astimezone(tz) if now.tzinfo else now.replace(tzinfo=IST_TZ).astimezone(tz)
    t = local.time()
    return time.fromisoformat(start) <= t <= time.fromisoformat(end)


def build_context(conn: sqlite3.Connection, employee_id: int, as_of: str) -> dict[str, Any]:
    """Dynamic per-employee context passed to the Bolna agent as `user_data`.

    Only work content: open commitments, last blockers, what teammates are waiting on (a short
    subject, never a quote), approved follow-up questions and approved relays.
    """
    emp = conn.execute("SELECT name, role, language FROM employees WHERE id = ?", (employee_id,)).fetchone()
    open_items = [
        c for c in commit_svc.list_commitments(conn, as_of, employee_id) if c["effective_status"] in OPEN_STATES
    ]
    last = conn.execute(
        "SELECT blockers FROM updates WHERE employee_id = ? AND update_date <= ? ORDER BY update_date DESC, id DESC LIMIT 1",
        (employee_id, as_of),
    ).fetchone()
    additions = broker.call_context_additions(conn, employee_id, as_of)
    return {
        "employee_name": emp["name"],
        "role": emp["role"],
        "language": emp["language"],
        "previous_commitments": [
            {
                "description": c["description"],
                "expected_date": c["expected_date"],
                "status": c["effective_status"],
                "blocker": c["blocker"],
            }
            for c in open_items
        ],
        "last_reported_blockers": json.loads(last["blockers"]) if last else [],
        "scrum_questions": SCRUM_QUESTIONS,
        **{k: v for k, v in additions.items() if not k.startswith("_")},
        "_action_ids": additions["_action_ids"],
    }


def check_allowed(emp: sqlite3.Row, now: datetime) -> None:
    if not emp["consent"]:
        raise CallNotAllowed("employee has not given consent to be called")
    if emp["skip_date"] and emp["skip_date"] == now.astimezone(IST_TZ).date().isoformat():
        raise CallNotAllowed("employee asked to skip today's call")
    tz_name = emp["timezone"] or config.TIMEZONE
    if not within_window(now, emp["calling_window_start"], emp["calling_window_end"], tz_name):
        raise CallNotAllowed(
            f"outside calling window {emp['calling_window_start']}-{emp['calling_window_end']} ({tz_name})"
        )


def initiate_call(
    conn: sqlite3.Connection,
    employee_id: int,
    now: datetime | None = None,
    client: httpx.Client | None = None,
) -> dict[str, Any]:
    emp = conn.execute("SELECT * FROM employees WHERE id = ?", (employee_id,)).fetchone()
    if emp is None:
        raise LookupError(f"employee {employee_id} not found")
    now = now or now_ist()
    check_allowed(emp, now)

    call_date = now.astimezone(IST_TZ).date().isoformat()
    context = build_context(conn, employee_id, call_date)
    action_ids = context.pop("_action_ids", [])

    if not config.settings.bolna_live:
        execution_id = f"dry-{uuid.uuid4().hex[:12]}"
        status, source = "dry_run", "simulated"
    else:
        if not is_dialable_phone(emp["phone"]):
            raise CallNotAllowed(
                f"phone '{emp['phone']}' is a masked placeholder or invalid E.164 number; add a real consented test number to place a live call"
            )
        payload: dict[str, Any] = {
            "agent_id": config.settings.bolna_agent_id,
            "recipient_phone_number": emp["phone"],
            "user_data": context,
        }
        if config.settings.bolna_from_number:
            payload["from_phone_number"] = config.settings.bolna_from_number
        headers = {"Authorization": f"Bearer {config.settings.bolna_api_key}"}
        url = f"{config.settings.bolna_base_url.rstrip('/')}/call"
        owns_client = client is None
        http = client or httpx.Client(timeout=15.0)
        try:
            resp = http.post(url, json=payload, headers=headers)
            if resp.status_code >= 400:
                detail = resp.text[:300]
                try:
                    err_json = resp.json()
                    detail = str(err_json.get("detail") or err_json.get("message") or err_json.get("error") or detail)
                except ValueError:
                    pass
                raise BolnaRequestError(f"Bolna rejected call ({resp.status_code}): {detail}")
            body = resp.json()
        finally:
            if owns_client:
                http.close()
        execution_id = str(body.get("execution_id") or body.get("id"))
        status, source = "queued", "live"

    cur = conn.execute(
        "INSERT INTO calls (employee_id, execution_id, status, source, call_date, updated_at) "
        "VALUES (?, ?, ?, ?, ?, datetime('now'))",
        (employee_id, execution_id, status, source, call_date),
    )
    assert cur.lastrowid is not None
    call_id = int(cur.lastrowid)
    action_svc.mark_delivered(conn, action_ids, call_id)
    conn.commit()
    return {"call_id": call_id, "execution_id": execution_id, "status": status, "source": source, "context": context}


def fetch_execution(execution_id: str, client: httpx.Client | None = None) -> dict[str, Any] | None:
    """Authoritative execution record from Bolna's Get Execution API. None if unknown to Bolna
    (or not a live execution). Raises BolnaRequestError / httpx.HTTPError on API failure."""
    if not config.settings.bolna_live or not execution_id or str(execution_id).startswith(("seed-", "dry-", "sim-")):
        return None
    headers = {"Authorization": f"Bearer {config.settings.bolna_api_key}"}
    url = f"{config.settings.bolna_base_url.rstrip('/')}/executions/{execution_id}"
    owns_client = client is None
    http = client or httpx.Client(timeout=15.0)
    try:
        resp = http.get(url, headers=headers)
        if resp.status_code == 404:
            return None
        if resp.status_code >= 400:
            raise BolnaRequestError(f"Bolna execution fetch failed ({resp.status_code}): {resp.text[:240]}")
        payload = resp.json()
    finally:
        if owns_client:
            http.close()
    return payload if isinstance(payload, dict) else None


def sync_call(
    conn: sqlite3.Connection,
    call_row: sqlite3.Row,
    client: httpx.Client | None = None,
) -> dict[str, Any]:
    """Pull status & transcript for one call directly from Bolna (recovers missed webhooks)."""
    exec_id = call_row["execution_id"]
    unchanged = {"call_id": call_row["id"], "status": call_row["status"], "updated": False}
    if not config.settings.bolna_live or not exec_id or call_row["source"] != "live":
        return unchanged

    from . import webhooks as webhook_svc

    payload = fetch_execution(str(exec_id), client=client)
    conn.execute("UPDATE calls SET last_synced_at = datetime('now') WHERE id = ?", (call_row["id"],))
    if payload is None:
        conn.commit()
        return unchanged

    event = webhook_svc.normalize_bolna_event(payload)
    result = webhook_svc.apply_execution(conn, call_row, event, update_date=call_row["call_date"])
    conn.commit()
    new_status = conn.execute("SELECT status FROM calls WHERE id = ?", (call_row["id"],)).fetchone()["status"]
    transcript = event["transcript"]
    processed = result == "processed"
    return {
        "call_id": call_row["id"],
        "execution_id": exec_id,
        "status": new_status,
        "has_transcript": bool(transcript),
        "processed_update": processed,
        "updated": new_status != call_row["status"] or processed or bool(transcript and not call_row["transcript"]),
    }


def sync_pending_calls(
    conn: sqlite3.Connection,
    allowed_employee_ids: set[int] | None = None,
    client: httpx.Client | None = None,
) -> dict[str, Any]:
    """Sync every live call that is still pending or lacks a processed update."""
    if not config.settings.bolna_live:
        return {"synced": 0, "updated": 0, "results": [], "mode": "simulated"}

    rows = conn.execute(
        """SELECT * FROM calls
           WHERE execution_id IS NOT NULL AND source = 'live'
             AND (status IN ('queued', 'scheduled', 'rescheduled', 'initiated', 'ringing', 'in_progress', 'disconnected')
                  OR (status = 'completed' AND processing_status IN ('pending', 'failed')))
           ORDER BY id DESC"""
    ).fetchall()
    if allowed_employee_ids is not None:
        rows = [r for r in rows if int(r["employee_id"]) in allowed_employee_ids]

    results = []
    updated = 0
    for r in rows:
        try:
            res = sync_call(conn, r, client=client)
            results.append(res)
            if res.get("updated"):
                updated += 1
        except (BolnaRequestError, httpx.HTTPError) as exc:
            conn.execute("UPDATE calls SET processing_error = ? WHERE id = ?", (str(exc)[:200], r["id"]))
            conn.commit()
            results.append({"call_id": r["id"], "execution_id": r["execution_id"], "error": str(exc), "updated": False})
    return {"synced": len(results), "updated": updated, "results": results, "mode": "live"}
