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


# --- Hardening: worker offloading, bounded body, separated 401/400, sanitized 503 ----------

def _setup_webhook_app(tmp_path, monkeypatch, **settings_overrides):
    from app import config
    from app.db import connect, init_db
    from app.main import create_app

    db_path = tmp_path / "webhook_api.db"
    cfg = config.Settings(
        db_path=db_path,
        mode="local",
        bolna_webhook_secret=SECRET,
        **settings_overrides,
    )
    monkeypatch.setattr(config, "settings", cfg)
    c = connect(db_path)
    init_db(c)
    emp = int(c.execute(
        "INSERT INTO employees (team_id, name, phone, consent) VALUES (1, 'Rahul Mehta', '+910099', 1)"
    ).lastrowid)
    c.execute(
        "INSERT INTO calls (employee_id, execution_id, status, source, call_date) "
        "VALUES (?, 'exec-1', 'queued', 'live', '2026-12-18')",
        (emp,),
    )
    c.commit()
    c.close()
    return create_app()


def test_webhook_route_rejects_oversized_payload_with_413(tmp_path, monkeypatch):
    from fastapi.testclient import TestClient

    app = _setup_webhook_app(tmp_path, monkeypatch, webhook_max_body_bytes=64)
    tc = TestClient(app)
    big_body = b'{"id":"exec-1","pad":"' + (b"x" * 100) + b'"}'
    resp = tc.post("/api/webhooks/bolna", content=big_body, headers={"x-standly-webhook-secret": SECRET})
    assert resp.status_code == 413

    # Also enforce when streaming without Content-Length (chunked transfer).
    def chunks():
        yield b'{"id":"exec-1","pad":"'
        yield b"x" * 50
        yield b"y" * 50

    resp_stream = tc.post("/api/webhooks/bolna", content=chunks(), headers={"x-standly-webhook-secret": SECRET})
    assert resp_stream.status_code == 413


def test_webhook_route_separates_401_auth_from_400_malformed_payload(tmp_path, monkeypatch):
    from fastapi.testclient import TestClient

    app = _setup_webhook_app(tmp_path, monkeypatch)
    tc = TestClient(app)

    # Invalid credentials -> 401
    r_auth = tc.post("/api/webhooks/bolna", content=b"{}", headers={"x-standly-webhook-secret": "wrong"})
    assert r_auth.status_code == 401

    # Valid credentials + malformed JSON -> 400
    r_bad_json = tc.post("/api/webhooks/bolna", content=b"{not-json", headers={"x-standly-webhook-secret": SECRET})
    assert r_bad_json.status_code == 400

    # Valid credentials + non-object JSON -> 400
    r_non_obj = tc.post("/api/webhooks/bolna", content=b"[1, 2, 3]", headers={"x-standly-webhook-secret": SECRET})
    assert r_non_obj.status_code == 400


def test_webhook_route_503_sanitizes_upstream_error(tmp_path, monkeypatch):
    from fastapi.testclient import TestClient
    from app.services import bolna_client

    app = _setup_webhook_app(tmp_path, monkeypatch, bolna_api_key="k-live", bolna_agent_id="agent-1")

    def boom(_exec_id: str):
        raise RuntimeError("secret-internal-upstream-trace-999")

    monkeypatch.setattr(bolna_client, "fetch_execution", boom)
    tc = TestClient(app)
    resp = tc.post("/api/webhooks/bolna", content=bolna_event(), headers={"x-standly-webhook-secret": SECRET})
    assert resp.status_code == 503
    assert "secret-internal-upstream-trace-999" not in resp.text


def test_health_stays_responsive_while_webhook_waits_on_slow_bolna_fetch(tmp_path, monkeypatch):
    import asyncio
    import threading
    import time
    import httpx
    from app.services import bolna_client

    app = _setup_webhook_app(tmp_path, monkeypatch, bolna_api_key="k-live", bolna_agent_id="agent-1")
    started = threading.Event()
    release = threading.Event()

    def slow_fetch(execution_id: str):
        started.set()
        release.wait(timeout=5.0)
        return {"id": execution_id, "status": "completed", "transcript": "assistant: Hi\nuser: Done with API."}

    monkeypatch.setattr(bolna_client, "fetch_execution", slow_fetch)

    async def scenario():
        transport = httpx.ASGITransport(app=app)
        async with httpx.AsyncClient(transport=transport, base_url="http://test") as client:
            webhook_task = asyncio.create_task(
                client.post("/api/webhooks/bolna", content=bolna_event(), headers={"x-standly-webhook-secret": SECRET})
            )
            # Wait until slow_fetch is actively blocking inside the worker thread.
            for _ in range(100):
                if started.is_set():
                    break
                await asyncio.sleep(0.01)
            assert started.is_set(), "fetch_execution did not start"

            t0 = time.perf_counter()
            health_resp = await client.get("/api/health")
            elapsed = time.perf_counter() - t0
            assert health_resp.status_code == 200
            assert elapsed < 0.1, f"/api/health blocked for {elapsed:.3f}s"

            release.set()
            webhook_resp = await webhook_task
            assert webhook_resp.status_code == 200
            assert webhook_resp.json() == {"result": "processed"}

    asyncio.run(scenario())


