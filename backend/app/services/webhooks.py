"""Bolna webhook ingestion (FR-02, FR-04, NFR: signed + deduplicated).

Flow: verify HMAC -> dedupe by event id -> match call -> store transcript ->
extract structured update -> record update and run commitment memory. All writes share
one transaction, so a failed extraction does not mark the event as consumed.
"""
from __future__ import annotations

import hashlib
import hmac
import json
import sqlite3
from typing import Any

from ..config import today_ist
from ..schemas import ExtractedUpdate
from . import extraction
from .updates import record_update

STATUS_MAP = {
    "completed": "completed",
    "call-disconnected": "completed",
    "ended": "completed",
    "failed": "failed",
    "canceled": "failed",
    "no-answer": "no_answer",
    "busy": "busy",
}


class WebhookError(Exception):
    """Bad signature or malformed payload."""


def verify_signature(secret: str | None, body: bytes, signature: str | None) -> bool:
    if not secret or not signature:
        return False
    expected = hmac.new(secret.encode(), body, hashlib.sha256).hexdigest()
    return hmac.compare_digest(expected, signature.removeprefix("sha256="))


def normalize_bolna_event(payload: dict[str, Any]) -> dict[str, Any]:
    """Single adapter for Bolna's event shape. Accepts several key names; pin to the real
    payload once captured as a fixture in tests/fixtures/."""
    data = payload.get("data") if isinstance(payload.get("data"), dict) else payload
    raw_status = str(data.get("status") or payload.get("status") or "").lower()
    transcript = data.get("transcript") or data.get("transcription") or payload.get("transcript")
    if isinstance(transcript, list):
        transcript = "\n".join(
            f"{t.get('role', 'user')}: {t.get('text') or t.get('content', '')}" for t in transcript if isinstance(t, dict)
        )
    return {
        "event_id": payload.get("event_id") or data.get("event_id"),
        "execution_id": data.get("execution_id") or data.get("id") or payload.get("execution_id"),
        "status": STATUS_MAP.get(raw_status, raw_status or "unknown"),
        "transcript": transcript,
    }


def process_transcript(
    conn: sqlite3.Connection,
    call: sqlite3.Row,
    transcript: str,
    update_date: str | None = None,
    llm: extraction.LLMFn | None = None,
) -> int:
    emp = conn.execute("SELECT name FROM employees WHERE id = ?", (call["employee_id"],)).fetchone()
    team_names = [r["name"] for r in conn.execute("SELECT name FROM employees WHERE team_id = (SELECT team_id FROM employees WHERE id = ?)", (call["employee_id"],))]
    ext, method = extraction.extract_update(transcript, emp["name"], team_names, llm=llm)
    return record_update(
        conn,
        call["employee_id"],
        update_date or today_ist(),
        ext,
        call_id=call["id"],
        method=method,
    )


def ingest_event(
    conn: sqlite3.Connection,
    body: bytes,
    signature: str | None,
    secret: str | None,
    llm: extraction.LLMFn | None = None,
    update_date: str | None = None,
) -> str:
    """Returns one of: processed | duplicate | unknown_call | ignored."""
    if not verify_signature(secret, body, signature):
        raise WebhookError("invalid or missing signature")
    try:
        payload = json.loads(body)
    except json.JSONDecodeError as exc:
        raise WebhookError("payload is not JSON") from exc
    if not isinstance(payload, dict):
        raise WebhookError("payload must be an object")

    event = normalize_bolna_event(payload)
    event_id = event["event_id"] or hashlib.sha256(body).hexdigest()

    try:
        conn.execute("INSERT INTO webhook_events (event_id) VALUES (?)", (str(event_id),))
        call = conn.execute("SELECT * FROM calls WHERE execution_id = ?", (event["execution_id"],)).fetchone()
        if call is None:
            conn.commit()
            return "unknown_call"

        conn.execute(
            "UPDATE calls SET status = ?, transcript = COALESCE(?, transcript) WHERE id = ?",
            (event["status"], event["transcript"], call["id"]),
        )
        result = "ignored"
        if event["status"] == "completed" and event["transcript"]:
            process_transcript(conn, call, event["transcript"], update_date=update_date, llm=llm)
            result = "processed"
        conn.commit()
        return result
    except sqlite3.IntegrityError:
        conn.rollback()
        return "duplicate"
    except Exception:
        conn.rollback()
        raise
