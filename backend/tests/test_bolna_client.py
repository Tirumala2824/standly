from datetime import datetime

import httpx
import pytest

from app import config
from app.config import IST_TZ as IST
from app.services import bolna_client as bc
from app.services import commitments as svc
from app.schemas import ExtractedUpdate
from app.services.updates import record_update

def at(hour: int) -> datetime:
    return datetime(2026, 12, 16, hour, 0, tzinfo=IST)


def test_window_check():
    assert bc.within_window(at(11), "10:00", "18:00")
    assert not bc.within_window(at(20), "10:00", "18:00")


def test_no_consent_blocks_call(conn, add_employee):
    emp = add_employee("Rahul Mehta", "+910020", consent=False)
    with pytest.raises(bc.CallNotAllowed):
        bc.initiate_call(conn, emp, now=at(11))


def test_outside_window_blocks_call(conn, add_employee):
    emp = add_employee("Rahul Mehta", "+910021")
    with pytest.raises(bc.CallNotAllowed):
        bc.initiate_call(conn, emp, now=at(22))


def test_dry_run_creates_call_row_with_context(conn, add_employee, monkeypatch):
    monkeypatch.setattr(config, "settings", config.Settings(db_path=config.settings.db_path, bolna_api_key=None))
    emp = add_employee("Rahul Mehta", "+910022")
    record_update(conn, emp, "2026-12-14", ExtractedUpdate(employee_name="Rahul Mehta", today_plan="Complete authentication API."))
    out = bc.initiate_call(conn, emp, now=at(11))
    assert out["status"] == "dry_run" and out["execution_id"].startswith("dry-")
    assert out["context"]["previous_commitments"][0]["description"] == "Complete authentication API."
    assert len(out["context"]["scrum_questions"]) == 3


def test_live_call_posts_to_bolna_with_auth(conn, add_employee, monkeypatch):
    monkeypatch.setattr(
        config, "settings",
        config.Settings(
            db_path=config.settings.db_path,
            bolna_api_key="k-test",
            bolna_agent_id="agent-1",
            bolna_from_number=None,
        ),
    )
    seen = {}

    def handler(request: httpx.Request) -> httpx.Response:
        seen["auth"] = request.headers["authorization"]
        seen["body"] = request.read()
        return httpx.Response(200, json={"execution_id": "exec-live-1"})

    emp = add_employee("Rahul Mehta", "+910023")
    client = httpx.Client(transport=httpx.MockTransport(handler))
    out = bc.initiate_call(conn, emp, now=at(11), client=client)
    assert seen["auth"] == "Bearer k-test"
    assert b"agent-1" in seen["body"]
    assert b"from_phone_number" not in seen["body"]
    assert out["execution_id"] == "exec-live-1" and out["status"] == "queued"


def test_live_call_blocks_masked_placeholder(conn, add_employee, monkeypatch):
    monkeypatch.setattr(
        config, "settings",
        config.Settings(db_path=config.settings.db_path, bolna_api_key="k-test", bolna_agent_id="agent-1"),
    )
    emp = add_employee("Arjun Kumar", "+91-XXXXX-0015")
    with pytest.raises(bc.CallNotAllowed, match="masked placeholder"):
        bc.initiate_call(conn, emp, now=at(11))


def test_live_call_surfaces_bolna_error_detail(conn, add_employee, monkeypatch):
    monkeypatch.setattr(
        config, "settings",
        config.Settings(db_path=config.settings.db_path, bolna_api_key="bad-key", bolna_agent_id="agent-1"),
    )
    emp = add_employee("Test Engineer", "+910029")
    client = httpx.Client(transport=httpx.MockTransport(lambda req: httpx.Response(403, json={"detail": "Unrecognized access token"})))
    with pytest.raises(bc.BolnaRequestError, match="Unrecognized access token"):
        bc.initiate_call(conn, emp, now=at(11), client=client)


def test_live_call_refuses_missing_agent_id_before_http_call(conn, add_employee, monkeypatch):
    monkeypatch.setattr(
        config, "settings",
        config.Settings(db_path=config.settings.db_path, bolna_api_key="k-test", bolna_agent_id=None),
    )
    called = False

    def handler(_req: httpx.Request) -> httpx.Response:
        nonlocal called
        called = True
        return httpx.Response(200, json={"execution_id": "exec-should-not-run"})

    emp = add_employee("Rahul Mehta", "+910030")
    client = httpx.Client(transport=httpx.MockTransport(handler))
    with pytest.raises(bc.BolnaRequestError, match="BOLNA_AGENT_ID"):
        bc.initiate_call(conn, emp, now=at(11), client=client)
    assert called is False


