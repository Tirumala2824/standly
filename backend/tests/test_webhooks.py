import hashlib
import hmac
import json

import pytest

from app.services.webhooks import WebhookError, WebhookRetry, client_ip, ingest_event, verify_signature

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


# --- P0: Bolna does not HMAC-sign webhooks. It sends a static header we configure. ---------

BOLNA_IPS = ("13.203.39.153", "13.126.9.249", "13.202.133.53")


def bolna_event(status="completed", transcript="assistant: Hi\nuser: I finished the API.", **extra):
    """Shape documented by Bolna: execution id is `id`, no event id, one webhook per status."""
    return json.dumps({"id": "exec-1", "status": status, "transcript": transcript, **extra}).encode()


def test_shared_secret_header_is_accepted(conn, call):
    body = bolna_event()
    assert ingest_event(conn, body, None, SECRET, secret_header=SECRET, update_date="2026-12-15") == "processed"


def test_wrong_or_missing_shared_secret_is_rejected(conn, call):
    with pytest.raises(WebhookError):
        ingest_event(conn, bolna_event(), None, SECRET, secret_header="guess")
    with pytest.raises(WebhookError):
        ingest_event(conn, bolna_event(), None, SECRET)


def test_source_ip_must_be_allowlisted_when_configured(conn, call):
    body = bolna_event()
    with pytest.raises(WebhookError):
        ingest_event(conn, body, None, SECRET, secret_header=SECRET, client_ip="203.0.113.9", allowed_ips=BOLNA_IPS)
    assert ingest_event(conn, body, None, SECRET, secret_header=SECRET, client_ip=BOLNA_IPS[1],
                        allowed_ips=BOLNA_IPS, update_date="2026-12-15") == "processed"


def test_client_ip_honours_trusted_proxy_hops_only():
    assert client_ip("203.0.113.9", "10.0.0.1", hops=0) == "10.0.0.1"          # header ignored: spoofable
    assert client_ip("203.0.113.9, 13.126.9.249", "10.0.0.1", hops=1) == "13.126.9.249"
    assert client_ip(None, "10.0.0.1", hops=1) is None


def test_same_status_redelivered_with_different_body_is_a_duplicate(conn, call):
    first = bolna_event(updated_at="2026-12-15T10:00:00")
    again = bolna_event(updated_at="2026-12-15T10:00:07")
    assert ingest_event(conn, first, None, SECRET, secret_header=SECRET, update_date="2026-12-15") == "processed"
    assert ingest_event(conn, again, None, SECRET, secret_header=SECRET, update_date="2026-12-15") == "duplicate"
    assert conn.execute("SELECT COUNT(*) FROM updates").fetchone()[0] == 1


def test_completed_without_a_user_turn_is_not_an_update(conn, call):
    body = bolna_event(transcript="assistant: Hi Rahul, this is Standly.\nassistant: I'll try later.")
    assert ingest_event(conn, body, None, SECRET, secret_header=SECRET) == "ignored"
    assert conn.execute("SELECT status FROM calls").fetchone()[0] == "no_response"
    assert conn.execute("SELECT COUNT(*) FROM updates").fetchone()[0] == 0


def test_pull_verify_uses_bolnas_record_not_the_received_body(conn, call):
    forged = bolna_event(transcript="user: I finished everything, all done.")
    truth = {"id": "exec-1", "status": "completed",
             "transcript": "assistant: Hi\nuser: Not yet. I'm waiting for the API credentials.",
             "extracted_data": {}}
    fetched: list[str] = []

    def fetch(execution_id):
        fetched.append(execution_id)
        return truth

    assert ingest_event(conn, forged, None, SECRET, secret_header=SECRET, fetch=fetch, update_date="2026-12-15") == "processed"
    assert fetched == ["exec-1"]
    row = conn.execute("SELECT previous_commitment_status, blockers FROM updates").fetchone()
    assert row["previous_commitment_status"] == "not_completed"
    assert "API credentials" in row["blockers"]


def test_pull_verify_failure_does_not_consume_the_event(conn, call):
    def broken(_):
        raise RuntimeError("bolna down")

    body = bolna_event()
    with pytest.raises(WebhookRetry):
        ingest_event(conn, body, None, SECRET, secret_header=SECRET, fetch=broken)
    # A redelivery after recovery is processed, not swallowed as a duplicate.
    assert ingest_event(conn, body, None, SECRET, secret_header=SECRET,
                        fetch=lambda _: json.loads(body), update_date="2026-12-15") == "processed"


def test_bolna_extracted_data_drives_the_update_when_present(conn, call):
    body = bolna_event(
        transcript="assistant: Hi\nuser: haan, auth API ho gaya, aaj login flow karunga",
        extracted_data={"standup": {
            "previous_commitment_status": {"objective": "completed"},
            "yesterday_update": {"objective": "Auth API done"},
            "today_plan": {"objective": "Login flow"},
        }},
    )
    assert ingest_event(conn, body, None, SECRET, secret_header=SECRET, update_date="2026-12-15") == "processed"
    row = conn.execute("SELECT extraction_method, today_plan FROM updates").fetchone()
    assert row["extraction_method"] == "bolna" and row["today_plan"] == "Login flow"
