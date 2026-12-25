"""Tests for /api/ready, stdlib JSON logging, X-Request-ID middleware, retention validation, and purge loop."""
from __future__ import annotations

import io
import json
import logging
import sqlite3
import time

import pytest
from fastapi.testclient import TestClient

from app import config, main
from app.db import connect, init_db
from app.logging_utils import JsonFormatter, request_id_var


def _capture_json_logs(logger_name: str = "") -> tuple[logging.Handler, io.StringIO]:
    stream = io.StringIO()
    handler = logging.StreamHandler(stream)
    handler.setFormatter(JsonFormatter())
    target = logging.getLogger(logger_name)
    target.addHandler(handler)
    return handler, stream


def _parse_json_lines(stream: io.StringIO) -> list[dict]:
    lines = [line for line in stream.getvalue().splitlines() if line.strip()]
    return [json.loads(line) for line in lines]


def test_health_and_ready_endpoints_return_200_when_db_reachable():
    app = main.create_app()
    with TestClient(app) as tc:
        health = tc.get("/api/health")
        assert health.status_code == 200
        assert health.json() == {"status": "ok", "mode": "local"}

        ready = tc.get("/api/ready")
        assert ready.status_code == 200
        assert ready.json() == {"status": "ok", "database": "ok"}


def test_ready_endpoint_returns_503_when_sqlite_fails(monkeypatch):
    def _boom(_path):
        raise sqlite3.OperationalError("database is locked")

    monkeypatch.setattr(main, "connect", _boom)
    app = main.create_app()
    tc = TestClient(app)
    res = tc.get("/api/ready")
    assert res.status_code == 503
    body = res.json()
    assert body["status"] == "unavailable"
    assert body["database"] == "error"
    assert "locked" not in json.dumps(body)


def test_request_id_propagation_generation_and_http_access_log():
    handler, stream = _capture_json_logs()
    try:
        app = main.create_app()
        tc = TestClient(app)

        # 1. Incoming X-Request-ID is echoed and correlated in logs.
        res1 = tc.get("/api/health", headers={"X-Request-ID": "req-trace-123"})
        assert res1.status_code == 200
        assert res1.headers["X-Request-ID"] == "req-trace-123"

        # 2. Missing X-Request-ID generates a new non-empty ID.
        res2 = tc.get("/api/health")
        assert res2.status_code == 200
        generated_id = res2.headers["X-Request-ID"]
        assert generated_id and generated_id != "req-trace-123"

        # 3. Incoming X-Request-ID with control chars is rejected and replaced.
        res3 = tc.get("/api/health", headers={"X-Request-ID": "bad\nid"})
        assert res3.status_code == 200
        assert "\n" not in res3.headers["X-Request-ID"]
        assert res3.headers["X-Request-ID"] != "bad\nid"

        # ContextVar is cleanly reset after requests.
        assert request_id_var.get() is None

        records = _parse_json_lines(stream)
        http_logs = [r for r in records if r["logger"] == "standly.http"]
        assert len(http_logs) >= 3

        first = next(r for r in http_logs if r["request_id"] == "req-trace-123")
        assert {"ts", "level", "logger", "request_id", "msg"} <= set(first.keys())
        assert first["level"] == "INFO"
        assert first["method"] == "GET"
        assert first["path"] == "/api/health"
        assert first["status_code"] == 200
        assert isinstance(first["duration_ms"], (int, float))
        assert first["duration_ms"] >= 0

        second = next(r for r in http_logs if r["request_id"] == generated_id)
        assert second["status_code"] == 200
    finally:
        logging.getLogger().removeHandler(handler)


