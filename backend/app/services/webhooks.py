"""Bolna webhook ingestion (FR-02, FR-04, rule 7: authenticated, verified, deduplicated).

Flow: authenticate -> dedupe -> match call -> pull-verify (when a Bolna key is configured) ->
store redacted transcript + call metadata -> extract structured update -> commitment memory.
The deduplication key is committed before pull-verification so SQLite does not hold a write lock
across the external HTTP fetch; if verification or processing fails, the event row is removed so
a failed step does not mark the event as consumed.

Authentication. Bolna does not HMAC-sign webhooks (checked against docs.bolna.ai, Dec 2026); it lets
you add static headers and publishes fixed source IPs. A request is accepted when it carries either
  * the shared secret in `X-Standly-Webhook-Secret` (set via Bolna's webhook "Add headers"), or
  * a valid HMAC-SHA256 of the body in `X-Standly-Signature` (our own relays, simulator and tests),
and, when `BOLNA_WEBHOOK_ALLOWED_IPS` is set, comes from one of those IPs.
Because a static header can leak, a claimed completion is never trusted as sent: with a Bolna
key configured, the execution is re-fetched from Bolna's Get Execution API and that record is used.

Statuses. Bolna sends one webhook per status change. `call-disconnected` arrives *before*
`completed`: only `completed` means post-call work (transcript, extraction) is done, so only it is
processed. The dedupe key uses Bolna's raw status, so `call-disconnected` and `completed` are two
events, and a redelivery of either is a duplicate.
"""
from __future__ import annotations

import hashlib
import hmac
import json
import logging
import re
import sqlite3
from collections.abc import Callable, Collection
from typing import Any

from .. import config
from ..config import today_ist
from . import extraction, people, privacy
from .updates import record_update

log = logging.getLogger("standly.webhooks")

SECRET_HEADER = "x-standly-webhook-secret"
SIGNATURE_HEADERS = ("x-standly-signature", "x-bolna-signature")

# Raw Bolna status -> our call status (docs: "All call statuses", 15 values).
STATUS_MAP = {
    "scheduled": "scheduled",
    "queued": "queued",
    "rescheduled": "rescheduled",
    "initiated": "initiated",
    "ringing": "ringing",
    "in-progress": "in_progress",
    "call-disconnected": "disconnected",   # not terminal: transcript/extraction not final yet
    "completed": "completed",
    "no-answer": "no_answer",
    "busy": "busy",
    "balance-low": "failed",
    "canceled": "cancelled",
    "cancelled": "cancelled",
    "failed": "failed",
    "stopped": "cancelled",
    "error": "failed",
}
TERMINAL = frozenset({"completed", "no_answer", "busy", "failed", "no_response", "cancelled"})
USER_TURN = re.compile(r"^\s*(user|employee|engineer)\s*:\s*\S", re.IGNORECASE | re.MULTILINE)
ANY_TURN = re.compile(r"^\s*(user|employee|engineer|assistant|agent|standly|ai)\s*:", re.IGNORECASE | re.MULTILINE)

FetchFn = Callable[[str], "dict[str, Any] | None"]


class WebhookError(Exception):
    """Unauthenticated webhook request (HTTP 401)."""


class WebhookPayloadError(WebhookError):
    """Malformed JSON or non-object webhook payload (HTTP 400)."""


class WebhookRetry(Exception):
    """Could not verify with Bolna right now; the event was not consumed (HTTP 503)."""


def sign(secret: str, body: bytes) -> str:
    return hmac.new(secret.encode(), body, hashlib.sha256).hexdigest()


def verify_signature(secret: str | None, body: bytes, signature: str | None) -> bool:
    if not secret or not signature:
        return False
    return hmac.compare_digest(sign(secret, body), signature.removeprefix("sha256="))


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


def _num(value: object) -> float | None:
    if not isinstance(value, (int, float, str)) or isinstance(value, bool) or value == "":
        return None
    try:
        return float(value)
    except (TypeError, ValueError):
        return None


