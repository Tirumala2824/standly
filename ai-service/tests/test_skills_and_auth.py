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


def test_mode_parsing_is_fail_closed_and_canonicalizes_prod(monkeypatch: pytest.MonkeyPatch) -> None:
    from app.config import _DEV_INTERNAL_TOKEN, load_settings

    # Unset or empty defaults to local
    monkeypatch.delenv("STANDLY_MODE", raising=False)
    assert load_settings().mode == "local"
    monkeypatch.setenv("STANDLY_MODE", "   ")
    assert load_settings().mode == "local"

    # Valid modes accepted
    for raw, expected in [
        ("local", "local"),
        ("demo", "demo"),
        ("production", "production"),
        ("prod", "production"),
        ("PROD", "production"),
    ]:
        monkeypatch.setenv("STANDLY_MODE", raw)
        assert load_settings().mode == expected

    # STANDLY_MODE=prod enforces production checks and rejects default internal token
    monkeypatch.setenv("STANDLY_MODE", "prod")
    monkeypatch.setenv("STANDLY_INTERNAL_TOKEN", _DEV_INTERNAL_TOKEN)
    cfg = load_settings()
    assert cfg.is_production is True
    with pytest.raises(InsecureConfiguration):
        validate_production_config(cfg)
    with pytest.raises(InsecureConfiguration), TestClient(create_app()):
        pass

    monkeypatch.setenv("STANDLY_INTERNAL_TOKEN", "y" * 24)
    validate_production_config(load_settings())

    # Unrecognized mode fails startup instead of downgrading to local
    monkeypatch.setenv("STANDLY_MODE", "staging")
    with pytest.raises(InsecureConfiguration, match="invalid STANDLY_MODE"):
        load_settings()
    with pytest.raises(InsecureConfiguration, match="invalid STANDLY_MODE"), TestClient(create_app()):
        pass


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


def test_signed_actor_context_verification_and_permissions(monkeypatch: pytest.MonkeyPatch) -> None:
    import time
    from app.auth import (
        ACTOR_HEADER,
        ACTOR_SIGNATURE_HEADER,
        ActorContext,
        sign_actor_context,
    )

    now = int(time.time())
    lead_actor = ActorContext(
        account_id="org-lead-01",
        role_id="team_lead",
        team="Backend Development",
        permissions=["skills:run", "team:read_own"],
        iat=now,
        exp=now + 300,
    )
    encoded, sig = sign_actor_context(lead_actor)
    headers = {
        **_headers(),
        ACTOR_HEADER: encoded,
        ACTOR_SIGNATURE_HEADER: sig,
        "X-Request-Id": "req-actor-1",
    }
    ok = client.post(
        "/internal/skills/standup-extraction/execute",
        headers=headers,
        json={
            "input": {
                "transcript": "user: Finished API tests today.",
                "employee_name": "Rahul Mehta",
            }
        },
    )
    assert ok.status_code == 200
    assert ok.headers["X-Request-Id"] == "req-actor-1"

    # Tampered signature -> 401
    bad_sig_headers = {**_headers(), ACTOR_HEADER: encoded, ACTOR_SIGNATURE_HEADER: "sha256=" + "0" * 64}
    assert (
        client.post(
            "/internal/skills/standup-extraction/execute",
            headers=bad_sig_headers,
            json={"input": {"transcript": "user: hi", "employee_name": "Rahul"}},
        ).status_code
        == 401
    )

    # Expired actor -> 401
    expired_actor = ActorContext(
        account_id="org-lead-01",
        role_id="team_lead",
        team="Backend Development",
        permissions=["skills:run"],
        iat=now - 600,
        exp=now - 10,
    )
    exp_encoded, exp_sig = sign_actor_context(expired_actor)
    assert (
        client.post(
            "/internal/skills/standup-extraction/execute",
            headers={**_headers(), ACTOR_HEADER: exp_encoded, ACTOR_SIGNATURE_HEADER: exp_sig},
            json={"input": {"transcript": "user: hi", "employee_name": "Rahul"}},
        ).status_code
        == 401
    )

    # Actor missing skills:run permission -> 403
    limited_actor = ActorContext(
        account_id="org-team-01",
        role_id="team",
        team="Frontend Development",
        permissions=["dashboard:view"],
        iat=now,
        exp=now + 300,
    )
    lim_encoded, lim_sig = sign_actor_context(limited_actor)
    assert (
        client.post(
            "/internal/skills/standup-extraction/execute",
            headers={**_headers(), ACTOR_HEADER: lim_encoded, ACTOR_SIGNATURE_HEADER: lim_sig},
            json={"input": {"transcript": "user: hi", "employee_name": "Divya"}},
        ).status_code
        == 403
    )

    # Production mode rejects unsigned requests -> 401
    monkeypatch.setenv("STANDLY_MODE", "production")
    prod_token = "p" * 24
    monkeypatch.setenv("STANDLY_INTERNAL_TOKEN", prod_token)
    assert (
        client.post(
            "/internal/skills/standup-extraction/execute",
            headers={INTERNAL_TOKEN_HEADER: prod_token},
            json={"input": {"transcript": "user: hi", "employee_name": "Rahul"}},
        ).status_code
        == 401
    )

    # Production mode accepts properly signed actor with matching token
    prod_encoded, prod_sig = sign_actor_context(lead_actor, token=prod_token)
    prod_ok = client.post(
        "/internal/skills/standup-extraction/execute",
        headers={
            INTERNAL_TOKEN_HEADER: prod_token,
            ACTOR_HEADER: prod_encoded,
            ACTOR_SIGNATURE_HEADER: prod_sig,
        },
        json={"input": {"transcript": "user: Finished API tests.", "employee_name": "Rahul"}},
    )
    assert prod_ok.status_code == 200


def test_invalid_skill_id_rejected_with_422() -> None:
    resp = client.post(
        "/internal/skills/Bad%20Skill/execute",
        headers=_headers(),
        json={"input": {}},
    )
    assert resp.status_code == 422

