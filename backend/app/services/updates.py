"""Persist a structured update and run the commitment memory pass over it.

Shared by the webhook path (live calls) and the seed loader, so both behave identically.
"""
from __future__ import annotations

import json
import sqlite3

from ..schemas import ExtractedUpdate
from . import commitments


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
    update_id = int(cur.lastrowid)
    # Follow-up first, so today's plan is not matched against itself.
    ambiguous = commitments.apply_followup(
        conn, employee_id, update_id, ext.previous_commitment_status, ext.blockers, update_date,
        yesterday=ext.yesterday_update, plan=ext.today_plan,
    )
    if ambiguous:
        note = (
            f"Follow-up reported '{ext.previous_commitment_status}' but did not name a specific open "
            "commitment; commitments left unchanged for review."
        )
        conn.execute(
            "UPDATE updates SET notes = CASE WHEN notes IS NULL OR notes = '' THEN ? ELSE notes || ' | ' || ? END "
            "WHERE id = ?",
            (note, note, update_id),
        )
    commitments.create_from_update(conn, employee_id, update_id, ext.today_plan, ext.expected_date)
    return update_id