def test_live_call_rejects_missing_execution_id_and_invalid_json(conn, add_employee, monkeypatch):
    monkeypatch.setattr(
        config, "settings",
        config.Settings(db_path=config.settings.db_path, bolna_api_key="k-test", bolna_agent_id="agent-1"),
    )
    emp = add_employee("Rahul Mehta", "+910031")

    # Missing execution_id and id must never store literal "None".
    client_missing = httpx.Client(transport=httpx.MockTransport(lambda _req: httpx.Response(200, json={"status": "queued"})))
    with pytest.raises(bc.BolnaRequestError, match="execution_id"):
        bc.initiate_call(conn, emp, now=at(11), client=client_missing)
    assert conn.execute("SELECT COUNT(*) FROM calls").fetchone()[0] == 0

    # Non-JSON 200 response raises BolnaRequestError.
    client_bad_json = httpx.Client(transport=httpx.MockTransport(lambda _req: httpx.Response(200, content=b"<html>bad</html>")))
    with pytest.raises(bc.BolnaRequestError, match="invalid JSON"):
        bc.initiate_call(conn, emp, now=at(11), client=client_bad_json)
    assert conn.execute("SELECT COUNT(*) FROM calls").fetchone()[0] == 0


def test_live_call_logs_orphaned_execution_id_if_db_insert_fails(conn, add_employee, monkeypatch, caplog):
    import logging
    import sqlite3

    monkeypatch.setattr(
        config, "settings",
        config.Settings(db_path=config.settings.db_path, bolna_api_key="k-test", bolna_agent_id="agent-1"),
    )
    emp = add_employee("Rahul Mehta", "+910032")
    # Pre-insert the same execution_id to force a UNIQUE constraint IntegrityError on insert.
    conn.execute("INSERT INTO calls (employee_id, execution_id, status, source) VALUES (?, 'exec-dup', 'queued', 'live')", (emp,))
    conn.commit()

    client = httpx.Client(transport=httpx.MockTransport(lambda _req: httpx.Response(200, json={"execution_id": "exec-dup"})))
    with caplog.at_level(logging.ERROR, logger="standly.bolna_client"):
        with pytest.raises(sqlite3.IntegrityError):
            bc.initiate_call(conn, emp, now=at(11), client=client)

    assert any("exec-dup" in rec.message and str(emp) in rec.message for rec in caplog.records)


def test_fetch_execution_retries_transient_errors_and_handles_invalid_json(monkeypatch):
    monkeypatch.setattr(
        config, "settings",
        config.Settings(
            db_path=config.settings.db_path,
            bolna_api_key="k-test",
            bolna_agent_id="agent-1",
            bolna_fetch_max_retries=2,
            bolna_fetch_backoff_seconds=0.0,
        ),
    )

    attempts = {"count": 0}

    def retry_then_ok(req: httpx.Request) -> httpx.Response:
        attempts["count"] += 1
        if attempts["count"] == 1:
            return httpx.Response(429, text="rate limited")
        if attempts["count"] == 2:
            return httpx.Response(503, text="upstream unavailable")
        return httpx.Response(200, json={"id": "exec-1", "status": "completed"})

    client = httpx.Client(transport=httpx.MockTransport(retry_then_ok))
    data = bc.fetch_execution("exec-1", client=client)
    assert data == {"id": "exec-1", "status": "completed"}
    assert attempts["count"] == 3

    # Timeout retries then succeeds.
    timeout_attempts = {"count": 0}

    def timeout_then_ok(req: httpx.Request) -> httpx.Response:
        timeout_attempts["count"] += 1
        if timeout_attempts["count"] == 1:
            raise httpx.ReadTimeout("timed out")
        return httpx.Response(200, json={"id": "exec-2", "status": "ringing"})

    client_to = httpx.Client(transport=httpx.MockTransport(timeout_then_ok))
    assert bc.fetch_execution("exec-2", client=client_to) == {"id": "exec-2", "status": "ringing"}
    assert timeout_attempts["count"] == 2

    # Invalid JSON converts to BolnaRequestError without crashing.
    client_bad = httpx.Client(transport=httpx.MockTransport(lambda _req: httpx.Response(200, content=b"not-json")))
    with pytest.raises(bc.BolnaRequestError, match="invalid JSON"):
        bc.fetch_execution("exec-3", client=client_bad)


