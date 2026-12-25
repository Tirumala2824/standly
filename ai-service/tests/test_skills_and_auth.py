"""Tests for internal service auth, health checks, and the modular Skills runtime."""
from __future__ import annotations

import os

import pytest
from fastapi.testclient import TestClient

from app.auth import INTERNAL_TOKEN_HEADER, expected_internal_token
from app.config import InsecureConfiguration, Settings, validate_production_config
from app.main import create_app

client = TestClient(create_app())


def _headers() -> dict[str, str]:
    return {INTERNAL_TOKEN_HEADER: expected_internal_token()}


def test_health_and_ready_are_public() -> None:
    r = client.get("/health")
    assert r.status_code == 200
    assert r.json()["status"] == "ok"
    assert r.json()["skills_loaded"] >= 7

    r2 = client.get("/ready")
    assert r2.status_code == 200
    assert r2.json()["status"] == "ready"


def test_internal_endpoints_require_token() -> None:
    assert client.get("/internal/skills").status_code == 401
    assert client.get("/internal/skills", headers={INTERNAL_TOKEN_HEADER: "wrong"}).status_code == 401
    ok = client.get("/internal/skills", headers=_headers())
    assert ok.status_code == 200
    ids = {s["id"] for s in ok.json()}
    assert {
        "standup-extraction",
        "commitment-matching",
        "dependency-detection",
        "blocker-clustering",
        "daily-brief-synthesis",
        "eta-broker",
        "ask-standly",
    }.issubset(ids)


def test_production_config_rejects_default_or_short_token(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.delenv("STANDLY_INTERNAL_TOKEN", raising=False)
    with pytest.raises(InsecureConfiguration):
        validate_production_config(Settings(mode="production"))
    monkeypatch.setenv("STANDLY_INTERNAL_TOKEN", "short")
    with pytest.raises(InsecureConfiguration):
        validate_production_config(Settings(mode="production"))
    monkeypatch.setenv("STANDLY_INTERNAL_TOKEN", "x" * 24)
    validate_production_config(Settings(mode="production"))


def test_describe_and_execute_standup_extraction_skill() -> None:
    desc = client.get("/internal/skills/standup-extraction", headers=_headers())
    assert desc.status_code == 200
    assert desc.json()["id"] == "standup-extraction"

    resp = client.post(
        "/internal/skills/standup-extraction/execute",
        headers=_headers(),
        json={
            "input": {
                "transcript": (
                    "assistant: What did you complete yesterday?\n"
                    "user: I finished the login page. Reach me at test@example.com or +91 98765 43210. "
                    "I am blocked waiting on Priya Nair for frontend API requirements. "
                    "Today I will write integration tests."
                ),
                "employee_name": "Rahul Mehta",
                "known_names": ["Priya Nair", "Arjun Verma"],
                "today": "2026-12-18",
            }
        },
    )
    assert resp.status_code == 200
    body = resp.json()
    assert body["ok"] is True
    assert "[email]" in body["output"]["redacted_transcript"]
    assert "[phone]" in body["output"]["redacted_transcript"]
    assert "test@example.com" not in body["output"]["redacted_transcript"]
    update = body["output"]["update"]
    assert any("Priya Nair" in d for d in update["dependencies"])
    assert update["blockers"]


def test_execute_unknown_skill_returns_404() -> None:
    resp = client.post(
        "/internal/skills/does-not-exist/execute",
        headers=_headers(),
        json={"input": {}},
    )
    assert resp.status_code == 404


def test_execute_invalid_input_returns_422() -> None:
    resp = client.post(
        "/internal/skills/standup-extraction/execute",
        headers=_headers(),
        json={"input": {"transcript": 123}},
    )
    assert resp.status_code == 422


def test_request_id_header_propagated() -> None:
    r = client.get("/health", headers={"X-Request-Id": "req-abc-123"})
    assert r.headers["X-Request-Id"] == "req-abc-123"
