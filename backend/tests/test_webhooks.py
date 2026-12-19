import hashlib
import hmac
import json

import pytest

from app.services.webhooks import WebhookError, ingest_event, verify_signature

SECRET = "s3cret"


def sign(body: bytes) -> str:
    return hmac.new(SECRET.encode(), body, hashlib.sha256).hexdigest()


@pytest.fixture
def call(conn, add_employee):
    emp = add_employee("Rahul Mehta", "+910010")
    conn.execute("INSERT INTO calls (employee_id, execution_id, status) VALUES (?, 'exec-1', 'queued')", (emp,))
    conn.commit()
    return emp


def event(event_id="evt-1", status="completed", transcript="user: I finished the API. I'm planning login work."):
    return json.dumps(
        {"event_id": event_id, "execution_id": "exec-1", "status": status, "transcript": transcript}
    ).encode()


def test_bad_signature_rejected(conn, call):
    with pytest.raises(WebhookError):
        ingest_event(conn, event(), "wrong", SECRET, update_date="2026-12-15")


def test_valid_event_creates_update_once(conn, call):
    body = event()
    assert ingest_event(conn, body, sign(body), SECRET, update_date="2026-12-15") == "processed"
    assert ingest_event(conn, body, sign(body), SECRET, update_date="2026-12-15") == "duplicate"
    n = conn.execute("SELECT COUNT(*) FROM updates").fetchone()[0]
    assert n == 1


def test_unknown_execution_is_reported_not_crashed(conn, call):
    body = json.dumps({"event_id": "x", "execution_id": "nope", "status": "completed", "transcript": "user: hi"}).encode()
    assert ingest_event(conn, body, sign(body), SECRET) == "unknown_call"


def test_failed_call_stores_status_without_update(conn, call):
    body = event(event_id="evt-fail", status="no-answer", transcript=None)
    assert ingest_event(conn, body, sign(body), SECRET) == "ignored"
    assert conn.execute("SELECT status FROM calls").fetchone()[0] == "no_answer"


def test_signature_helper():
    body = b"{}"
    assert verify_signature(SECRET, body, sign(body))
    assert verify_signature(SECRET, body, "sha256=" + sign(body))
    assert not verify_signature(None, body, sign(body))
