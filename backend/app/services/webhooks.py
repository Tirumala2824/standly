"""Bolna webhook ingestion (FR-02, FR-04, rule 7: authenticated + deduplicated).

Flow: authenticate -> dedupe -> match call -> pull-verify (when a Bolna key is configured) ->
store transcript -> extract structured update -> record update and run commitment memory.
All writes share one transaction, so a failed step does not mark the event as consumed.

Authentication. Bolna does not HMAC-sign webhooks; it lets you add static headers and publishes
fixed source IPs. A request is accepted when it carries either
  * a valid HMAC-SHA256 of the body in `X-Standly-Signature` (for our own relays and tests), or
  * the shared secret in `X-Standly-Webhook-Secret` (set via Bolna's webhook "Add headers"),
and, when `BOLNA_WEBHOOK_ALLOWED_IPS` is set, comes from one of those IPs.
Because a static header can leak, a claimed completion is never trusted as sent: with a Bolna
key configured, the execution is re-fetched from Bolna's API and that record is used instead.
"""
from __future__ import annotations

import hashlib
import hmac
import json
import re
import sqlite3
from collections.abc import Callable, Collection
from typing import Any

from .. import config
from ..config import today_ist
from . import extraction
from .updates import record_update

SECRET_HEADER = "x-standly-webhook-secret"
SIGNATURE_HEADERS = ("x-standly-signature", "x-bolna-signature")

STATUS_MAP = {
    "completed": "completed",
    "call-disconnected": "completed",
    "ended": "completed",
    "failed": "failed",
    "canceled": "failed",
    "no-answer": "no_answer",
    "busy": "busy",
    "in-progress": "in_progress",
}
USER_TURN = re.compile(r"^\s*(user|employee|engineer)\s*:\s*\S", re.I | re.M)
ANY_TURN = re.compile(r"^\s*(user|employee|engineer|assistant|agent|standly|ai)\s*:", re.I | re.M)

FetchFn = Callable[[str], "dict[str, Any] | None"]


class WebhookError(Exception):
    """Unauthenticated or malformed payload (HTTP 401)."""


class WebhookRetry(Exception):
    """Could not verify with Bolna right now; the event was not consumed (HTTP 503)."""


def verify_signature(secret: str | None, body: bytes, signature: str | None) -> bool:
    if not secret or not signature:
        return False
    expected = hmac.new(secret.encode(), body, hashlib.sha256).hexdigest()
    return hmac.compare_digest(expected, signature.removeprefix("sha256="))


def authenticate(
    secret: str | None,
    body: bytes,
    signature: str | None,
    secret_header: str | None,
    client_ip: str | None = None,
    allowed_ips: Collection[str] = (),
) -> bool:
    if allowed_ips and client_ip not in allowed_ips:
        return False
    if verify_signature(secret, body, signature):
        return True
    return bool(secret and secret_header and hmac.compare_digest(secret.encode(), secret_header.encode()))


def client_ip(forwarded_for: str | None, peer: str | None, hops: int = 0) -> str | None:
    """Caller IP for the allowlist. `X-Forwarded-For` is only read behind `hops` trusted proxies,
    taking the entry the outermost trusted proxy appended; otherwise it is spoofable and ignored."""
    if hops <= 0:
        return peer
    parts = [p.strip() for p in (forwarded_for or "").split(",") if p.strip()]
    return parts[-hops] if len(parts) >= hops else None


def has_user_turn(transcript: str) -> bool:
    """Bolna marks unanswered or voicemail calls 'completed' too; an update needs the person to speak."""
    if USER_TURN.search(transcript):
        return True
    return bool(transcript.strip()) and not ANY_TURN.search(transcript)  # unlabelled: assume it is speech


def normalize_bolna_event(payload: dict[str, Any]) -> dict[str, Any]:
    """Single adapter for Bolna's execution shape (webhook body == Get Execution response).
    Execution id is `id`; `transcript` is a newline-separated string; `extracted_data` an object."""
    data = payload.get("data") if isinstance(payload.get("data"), dict) else payload
    raw_status = str(data.get("status") or payload.get("status") or "").lower()
    transcript = data.get("transcript") or data.get("transcription") or payload.get("transcript")
    if isinstance(transcript, list):
        transcript = "\n".join(
            f"{t.get('role', 'user')}: {t.get('text') or t.get('content', '')}" for t in transcript if isinstance(t, dict)
        )
    extracted = data.get("extracted_data")
    return {
        "event_id": payload.get("event_id") or data.get("event_id"),
        "execution_id": data.get("execution_id") or data.get("id") or payload.get("execution_id"),
        "status": STATUS_MAP.get(raw_status, raw_status or "unknown"),
        "transcript": transcript,
        "extracted_data": extracted if isinstance(extracted, dict) else None,
    }