def test_sqlite_write_lock_released_during_fetch_and_inflight_duplicate_deduped(tmp_path):
    from app.db import connect, init_db

    db_path = tmp_path / "lock_check.db"
    setup = connect(db_path)
    init_db(setup)
    emp = int(setup.execute(
        "INSERT INTO employees (team_id, name, phone, consent) VALUES (1, 'Rahul Mehta', '+910099', 1)"
    ).lastrowid)
    setup.execute(
        "INSERT INTO calls (employee_id, execution_id, status, source, call_date) "
        "VALUES (?, 'exec-1', 'queued', 'live', '2026-12-18')",
        (emp,),
    )
    setup.commit()

    body = bolna_event()
    fetch_calls = 0

    def fetch_during_concurrent_write(execution_id: str):
        nonlocal fetch_calls
        fetch_calls += 1

        # Open a second connection with zero busy timeout: if ingest_event still held a
        # SQLite write transaction across fetch, this write would immediately fail with
        # sqlite3.OperationalError: database is locked.
        writer = connect(db_path)
        try:
            writer.execute("PRAGMA busy_timeout = 0")
            writer.execute(
                "INSERT INTO employees (team_id, name, phone, consent) VALUES (1, 'Priya Nair', '+910100', 1)"
            )
            writer.commit()

            # A duplicate webhook arriving while fetch is in flight must be deduplicated
            # without calling Bolna a second time.
            assert ingest_event(
                writer,
                body,
                None,
                SECRET,
                secret_header=SECRET,
                fetch=fetch_during_concurrent_write,
                update_date="2026-12-18",
            ) == "duplicate"
        finally:
            writer.close()

        return {"id": execution_id, "status": "completed", "transcript": "assistant: Hi\nuser: Done with API."}

    try:
        result = ingest_event(
            setup,
            body,
            None,
            SECRET,
            secret_header=SECRET,
            fetch=fetch_during_concurrent_write,
            update_date="2026-12-18",
        )
        assert result == "processed"
        assert fetch_calls == 1
        assert setup.execute("SELECT COUNT(*) FROM employees WHERE name = 'Priya Nair'").fetchone()[0] == 1
    finally:
        setup.close()


def test_unverified_and_processing_errors_remove_webhook_event_for_retry(conn, call, monkeypatch):
    from app.services import webhooks as webhooks_service

    body = bolna_event()

    # 1. fetch returning None ("unverified") must not consume the deduplication key.
    assert ingest_event(conn, body, None, SECRET, secret_header=SECRET, fetch=lambda _: None) == "unverified"
    assert conn.execute("SELECT COUNT(*) FROM webhook_events").fetchone()[0] == 0

    # 2. Unexpected error inside apply_execution must roll back partial writes,
    #    record processing_status='failed', and remove webhook_events so retry succeeds.
    def broken_record_update(*_args, **_kwargs):
        raise RuntimeError("record_update crashed")

    monkeypatch.setattr(webhooks_service, "record_update", broken_record_update)
    with pytest.raises(RuntimeError, match="record_update crashed"):
        ingest_event(conn, body, None, SECRET, secret_header=SECRET, update_date="2026-12-15")

    assert conn.execute("SELECT COUNT(*) FROM webhook_events").fetchone()[0] == 0
    assert conn.execute("SELECT COUNT(*) FROM updates").fetchone()[0] == 0
    call_row = conn.execute(
        "SELECT status, processing_status, processing_error FROM calls WHERE execution_id = 'exec-1'"
    ).fetchone()
    assert call_row["status"] == "queued"
    assert call_row["processing_status"] == "failed"
    assert "record_update crashed" in (call_row["processing_error"] or "")

    # 3. Redelivery after recovery succeeds rather than returning "duplicate".
    monkeypatch.undo()
    assert ingest_event(
        conn,
        body,
        None,
        SECRET,
        secret_header=SECRET,
        fetch=lambda _: json.loads(body),
        update_date="2026-12-15",
    ) == "processed"
    assert conn.execute("SELECT COUNT(*) FROM updates").fetchone()[0] == 1


@pytest.mark.parametrize("raw_status", ["canceled", "cancelled", "stopped"])
def test_provider_cancel_statuses_map_to_cancelled(conn, call, raw_status):
    from app.services.webhooks import STATUS_MAP, TERMINAL

    assert "cancelled" in TERMINAL
    assert STATUS_MAP[raw_status] == "cancelled"
    body = bolna_event(status=raw_status, transcript=None)
    assert ingest_event(conn, body, None, SECRET, secret_header=SECRET) == "ignored"
    row = conn.execute("SELECT status, processing_status FROM calls WHERE execution_id = 'exec-1'").fetchone()
    assert row["status"] == "cancelled"
    assert row["processing_status"] == "no_update"


def test_late_webhook_cannot_overwrite_cancelled_call(conn, call):
    conn.execute("UPDATE calls SET status = 'cancelled', processing_status = 'no_update' WHERE execution_id = 'exec-1'")
    conn.commit()

    # Late in-progress webhook
    late_ip = bolna_event(status="in-progress", transcript=None)
    assert ingest_event(conn, late_ip, None, SECRET, secret_header=SECRET) == "ignored"
    assert conn.execute("SELECT status FROM calls WHERE execution_id = 'exec-1'").fetchone()[0] == "cancelled"

    # Late completed webhook with transcript must also be ignored
    late_done = bolna_event(status="completed", transcript="user: Finished API work. Working on tests.")
    assert ingest_event(conn, late_done, None, SECRET, secret_header=SECRET, update_date="2026-12-15") == "ignored"
    assert conn.execute("SELECT status FROM calls WHERE execution_id = 'exec-1'").fetchone()[0] == "cancelled"
    assert conn.execute("SELECT COUNT(*) FROM updates").fetchone()[0] == 0
    ev = conn.execute("SELECT result FROM webhook_events WHERE provider_status = 'completed'").fetchone()
    assert ev["result"] == "ignored"