def normalize_bolna_event(payload: dict[str, Any]) -> dict[str, Any]:
    """Single adapter for Bolna's execution shape (webhook body == Get Execution response).
    Execution id is `id`; `transcript` is a newline-separated string; `extracted_data` an object."""
    raw_data = payload.get("data")
    data: dict[str, Any] = raw_data if isinstance(raw_data, dict) else payload
    raw_status = str(data.get("status") or payload.get("status") or "").lower()
    transcript = data.get("transcript") or data.get("transcription") or payload.get("transcript")
    if isinstance(transcript, list):
        transcript = "\n".join(
            f"{t.get('role', 'user')}: {t.get('text') or t.get('content', '')}" for t in transcript if isinstance(t, dict)
        )
    extracted = data.get("extracted_data")
    raw_telephony = data.get("telephony_data")
    telephony: dict[str, Any] = raw_telephony if isinstance(raw_telephony, dict) else {}
    status = STATUS_MAP.get(raw_status, raw_status.replace("-", "_") or "unknown")
    if status == "completed" and data.get("answered_by_voice_mail") is True:
        status = "no_response"
    error = data.get("error_message") or (data.get("termination_reason") if status in ("failed", "no_answer", "busy") else None)
    return {
        "event_id": payload.get("event_id") or data.get("event_id"),
        "execution_id": data.get("execution_id") or data.get("id") or payload.get("execution_id"),
        "provider_status": raw_status or "unknown",
        "status": status,
        "transcript": transcript,
        "extracted_data": extracted if isinstance(extracted, dict) else None,
        "duration_seconds": _num(data.get("conversation_duration")) or _num(telephony.get("duration")),
        "error": str(error)[:300] if error else None,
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
    roster = {int(r["id"]): r["name"] for r in conn.execute("SELECT id, name FROM employees")}
    day = update_date or today_ist()
    structured = extraction.from_bolna(extracted_data, config.settings.bolna_extraction_category)
    ext, method = extraction.extract_update(
        transcript, emp["name"], list(roster.values()), llm=llm, structured=structured,
        roster=roster, aliases=people.load_aliases(conn), today=day,
    )
    return record_update(conn, call["employee_id"], day, ext, call_id=call["id"], method=method)


def apply_execution(
    conn: sqlite3.Connection,
    call: sqlite3.Row,
    event: dict[str, Any],
    update_date: str | None = None,
    llm: extraction.LLMFn | None = None,
) -> str:
    """Write a normalized execution onto its call. Shared by webhooks and `/api/calls/sync`.
    Returns processed | ignored | already_processed. Does not commit."""
    if call["status"] in TERMINAL:
        return "ignored"
    status = event["status"]
    transcript = privacy.redact(event["transcript"])
    if status == "completed" and transcript and not has_user_turn(transcript):
        status = "no_response"
    if status == "completed" and not transcript:
        status = "no_response"
    conn.execute(
        """UPDATE calls SET status = ?, provider_status = ?, transcript = COALESCE(?, transcript),
               duration_seconds = COALESCE(?, duration_seconds), error = COALESCE(?, error),
               updated_at = datetime('now') WHERE id = ?""",
        (status, event.get("provider_status"), transcript, event.get("duration_seconds"), event.get("error"), call["id"]),
    )
    if status != "completed" or transcript is None:
        if status in TERMINAL:
            conn.execute("UPDATE calls SET processing_status = 'no_update' WHERE id = ?", (call["id"],))
        return "ignored"
    if conn.execute("SELECT 1 FROM updates WHERE call_id = ?", (call["id"],)).fetchone():
        return "already_processed"
    day = update_date or call["call_date"] or today_ist()
    extracted_data = privacy.redact_extracted_data(event.get("extracted_data"))
    process_transcript(conn, call, transcript, update_date=day, llm=llm, extracted_data=extracted_data)
    conn.execute("UPDATE calls SET processing_status = 'processed', processing_error = NULL WHERE id = ?", (call["id"],))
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
        log.warning("webhook rejected: invalid credentials (ip=%s)", client_ip)
        raise WebhookError("invalid or missing webhook credentials")
    try:
        payload = json.loads(body)
    except (json.JSONDecodeError, UnicodeDecodeError) as exc:
        raise WebhookPayloadError("payload is not valid JSON") from exc
    if not isinstance(payload, dict):
        raise WebhookPayloadError("payload must be an object")

    event = normalize_bolna_event(payload)
    # Bolna sends one webhook per status change and no event id, so (execution, raw status) is the event.
    if event["event_id"]:
        event_key = str(event["event_id"])
    elif event["execution_id"]:
        event_key = f"{event['execution_id']}:{event['provider_status']}"
    else:
        event_key = hashlib.sha256(body).hexdigest()

    try:
        conn.execute(
            "INSERT INTO webhook_events (event_id, execution_id, provider_status) VALUES (?, ?, ?)",
            (event_key, event["execution_id"], event["provider_status"]),
        )
        conn.commit()
    except sqlite3.IntegrityError:  # only the dedupe key may map to "duplicate"
        conn.rollback()
        log.info("webhook duplicate: %s", event_key)
        return "duplicate"

    def finish(result: str) -> str:
        conn.execute("UPDATE webhook_events SET result = ? WHERE event_id = ?", (result, event_key))
        conn.commit()
        log.info("webhook %s -> %s", event_key, result)  # ids and status only, never transcript text
        return result

    def release_event() -> None:
        conn.execute("DELETE FROM webhook_events WHERE event_id = ?", (event_key,))

    call = None
    try:
        call = conn.execute("SELECT * FROM calls WHERE execution_id = ?", (event["execution_id"],)).fetchone()
        if call is None:
            return finish("unknown_call")
        if call["status"] in TERMINAL:
            return finish("ignored")

        if fetch is not None and event["status"] == "completed" and call["source"] != "simulated":
            try:
                verified = fetch(str(event["execution_id"]))
            except Exception as exc:  # network/API failure: let Bolna or /sync retry
                log.warning(
                    "webhook pull-verify failed event_key=%s execution_id=%s error_type=%s error=%s",
                    event_key, event["execution_id"], type(exc).__name__, exc,
                )
                raise WebhookRetry("unable to verify execution with voice provider") from exc
            if verified is None:
                conn.rollback()
                release_event()
                conn.commit()
                return "unverified"
            event = {**normalize_bolna_event(verified), "event_id": event["event_id"]}

        result = apply_execution(conn, call, event, update_date=update_date, llm=llm)
        return finish(result)
    except WebhookRetry:
        conn.rollback()
        release_event()
        conn.commit()
        raise
    except Exception as exc:
        conn.rollback()
        release_event()
        if call is not None:  # record the failure without consuming the event, so a retry can succeed
            conn.execute("UPDATE calls SET processing_status = 'failed', processing_error = ? WHERE id = ?",
                         (f"{type(exc).__name__}: {str(exc)[:200]}", call["id"]))
        conn.commit()
        log.exception("webhook %s failed during processing", event_key)
        raise