def process_transcript(
    conn: sqlite3.Connection,
    call: sqlite3.Row,
    transcript: str,
    update_date: str | None = None,
    llm: extraction.LLMFn | None = None,
    extracted_data: dict[str, Any] | None = None,
) -> int:
    emp = conn.execute("SELECT name FROM employees WHERE id = ?", (call["employee_id"],)).fetchone()
    team_names = [r["name"] for r in conn.execute("SELECT name FROM employees WHERE team_id = (SELECT team_id FROM employees WHERE id = ?)", (call["employee_id"],))]
    structured = extraction.from_bolna(extracted_data, config.settings.bolna_extraction_category)
    ext, method = extraction.extract_update(transcript, emp["name"], team_names, llm=llm, structured=structured)
    return record_update(
        conn,
        call["employee_id"],
        update_date or today_ist(),
        ext,
        call_id=call["id"],
        method=method,
    )


def apply_execution(
    conn: sqlite3.Connection,
    call: sqlite3.Row,
    event: dict[str, Any],
    update_date: str | None = None,
    llm: extraction.LLMFn | None = None,
) -> str:
    """Write a normalized execution onto its call. Shared by webhooks and `/api/calls/sync`.
    Returns processed | ignored | already_processed. Does not commit."""
    status, transcript = event["status"], event["transcript"]
    if status == "completed" and transcript and not has_user_turn(transcript):
        status = "no_response"
    conn.execute(
        "UPDATE calls SET status = ?, transcript = COALESCE(?, transcript) WHERE id = ?",
        (status, transcript, call["id"]),
    )
    if status != "completed" or not transcript:
        return "ignored"
    if conn.execute("SELECT 1 FROM updates WHERE call_id = ?", (call["id"],)).fetchone():
        return "already_processed"
    process_transcript(conn, call, transcript, update_date=update_date, llm=llm, extracted_data=event["extracted_data"])
    return "processed"


def ingest_event(
    conn: sqlite3.Connection,
    body: bytes,
    signature: str | None,
    secret: str | None,
    llm: extraction.LLMFn | None = None,
    update_date: str | None = None,
    *,
    secret_header: str | None = None,
    client_ip: str | None = None,
    allowed_ips: Collection[str] = (),
    fetch: FetchFn | None = None,
) -> str:
    """Returns one of: processed | duplicate | unknown_call | ignored | already_processed | unverified."""
    if not authenticate(secret, body, signature, secret_header, client_ip, allowed_ips):
        raise WebhookError("invalid or missing webhook credentials")
    try:
        payload = json.loads(body)
    except json.JSONDecodeError as exc:
        raise WebhookError("payload is not JSON") from exc
    if not isinstance(payload, dict):
        raise WebhookError("payload must be an object")

    event = normalize_bolna_event(payload)
    # Bolna sends one webhook per status change and no event id, so (execution, status) is the event.
    if event["event_id"]:
        event_key = str(event["event_id"])
    elif event["execution_id"]:
        event_key = f"{event['execution_id']}:{event['status']}"
    else:
        event_key = hashlib.sha256(body).hexdigest()

    try:
        conn.execute("INSERT INTO webhook_events (event_id) VALUES (?)", (event_key,))
    except sqlite3.IntegrityError:  # only the dedupe key may map to "duplicate"
        conn.rollback()
        return "duplicate"

    try:
        call = conn.execute("SELECT * FROM calls WHERE execution_id = ?", (event["execution_id"],)).fetchone()
        if call is None:
            conn.commit()
            return "unknown_call"

        if fetch is not None and event["status"] == "completed":
            try:
                verified = fetch(str(event["execution_id"]))
            except Exception as exc:  # noqa: BLE001 - network/API failure: let Bolna or /sync retry
                raise WebhookRetry(f"could not verify execution with Bolna: {exc}") from exc
            if verified is None:
                conn.rollback()
                return "unverified"
            event = {**normalize_bolna_event(verified), "event_id": event["event_id"]}

        result = apply_execution(conn, call, event, update_date=update_date, llm=llm)
        conn.commit()
        return result
    except Exception:
        conn.rollback()
        raise
