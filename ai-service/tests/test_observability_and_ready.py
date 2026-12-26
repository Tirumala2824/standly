"""Tests for ai-service LOG_LEVEL configuration, exception access logging, and /ready 503."""
from __future__ import annotations

import logging

import pytest
from fastapi.testclient import TestClient

from app.main import _configure_logging, create_app
from app.skills import SkillRegistry


def test_ready_returns_503_when_no_skills_loaded() -> None:
    empty_registry = SkillRegistry()
    app = create_app(skill_registry=empty_registry)
    with TestClient(app) as client:
        resp = client.get("/ready")
        assert resp.status_code == 503
        body = resp.json()
        assert body["status"] == "not_ready"
        assert body["skills_loaded"] == 0


def test_ready_returns_200_once_builtin_skills_loaded() -> None:
    app = create_app()
    with TestClient(app) as client:
        resp = client.get("/ready")
        assert resp.status_code == 200
        body = resp.json()
        assert body["status"] == "ready"
        assert body["skills_loaded"] >= 7


def test_configure_logging_respects_log_level(
    monkeypatch: pytest.MonkeyPatch,
    caplog: pytest.LogCaptureFixture,
) -> None:
    monkeypatch.setenv("LOG_LEVEL", "DEBUG")
    _configure_logging()
    logger = logging.getLogger("standly.ai.test_debug")
    assert logger.getEffectiveLevel() == logging.DEBUG

    with caplog.at_level(logging.DEBUG, logger="standly.ai.test_debug"):
        logger.debug("debug diagnostic visible")
    assert any("debug diagnostic visible" in rec.getMessage() for rec in caplog.records)

    # Restore INFO default and verify invalid level falls back safely to INFO.
    monkeypatch.setenv("LOG_LEVEL", "NOT_A_REAL_LEVEL")
    _configure_logging()
    assert logging.getLogger("standly.ai").getEffectiveLevel() == logging.INFO


def test_request_logging_logs_unhandled_exceptions_with_request_id_and_status_500(
    caplog: pytest.LogCaptureFixture,
) -> None:
    app = create_app()

    @app.get("/_test_boom")
    async def boom() -> dict[str, str]:
        raise RuntimeError("synthetic failure")

    req_id = "req-boom-12345"
    with (
        caplog.at_level(logging.ERROR, logger="standly.ai.http"),
        TestClient(app, raise_server_exceptions=False) as client,
    ):
        resp = client.get("/_test_boom", headers={"X-Request-Id": req_id})
        assert resp.status_code == 500

    matching = [
        rec
        for rec in caplog.records
        if rec.name == "standly.ai.http"
        and f"request_id={req_id}" in rec.getMessage()
        and "status=500" in rec.getMessage()
    ]
    assert len(matching) == 1
    assert matching[0].exc_info is not None
