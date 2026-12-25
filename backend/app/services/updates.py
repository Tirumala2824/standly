"""Persist a structured update and run commitment memory and the promise pass over it.

Shared by the webhook path (live and simulated calls) and the seed loader, so all behave identically.
"""
from __future__ import annotations

import json
import sqlite3

from ..schemas import ExtractedUpdate
from . import broker, commitments, reports


def _append_note(conn: sqlite3.Connection, update_id: int, note: str) -> None:
    conn.execute(
        "UPDATE updates SET notes = CASE WHEN notes IS NULL OR notes = '' THEN ? ELSE notes || ' | ' || ? END "
        "WHERE id = ?",
        (note, note, update_id),
    )


def record_update(
    conn: sqlite3.Connection,
    employee_id: int,
    update_date: str,
    ext: ExtractedUpdate,
    call_id: int | None = None,
    method: str = "rules",
) -> int:
    cur = conn.execute(
        """
        INSERT INTO updates (employee_id, call_id, update_date, yesterday_update, previous_commitment_status,
                             today_plan, blockers, dependencies, uncertain_dependencies, expected_date, notes,
                             extraction_method)
        VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
        """,
        (
            employee_id,
            call_id,
            update_date,
            ext.yesterday_update,
            ext.previous_commitment_status,
            ext.today_plan,
            json.dumps(ext.blockers),
            json.dumps(ext.dependencies),
            json.dumps(ext.uncertain_dependencies),
            ext.expected_date,
            ext.notes,
            method,
        ),
    )
    assert cur.lastrowid is not None
    update_id = int(cur.lastrowid)
    # Follow-up first, so today's plan is not matched against itself.
    result = commitments.apply_followup(conn, employee_id, update_id, ext, update_date)
    for note in result.notes:
        _append_note(conn, update_id, note)
    commitments.create_from_update(conn, employee_id, update_id, ext.today_plan, ext.expected_date, update_date)
    broker.record_promises(conn, employee_id, update_id, ext, update_date)
    reports.sync_insights(conn, update_date)
    return update_id
