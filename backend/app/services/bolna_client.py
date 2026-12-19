"""Outbound calling through Bolna (FR-02).

Guard rails run before any HTTP request:
  * employee must have given consent
  * current time (IST) must fall inside the employee's calling window

Without BOLNA_API_KEY the client runs in dry-run mode: a call row is created with
status 'dry_run', so the full pipeline can be demonstrated offline.

The endpoint path and payload follow Bolna's public call API shape. Confirm both against
Bolna's current docs during M1 (see docs/WORKFLOW.md).
"""
from __future__ import annotations

import json
import sqlite3
import uuid
from datetime import datetime, time
from typing import Any

import httpx

from .. import config
from ..config import TIMEZONE, now_ist
from . import commitments as commit_svc
from zoneinfo import ZoneInfo

SCRUM_QUESTIONS = [
    "What did you complete yesterday?",
    "What are you planning to work on today?",
    "Are you facing any blockers?",
]
OPEN_STATES = ("open", "in_progress", "delayed")


class CallNotAllowed(Exception):
    """Consent or calling-window rule blocked the call."""


def within_window(now: datetime, start: str, end: str) -> bool:
    local = now.astimezone(ZoneInfo(TIMEZONE)) if now.tzinfo else now.replace(tzinfo=ZoneInfo(TIMEZONE))
    t = local.time()
    return time.fromisoformat(start) <= t <= time.fromisoformat(end)


def build_context(conn: sqlite3.Connection, employee_id: int, as_of: str) -> dict[str, Any]:
    emp = conn.execute("SELECT name, role FROM employees WHERE id = ?", (employee_id,)).fetchone()
    open_items = [
        c for c in commit_svc.list_commitments(conn, as_of, employee_id) if c["effective_status"] in OPEN_STATES
    ]
    last = conn.execute(
        "SELECT blockers FROM updates WHERE employee_id = ? ORDER BY update_date DESC, id DESC LIMIT 1",
        (employee_id,),
    ).fetchone()
    return {
        "employee_name": emp["name"],
        "role": emp["role"],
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
    }


def initiate_call(
    conn: sqlite3.Connection,
    employee_id: int,
    now: datetime | None = None,
    client: httpx.Client | None = None,
) -> dict[str, Any]:
    emp = conn.execute("SELECT * FROM employees WHERE id = ?", (employee_id,)).fetchone()
    if emp is None:
        raise LookupError(f"employee {employee_id} not found")
    if not emp["consent"]:
        raise CallNotAllowed("employee has not given consent to be called")

    now = now or now_ist()
    if not within_window(now, emp["calling_window_start"], emp["calling_window_end"]):
        raise CallNotAllowed(
            f"outside calling window {emp['calling_window_start']}-{emp['calling_window_end']} IST"
        )

    context = build_context(conn, employee_id, now.date().isoformat())

    if not config.settings.bolna_api_key:
        execution_id = f"dry-{uuid.uuid4().hex[:12]}"
        status = "dry_run"
    else:
        payload = {
            "agent_id": config.settings.bolna_agent_id,
            "recipient_phone_number": emp["phone"],
            "from_phone_number": config.settings.bolna_from_number,
            "user_data": context,
        }
        headers = {"Authorization": f"Bearer {config.settings.bolna_api_key}"}
        url = f"{config.settings.bolna_base_url.rstrip('/')}/call"
        owns_client = client is None
        http = client or httpx.Client(timeout=15.0)
        try:
            resp = http.post(url, json=payload, headers=headers)
            resp.raise_for_status()
            body = resp.json()
        finally:
            if owns_client:
                http.close()
        execution_id = str(body.get("execution_id") or body.get("id"))
        status = "queued"

    cur = conn.execute(
        "INSERT INTO calls (employee_id, execution_id, status) VALUES (?, ?, ?)",
        (employee_id, execution_id, status),
    )
    conn.commit()
    return {"call_id": cur.lastrowid, "execution_id": execution_id, "status": status, "context": context}