def test_lifespan_initializes_and_closes_pooled_bolna_client(tmp_path, monkeypatch):
    from fastapi.testclient import TestClient
    from app.main import create_app

    monkeypatch.setattr(
        config, "settings",
        config.Settings(db_path=tmp_path / "pool.db", bolna_api_key="k-test", bolna_agent_id="agent-1"),
    )
    assert bc.get_http_client() is None
    with TestClient(create_app()):
        pooled = bc.get_http_client()
        assert pooled is not None
        assert not pooled.is_closed
        # Verify fetch_execution reuses this exact pooled client.
        seen_client = {}
        orig_get = pooled.get

        def spy_get(url, **kwargs):
            seen_client["used_pooled"] = True
            return httpx.Response(200, json={"id": "exec-pool", "status": "completed"})

        monkeypatch.setattr(pooled, "get", spy_get)
        res = bc.fetch_execution("exec-pool")
        assert seen_client.get("used_pooled") is True
        assert res == {"id": "exec-pool", "status": "completed"}
        monkeypatch.setattr(pooled, "get", orig_get)
    assert bc.get_http_client() is None


def test_sync_pending_calls_enforces_limit_and_sanitizes_errors(conn, add_employee, monkeypatch):
    monkeypatch.setattr(
        config, "settings",
        config.Settings(
            db_path=config.settings.db_path,
            bolna_api_key="k-test",
            bolna_agent_id="agent-1",
            bolna_sync_batch_limit=2,
            bolna_fetch_max_retries=0,
        ),
    )
    emp = add_employee("Rahul Mehta", "+910033")
    for i in range(4):
        conn.execute(
            "INSERT INTO calls (employee_id, execution_id, status, source, call_date) "
            "VALUES (?, ?, 'queued', 'live', '2026-12-18')",
            (emp, f"exec-batch-{i}"),
        )
    conn.commit()

    def handler(req: httpx.Request) -> httpx.Response:
        if req.url.path.endswith("exec-batch-3"):
            return httpx.Response(200, content=b"invalid-json-payload")
        raise httpx.ConnectError("secret-internal-host:8443 connection refused")

    client = httpx.Client(transport=httpx.MockTransport(handler))
    out = bc.sync_pending_calls(conn, client=client)
    assert out["synced"] == 2
    assert len(out["results"]) == 2
    for item in out["results"]:
        assert item["error"] == "voice provider sync failed"
        assert "secret-internal-host" not in item["error"]


def test_call_routes_sanitize_502_and_handle_malformed_detail_sync(tmp_path, monkeypatch):
    from fastapi.testclient import TestClient
    from app.db import connect, init_db
    from app.main import create_app
    from app.services.rbac import seed_rbac_defaults

    db_path = tmp_path / "calls_api.db"
    monkeypatch.setattr(
        config, "settings",
        config.Settings(
            db_path=db_path,
            mode="local",
            bolna_api_key="k-test",
            bolna_agent_id="agent-1",
            bolna_detail_sync_timeout=1.5,
            bolna_fetch_max_retries=0,
        ),
    )
    c = connect(db_path)
    init_db(c)
    seed_rbac_defaults(c)
    emp = int(c.execute(
        "INSERT INTO employees (team_id, name, phone, consent, calling_window_start, calling_window_end, role) "
        "VALUES (1, 'Rahul Mehta', '+919999999999', 1, '00:00', '23:59', 'Backend Developer · Backend Development')"
    ).lastrowid)
    call_id = int(c.execute(
        "INSERT INTO calls (employee_id, execution_id, status, source, call_date) "
        "VALUES (?, 'exec-pending-1', 'queued', 'live', '2026-12-18')",
        (emp,),
    ).lastrowid)
    c.commit()
    c.close()

    with TestClient(create_app()) as tc:
        assert tc.post("/api/auth/login", json={"email": "em.platform@technova.example", "passcode": "mgr-eng"}).status_code == 200

        # /api/calls/initiate must return sanitized 502 on httpx.HTTPError
        def failing_initiate(*_a, **_kw):
            raise httpx.ConnectError("raw-upstream-secret-url-error")

        monkeypatch.setattr(bc, "initiate_call", failing_initiate)
        r_init = tc.post("/api/calls/initiate", json={"employee_id": emp})
        assert r_init.status_code == 502
        assert "raw-upstream-secret-url-error" not in r_init.text

        # GET /api/calls/{call_id} handles malformed Bolna response safely (no 500) and bounds sync_call
        seen_sync = {}

        def bad_sync_call(conn, row, client=None, *, timeout=None, max_retries=None):
            seen_sync["timeout"] = timeout
            seen_sync["max_retries"] = max_retries
            raise ValueError("Expecting value: line 1 column 1")

        monkeypatch.setattr(bc, "sync_call", bad_sync_call)
        r_detail = tc.get(f"/api/calls/{call_id}")
        assert r_detail.status_code == 200
        assert r_detail.json()["id"] == call_id
        assert seen_sync == {"timeout": 1.5, "max_retries": 0}
