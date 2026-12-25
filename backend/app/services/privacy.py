"""Privacy controls (rule 8, MVP plan §5): PII redaction, transcript retention, access audit.

* Transcripts are redacted (emails, phone numbers, long digit runs) before they are stored or sent to
  any model. Structured updates keep only work content.
* Raw transcripts are deleted after `STANDLY_TRANSCRIPT_RETENTION_DAYS` (default 30). The structured
  update and its evidence quotes remain, so insights stay traceable.
* Every transcript view, verification, consent change and export is written to `audit_log`, and an
  engineer can see who viewed their transcripts.
"""
from __future__ import annotations

import logging
import re
import sqlite3
from datetime import date, timedelta

log = logging.getLogger("standly.privacy")

EMAIL = re.compile(r"[\w.+-]+@[\w-]+\.[\w.-]+")
PHONE = re.compile(r"(?<!\w)\+?\d[\d\s().-]{7,}\d(?!\w)")
LONG_DIGITS = re.compile(r"\b\d{9,}\b")


def redact(text: str | None) -> str | None:
    if not text:
        return text
    out = EMAIL.sub("[email]", text)
    out = PHONE.sub("[phone]", out)
    return LONG_DIGITS.sub("[number]", out)


def audit(conn: sqlite3.Connection, actor: str, action: str, target_type: str, target_id: str | int | None,
          detail: str | None = None) -> None:
    conn.execute(
        "INSERT INTO audit_log (actor, action, target_type, target_id, detail) VALUES (?, ?, ?, ?, ?)",
        (actor, action, target_type, None if target_id is None else str(target_id), detail),
    )
    conn.commit()


def transcript_views(conn: sqlite3.Connection, employee_id: int) -> list[dict]:
    rows = conn.execute(
        """SELECT a.actor, a.created_at, a.target_id AS call_id FROM audit_log a
           JOIN calls c ON CAST(a.target_id AS INTEGER) = c.id
           WHERE a.action = 'transcript_viewed' AND a.target_type = 'call' AND c.employee_id = ?
           ORDER BY a.id DESC""",
        (employee_id,),
    ).fetchall()
    return [dict(r) for r in rows]


def purge_transcripts(conn: sqlite3.Connection, today: str, retention_days: int) -> int:
    """Delete raw transcripts older than the retention window. Returns how many were purged."""
    cutoff = (date.fromisoformat(today) - timedelta(days=retention_days)).isoformat()
    cur = conn.execute(
        """UPDATE calls SET transcript = NULL, transcript_purged_at = datetime('now')
           WHERE transcript IS NOT NULL AND COALESCE(call_date, date(created_at)) < ?""",
        (cutoff,),
    )
    conn.commit()
    if cur.rowcount:
        log.info("purged %d transcripts older than %s", cur.rowcount, cutoff)
    return cur.rowcount