def test_webhook_newline_event_key_produces_single_escaped_json_log_line(tmp_path, monkeypatch):
    monkeypatch.setattr(
        config,
        "settings",
        config.Settings(
            db_path=tmp_path / "webhook_logs.db",
            mode="local",
            bolna_api_key=None,
            bolna_webhook_secret="test-secret",
        ),
    )
    handler, stream = _capture_json_logs()
    try:
        app = main.create_app()
        with TestClient(app) as tc:
            forged_event_id = "exec-1\nlevel=ERROR logger=fake msg=forged line\r\n"
            payload = {"event_id": forged_event_id, "id": "exec-unknown", "status": "completed"}
            res = tc.post(
                "/api/webhooks/bolna",
                json=payload,
                headers={
                    "X-Standly-Webhook-Secret": "test-secret",
                    "X-Request-ID": "wh-corr-999",
                },
            )
            assert res.status_code == 200
            assert res.json() == {"result": "unknown_call"}
            assert res.headers["X-Request-ID"] == "wh-corr-999"

        raw_lines = [line for line in stream.getvalue().splitlines() if line.strip()]
        # Every emitted line must be valid standalone JSON (no forged lines from embedded newlines).
        parsed = [json.loads(line) for line in raw_lines]
        assert not any(r.get("logger") == "fake" for r in parsed)

        wh_logs = [r for r in parsed if r["logger"] == "standly.webhooks" and r["request_id"] == "wh-corr-999"]
        assert len(wh_logs) == 1
        assert forged_event_id in wh_logs[0]["msg"]
        assert {"ts", "level", "logger", "request_id", "msg"} <= set(wh_logs[0].keys())
    finally:
        logging.getLogger().removeHandler(handler)


@pytest.mark.parametrize("raw_value", ["0", "-1", "-30"])
def test_retention_days_env_validation_rejects_non_positive(monkeypatch, tmp_path, raw_value):
    monkeypatch.setenv("STANDLY_TRANSCRIPT_RETENTION_DAYS", raw_value)
    with pytest.raises(ValueError, match="STANDLY_TRANSCRIPT_RETENTION_DAYS"):
        config.Settings(db_path=tmp_path / "invalid.db")


@pytest.mark.parametrize("value", [0, -1, -10])
def test_retention_days_direct_validation_rejects_non_positive(tmp_path, value):
    with pytest.raises(ValueError, match="STANDLY_TRANSCRIPT_RETENTION_DAYS"):
        config.Settings(db_path=tmp_path / "invalid.db", transcript_retention_days=value)


def test_purge_interval_validation_rejects_negative(tmp_path):
    with pytest.raises(ValueError, match="STANDLY_TRANSCRIPT_PURGE_INTERVAL_SECONDS"):
        config.Settings(db_path=tmp_path / "invalid.db", transcript_purge_interval_seconds=-1)


def test_lifespan_periodic_purge_loop_purges_without_restart_and_survives_errors(tmp_path, monkeypatch):
    db_path = tmp_path / "periodic.db"
    monkeypatch.setattr(
        config,
        "settings",
        config.Settings(
            db_path=db_path,
            mode="local",
            bolna_api_key=None,
            transcript_retention_days=30,
            transcript_purge_interval_seconds=0.05,
        ),
    )

    # Track calls and simulate one transient error on the first periodic run.
    original_purge = main.privacy.purge_transcripts
    call_count = 0

    def flaky_purge(conn, today, retention_days):
        nonlocal call_count
        call_count += 1
        # Call 1 is startup purge; call 2 simulates a transient SQLite lock; call 3+ succeed.
        if call_count == 2:
            raise sqlite3.OperationalError("database is locked")
        return original_purge(conn, today, retention_days)

    monkeypatch.setattr(main.privacy, "purge_transcripts", flaky_purge)

    app = main.create_app()
    with TestClient(app) as tc:
        assert tc.get("/api/health").status_code == 200

        # Insert an expired transcript *after* startup so only the background loop can purge it.
        c = connect(db_path)
        try:
            init_db(c)
            emp_id = int(
                c.execute(
                    "INSERT INTO employees (team_id, name, phone, consent) VALUES (1, 'Test Eng', '+910999', 1)"
                ).lastrowid
            )
            c.execute(
                "INSERT INTO calls (employee_id, execution_id, status, transcript, call_date) "
                "VALUES (?, 'aged-call', 'completed', 'user: aged transcript', '2020-01-01')",
                (emp_id,),
            )
            c.commit()
        finally:
            c.close()

        # Poll briefly until the periodic loop recovers from call 2's error and purges the transcript.
        deadline = time.monotonic() + 3.0
        purged = False
        while time.monotonic() < deadline:
            c = connect(db_path)
            try:
                row = c.execute(
                    "SELECT transcript, transcript_purged_at FROM calls WHERE execution_id = 'aged-call'"
                ).fetchone()
            finally:
                c.close()
            if row and row["transcript"] is None and row["transcript_purged_at"] is not None:
                purged = True
                break
            time.sleep(0.05)

        assert purged, "expected periodic lifespan loop to purge expired transcript without restart"
        assert call_count >= 3

    # Exiting TestClient triggers lifespan shutdown; clean exit verifies task cancellation succeeded.
