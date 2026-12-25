"""Deterministic demo support (STANDLY_MODE=demo only).

`simulate_call` exercises the *same* path a real Bolna call takes, step by step:
  1. bolna_client.initiate_call     consent + calling window + skip-today guards; dry-run call row,
                                    source='simulated'; the context that would be sent to Bolna
  2. webhook `call-disconnected`    HMAC-signed body through webhooks.ingest_event (non-terminal)
  3. webhook `completed`            Bolna-shaped execution payload with the scripted transcript
  4. duplicate redelivery           must come back as "duplicate"
and returns a trace of each step plus the extracted update. Nothing contacts Bolna or a phone.
Transcripts come from seeds/demo_scenarios.json and are labelled illustrative.
"""
from __future__ import annotations

import json
import secrets
import sqlite3
from pathlib import Path
from typing import Any

from .. import config
from ..config import now_ist
from . import bolna_client, webhooks

SCENARIO_FILE = config.REPO_DIR / "seeds" / "demo_scenarios.json"
_SIM_SECRET = secrets.token_hex(16)  # used only when no webhook secret is configured


class DemoDisabled(Exception):
    """Demo endpoints exist only in STANDLY_MODE=demo."""


def require_demo() -> None:
    if not config.settings.is_demo:
        raise DemoDisabled("demo endpoints are only available with STANDLY_MODE=demo")


def scenarios(path: Path = SCENARIO_FILE) -> list[dict[str, Any]]:
    return json.loads(path.read_text(encoding="utf-8"))["scenarios"]


def _secret() -> str:
    return config.settings.bolna_webhook_secret or _SIM_SECRET


def _deliver(conn: sqlite3.Connection, payload: dict[str, Any]) -> str:
    body = json.dumps(payload).encode()
    secret = _secret()
    return webhooks.ingest_event(conn, body, webhooks.sign(secret, body), secret)


def simulate_call(
    conn: sqlite3.Connection,
    employee_id: int,
    transcript_lines: list[str],
    duration_seconds: int = 60,
) -> dict[str, Any]:
    require_demo()
    trace: list[dict[str, Any]] = []
    call = bolna_client.initiate_call(conn, employee_id, now=now_ist())
    trace.append({"step": "initiate", "detail": "Guards passed (consent, window, skip-today). Dry-run call created.",
                  "call_id": call["call_id"], "execution_id": call["execution_id"], "source": call["source"]})
    exec_id = call["execution_id"]
    r1 = _deliver(conn, {"id": exec_id, "status": "call-disconnected"})
    trace.append({"step": "webhook", "status": "call-disconnected", "result": r1,
                  "detail": "Signed webhook accepted; not terminal, so nothing is extracted yet."})
    completed = {
        "id": exec_id,
        "status": "completed",
        "conversation_duration": duration_seconds,
        "transcript": "\n".join(transcript_lines) + "\n",
        "extracted_data": {},
        "telephony_data": {"duration": duration_seconds, "call_type": "outbound", "provider": "simulated"},
        "context_details": {"recipient_data": {"timezone": config.TIMEZONE}},
    }
    r2 = _deliver(conn, completed)
    trace.append({"step": "webhook", "status": "completed", "result": r2,
                  "detail": "Transcript stored (PII-redacted), structured update extracted, commitments matched."})
    r3 = _deliver(conn, completed)
    trace.append({"step": "webhook", "status": "completed (redelivery)", "result": r3,
                  "detail": "Same execution and status again: deduplicated, no second update."})
    update = conn.execute("SELECT * FROM updates WHERE call_id = ?", (call["call_id"],)).fetchone()
    extracted = None
    if update is not None:
        extracted = dict(update)
        for key in ("blockers", "dependencies", "uncertain_dependencies"):
            extracted[key] = json.loads(extracted[key])
    return {"call_id": call["call_id"], "execution_id": exec_id, "source": "simulated",
            "context_sent": call["context"], "trace": trace, "update": extracted}
