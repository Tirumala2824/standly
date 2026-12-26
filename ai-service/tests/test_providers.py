"""Unit and integration tests for ModelProvider protocol, ProviderRegistry, and adapters."""
from __future__ import annotations

import asyncio
import json
import logging
import time
from typing import Any

import httpx
import pytest
from fastapi.testclient import TestClient

from app.auth import INTERNAL_TOKEN_HEADER, expected_internal_token
from app.config import Settings, load_settings
from app.main import create_app
from app.providers import (
    ModelProvider,
    ProviderNotFoundError,
    ProviderRegistry,
    build_llm_fn,
    build_system_prompt,
    get_shared_http_client,
    registry,
)
from app.services import extraction

client = TestClient(create_app())

_LLM_ENV_VARS = (
    "STANDLY_MODE",
    "LLM_PROVIDER",
    "LLM_MODEL",
    "LLM_API_KEY",
    "LLM_BASE_URL",
    "LLM_TIMEOUT_SECONDS",
    "OPENAI_API_KEY",
    "OPENAI_MODEL",
    "GEMINI_API_KEY",
    "ANTHROPIC_API_KEY",
)


@pytest.fixture(autouse=True)
def _clean_llm_env(monkeypatch: pytest.MonkeyPatch) -> None:
    for var in _LLM_ENV_VARS:
        monkeypatch.delenv(var, raising=False)


def _headers() -> dict[str, str]:
    return {INTERNAL_TOKEN_HEADER: expected_internal_token()}


def _mock_response(status_code: int, payload: Any, url: str = "https://example.test") -> httpx.Response:
    request = httpx.Request("POST", url)
    if isinstance(payload, str):
        return httpx.Response(status_code, text=payload, request=request)
    return httpx.Response(status_code, json=payload, request=request)


def _valid_extracted_json(employee_name: str = "Rahul Mehta") -> str:
    return json.dumps(
        {
            "employee_name": employee_name,
            "yesterday_update": "Finished the login page.",
            "previous_commitment_status": "completed",
            "today_plan": "Write integration tests.",
            "blockers": ["Waiting on Priya Nair for frontend API requirements"],
            "dependencies": ["Priya Nair - frontend API requirements", "Arjun Verma - casual mention"],
            "uncertain_dependencies": [],
            "expected_date": "2026-12-19",
            "notes": None,
        }
    )


# ---------------------------------------------------------------------------
# Settings resolution tests
# ---------------------------------------------------------------------------


def test_settings_defaults_without_keys() -> None:
    s = load_settings()
    assert s.llm_provider == "auto"
    assert s.llm_model == "gpt-4o-mini"
    assert s.llm_api_key is None
    assert s.llm_base_url is None
    assert s.llm_timeout_seconds == 15.0
    assert s.resolved_llm_provider == "rules"


def test_settings_auto_selects_openai_when_openai_key_present(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setenv("OPENAI_API_KEY", "oa-key")
    monkeypatch.setenv("OPENAI_MODEL", "gpt-4.1-mini")
    s = load_settings()
    assert s.llm_provider == "auto"
    assert s.llm_model == "gpt-4.1-mini"
    assert s.llm_api_key == "oa-key"
    assert s.resolved_llm_provider == "openai"
    assert "oa-key" not in repr(s)


def test_settings_auto_ignores_non_openai_key_and_selects_rules(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setenv("GEMINI_API_KEY", "gm-key")
    s = load_settings()
    assert s.llm_provider == "auto"
    assert s.llm_api_key is None
    assert s.resolved_llm_provider == "rules"


def test_settings_explicit_providers_and_overrides(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setenv("LLM_PROVIDER", "rules")
    monkeypatch.setenv("OPENAI_API_KEY", "oa-key")
    assert load_settings().resolved_llm_provider == "rules"

    monkeypatch.setenv("LLM_PROVIDER", "openai")
    monkeypatch.setenv("LLM_MODEL", "custom-model")
    monkeypatch.setenv("LLM_BASE_URL", "https://gateway.local/v1/")
    monkeypatch.setenv("LLM_TIMEOUT_SECONDS", "7.5")
    s_oa = load_settings()
    assert s_oa.resolved_llm_provider == "openai"
    assert s_oa.llm_model == "custom-model"
    assert s_oa.llm_base_url == "https://gateway.local/v1"
    assert s_oa.llm_timeout_seconds == 7.5

    monkeypatch.setenv("LLM_PROVIDER", "gemini")
    monkeypatch.setenv("GEMINI_API_KEY", "gm-key")
    s_gm = load_settings()
    assert s_gm.resolved_llm_provider == "gemini"
    assert s_gm.llm_api_key == "gm-key"

    monkeypatch.setenv("LLM_PROVIDER", "anthropic")
    monkeypatch.setenv("ANTHROPIC_API_KEY", "an-key")
    s_an = load_settings()
    assert s_an.resolved_llm_provider == "anthropic"
    assert s_an.llm_api_key == "an-key"

    # Explicit LLM_API_KEY takes precedence over vendor-specific env vars.
    monkeypatch.setenv("LLM_API_KEY", "override-key")
    assert load_settings().llm_api_key == "override-key"


def test_settings_invalid_timeout_falls_back_to_default(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setenv("LLM_TIMEOUT_SECONDS", "not-a-number")
    assert load_settings().llm_timeout_seconds == 15.0
    monkeypatch.setenv("LLM_TIMEOUT_SECONDS", "-5")
    assert load_settings().llm_timeout_seconds == 15.0


def test_settings_demo_mode_always_forces_rules(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setenv("STANDLY_MODE", "demo")
    monkeypatch.setenv("LLM_PROVIDER", "openai")
    monkeypatch.setenv("OPENAI_API_KEY", "oa-key")
    s = load_settings()
    assert s.is_demo is True
    assert s.resolved_llm_provider == "rules"
    assert registry.resolve(s).name == "rules"
    assert build_llm_fn(s) is None


# ---------------------------------------------------------------------------
# Protocol and ProviderRegistry tests
# ---------------------------------------------------------------------------


def test_registry_has_builtin_providers_and_protocol_conformance() -> None:
    assert registry.list_providers() == ["anthropic", "gemini", "openai", "rules"]
    for name in ("rules", "openai", "gemini", "anthropic"):
        assert isinstance(registry.get(name), ModelProvider)

    with pytest.raises(ProviderNotFoundError):
        registry.get("nonexistent")


def test_registry_unknown_provider_falls_back_to_rules(caplog: pytest.LogCaptureFixture) -> None:
    reg = ProviderRegistry()
    reg.register(registry.get("rules"))
    with caplog.at_level(logging.WARNING, logger="standly.ai.providers"):
        resolved = reg.resolve(Settings(mode="local", llm_provider="mystery-vendor"))
    assert resolved.name == "rules"
    assert "mystery-vendor" in caplog.text


def test_system_prompt_has_no_performance_or_discipline_language() -> None:
    prompt = build_system_prompt().lower()
    for forbidden in ("score", "ranking", "rank ", "discipline", "disciplinary", "evaluate employee", "performance"):
        assert forbidden not in prompt


# ---------------------------------------------------------------------------
# Mocked HTTP adapter tests (OpenAI, Gemini, Anthropic)
# ---------------------------------------------------------------------------


def test_openai_adapter_extracts_and_enforces_dependency_rule(monkeypatch: pytest.MonkeyPatch) -> None:
    captured: dict[str, Any] = {}

    async def fake_post(
        self: httpx.AsyncClient,
        url: str,
        *,
        headers: dict[str, str],
        json: dict[str, Any],
        timeout: float,
    ) -> httpx.Response:
        captured["url"] = url
        captured["headers"] = headers
        captured["json"] = json
        captured["timeout"] = timeout
        return _mock_response(
            200,
            {"choices": [{"message": {"content": _valid_extracted_json()}}]},
            url=url,
        )

    monkeypatch.setattr(httpx.AsyncClient, "post", fake_post)

    settings = Settings(
        mode="local",
        llm_provider="openai",
        llm_model="gpt-4o-mini",
        llm_api_key="oa-key",
        llm_base_url="https://proxy.example/v1",
        llm_timeout_seconds=9.0,
    )
    llm = build_llm_fn(settings, known_names=["Priya Nair", "Arjun Verma"], today="2026-12-18")
    assert llm is not None

    ext, method = asyncio.run(
        extraction.extract_update_async(
            "I finished the login page. Waiting on Priya Nair for frontend API requirements.",
            "Rahul Mehta",
            ["Priya Nair", "Arjun Verma"],
            llm=llm,
            today="2026-12-18",
        )
    )
    assert method == "llm"
    assert captured["url"] == "https://proxy.example/v1/chat/completions"
    assert captured["headers"]["Authorization"] == "Bearer oa-key"
    assert captured["json"]["model"] == "gpt-4o-mini"
    assert captured["timeout"] == 9.0
    assert ext.employee_name == "Rahul Mehta"
    assert ext.previous_commitment_status == "completed"
    # _enforce_dependency_rule keeps Priya (in blockers) and demotes Arjun (not in blockers) to uncertain.
    assert any("Priya Nair" in dep for dep in ext.dependencies)
    assert not any("Arjun Verma" in dep for dep in ext.dependencies)
    assert any("Arjun Verma" in dep for dep in ext.uncertain_dependencies)


def test_gemini_adapter_extracts_and_enforces_dependency_rule(monkeypatch: pytest.MonkeyPatch) -> None:
    captured: dict[str, Any] = {}

    async def fake_post(
        self: httpx.AsyncClient,
        url: str,
        *,
        headers: dict[str, str],
        json: dict[str, Any],
        timeout: float,
    ) -> httpx.Response:
        captured["url"] = url
        captured["headers"] = headers
        captured["json"] = json
        captured["timeout"] = timeout
        return _mock_response(
            200,
            {"candidates": [{"content": {"parts": [{"text": _valid_extracted_json()}]}}]},
            url=url,
        )

    monkeypatch.setattr(httpx.AsyncClient, "post", fake_post)

    settings = Settings(
        mode="local",
        llm_provider="gemini",
        llm_model="gemini-2.0-flash",
        llm_api_key="gm-key",
        llm_timeout_seconds=12.0,
    )
    llm = build_llm_fn(settings, known_names=["Priya Nair", "Arjun Verma"], today="2026-12-18")
    assert llm is not None

    ext, method = asyncio.run(
        extraction.extract_update_async(
            "I finished the login page. Waiting on Priya Nair for frontend API requirements.",
            "Rahul Mehta",
            ["Priya Nair", "Arjun Verma"],
            llm=llm,
            today="2026-12-18",
        )
    )
    assert method == "llm"
    assert captured["url"].endswith("/models/gemini-2.0-flash:generateContent")
    assert "gm-key" not in captured["url"]
    assert captured["headers"]["x-goog-api-key"] == "gm-key"
    assert captured["timeout"] == 12.0
    assert any("Priya Nair" in dep for dep in ext.dependencies)
    assert any("Arjun Verma" in dep for dep in ext.uncertain_dependencies)


def test_anthropic_adapter_extracts_and_enforces_dependency_rule(monkeypatch: pytest.MonkeyPatch) -> None:
    captured: dict[str, Any] = {}

    async def fake_post(
        self: httpx.AsyncClient,
        url: str,
        *,
        headers: dict[str, str],
        json: dict[str, Any],
        timeout: float,
    ) -> httpx.Response:
        captured["url"] = url
        captured["headers"] = headers
        captured["json"] = json
        captured["timeout"] = timeout
        return _mock_response(
            200,
            {"content": [{"type": "text", "text": _valid_extracted_json()}]},
            url=url,
        )

    monkeypatch.setattr(httpx.AsyncClient, "post", fake_post)

    settings = Settings(
        mode="local",
        llm_provider="anthropic",
        llm_model="claude-3-5-haiku-latest",
        llm_api_key="an-key",
        llm_timeout_seconds=11.0,
    )
    llm = build_llm_fn(settings, known_names=["Priya Nair", "Arjun Verma"], today="2026-12-18")
    assert llm is not None

    ext, method = asyncio.run(
        extraction.extract_update_async(
            "I finished the login page. Waiting on Priya Nair for frontend API requirements.",
            "Rahul Mehta",
            ["Priya Nair", "Arjun Verma"],
            llm=llm,
            today="2026-12-18",
        )
    )
    assert method == "llm"
    assert captured["url"].endswith("/messages")
    assert captured["headers"]["x-api-key"] == "an-key"
    assert captured["headers"]["anthropic-version"] == "2023-06-01"
    assert captured["json"]["model"] == "claude-3-5-haiku-latest"
    assert captured["timeout"] == 11.0
    assert any("Priya Nair" in dep for dep in ext.dependencies)
    assert any("Arjun Verma" in dep for dep in ext.uncertain_dependencies)


# ---------------------------------------------------------------------------
# Failure & sanitized fallback logging tests
# ---------------------------------------------------------------------------


@pytest.mark.parametrize(
    ("failure_mode", "expected_reason"),
    [
        ("timeout", "openai request timed out"),
        ("http_429", "openai returned HTTP 429"),
        ("http_503", "openai returned HTTP 503"),
        ("malformed_json", "invalid_json"),
        ("invalid_schema", "schema_validation_failed"),
    ],
)
def test_provider_failures_fall_back_to_rules_with_sanitized_logs(
    monkeypatch: pytest.MonkeyPatch,
    caplog: pytest.LogCaptureFixture,
    failure_mode: str,
    expected_reason: str,
) -> None:
    secret_key = "k-secret"
    secret_phrase = "CONFIDENTIAL_TRANSCRIPT_SNIPPET"

    async def fake_post(self: httpx.AsyncClient, url: str, **kwargs: Any) -> httpx.Response:
        if failure_mode == "timeout":
            raise httpx.ReadTimeout("timed out")
        if failure_mode == "http_429":
            return _mock_response(429, {"error": f"rate limited {secret_phrase}"}, url=url)
        if failure_mode == "http_503":
            return _mock_response(503, {"error": "service unavailable"}, url=url)
        if failure_mode == "malformed_json":
            return _mock_response(
                200,
                {"choices": [{"message": {"content": f"not valid json {secret_phrase}"}}]},
                url=url,
            )
        # invalid_schema: bad expected_date fails Pydantic ExtractedUpdate validation
        return _mock_response(
            200,
            {
                "choices": [
                    {
                        "message": {
                            "content": json.dumps(
                                {
                                    "employee_name": "Rahul Mehta",
                                    "expected_date": f"bad-date-{secret_phrase}",
                                }
                            )
                        }
                    }
                ]
            },
            url=url,
        )

    monkeypatch.setattr(httpx.AsyncClient, "post", fake_post)

    settings = Settings(mode="local", llm_provider="openai", llm_api_key=secret_key)
    llm = build_llm_fn(settings, known_names=["Priya Nair"])
    assert llm is not None

    with caplog.at_level(logging.WARNING, logger="standly.ai.extraction"):
        ext, method = asyncio.run(
            extraction.extract_update_async(
                f"I finished the login page. {secret_phrase}. Blocked waiting on Priya Nair.",
                "Rahul Mehta",
                ["Priya Nair"],
                llm=llm,
            )
        )

    assert method == "rules"
    assert ext.employee_name == "Rahul Mehta"
    assert ext.blockers
    assert expected_reason in caplog.text
    assert secret_key not in caplog.text
    assert secret_phrase not in caplog.text


# ---------------------------------------------------------------------------
# Integration tests: /internal/intelligence/extract & StandupExtractionSkill
# ---------------------------------------------------------------------------


def test_intelligence_extract_and_skill_use_configured_provider_with_redacted_transcript(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    seen_bodies: list[str] = []

    async def fake_post(
        self: httpx.AsyncClient,
        url: str,
        *,
        headers: dict[str, str],
        json: dict[str, Any],
        timeout: float,
    ) -> httpx.Response:
        seen_bodies.append(str(json))
        return _mock_response(
            200,
            {"choices": [{"message": {"content": _valid_extracted_json()}}]},
            url=url,
        )

    monkeypatch.setattr(httpx.AsyncClient, "post", fake_post)
    monkeypatch.setenv("LLM_PROVIDER", "openai")
    monkeypatch.setenv("OPENAI_API_KEY", "oa-key")

    raw_transcript = (
        "user: I finished the login page. Email me at rahul@example.com or +91 98765 43210. "
        "Blocked waiting on Priya Nair for frontend API requirements."
    )

    # 1. /internal/intelligence/extract
    r_route = client.post(
        "/internal/intelligence/extract",
        headers=_headers(),
        json={
            "transcript": raw_transcript,
            "employee_name": "Rahul Mehta",
            "known_names": ["Priya Nair", "Arjun Verma"],
            "today": "2026-12-18",
        },
    )
    assert r_route.status_code == 200
    route_body = r_route.json()
    assert route_body["method"] == "llm"
    assert "[email]" in route_body["redacted_transcript"]
    assert "rahul@example.com" not in route_body["redacted_transcript"]
    assert any("Priya Nair" in d for d in route_body["update"]["dependencies"])

    # 2. /internal/skills/standup-extraction/execute
    r_skill = client.post(
        "/internal/skills/standup-extraction/execute",
        headers=_headers(),
        json={
            "input": {
                "transcript": raw_transcript,
                "employee_name": "Rahul Mehta",
                "known_names": ["Priya Nair", "Arjun Verma"],
                "today": "2026-12-18",
            }
        },
    )
    assert r_skill.status_code == 200
    skill_out = r_skill.json()["output"]
    assert skill_out["method"] == "llm"
    assert "[email]" in skill_out["redacted_transcript"]
    assert "rahul@example.com" not in skill_out["redacted_transcript"]
    assert any("Priya Nair" in d for d in skill_out["update"]["dependencies"])

    # Confirm both outbound provider calls received ONLY redacted transcripts.
    assert len(seen_bodies) == 2
    for body in seen_bodies:
        assert "[email]" in body
        assert "[phone]" in body
        assert "rahul@example.com" not in body
        assert "98765 43210" not in body


def test_demo_mode_routes_never_make_outbound_http_calls(monkeypatch: pytest.MonkeyPatch) -> None:
    async def fail_if_called(*args: Any, **kwargs: Any) -> httpx.Response:
        raise AssertionError("demo mode must never make outbound HTTP requests")

    monkeypatch.setattr(httpx.AsyncClient, "post", fail_if_called)
    monkeypatch.setenv("STANDLY_MODE", "demo")
    monkeypatch.setenv("LLM_PROVIDER", "openai")
    monkeypatch.setenv("OPENAI_API_KEY", "oa-key")

    r_route = client.post(
        "/internal/intelligence/extract",
        headers=_headers(),
        json={
            "transcript": "I finished the login page. Blocked waiting on Priya Nair.",
            "employee_name": "Rahul Mehta",
            "known_names": ["Priya Nair"],
        },
    )
    assert r_route.status_code == 200
    assert r_route.json()["method"] == "rules"

    r_skill = client.post(
        "/internal/skills/standup-extraction/execute",
        headers=_headers(),
        json={
            "input": {
                "transcript": "I finished the login page. Blocked waiting on Priya Nair.",
                "employee_name": "Rahul Mehta",
                "known_names": ["Priya Nair"],
            }
        },
    )
    assert r_skill.status_code == 200
    assert r_skill.json()["output"]["method"] == "rules"


def test_route_returns_200_and_rules_fallback_on_provider_error(monkeypatch: pytest.MonkeyPatch) -> None:
    async def boom(*args: Any, **kwargs: Any) -> httpx.Response:
        raise httpx.ConnectError("upstream unreachable")

    monkeypatch.setattr(httpx.AsyncClient, "post", boom)
    monkeypatch.setenv("LLM_PROVIDER", "openai")
    monkeypatch.setenv("OPENAI_API_KEY", "oa-key")

    resp = client.post(
        "/internal/intelligence/extract",
        headers=_headers(),
        json={
            "transcript": "I finished the login page. Blocked waiting on Priya Nair.",
            "employee_name": "Rahul Mehta",
            "known_names": ["Priya Nair"],
        },
    )
    assert resp.status_code == 200
    body = resp.json()
    assert body["method"] == "rules"
    assert any("Priya Nair" in d for d in body["update"]["dependencies"])


# ---------------------------------------------------------------------------
# AsyncClient pooling, lifespan lifecycle, and non-blocking concurrency tests
# ---------------------------------------------------------------------------


def test_lifespan_shares_pooled_async_client_and_closes_on_shutdown(monkeypatch: pytest.MonkeyPatch) -> None:
    seen_clients: list[httpx.AsyncClient] = []

    async def fake_post(
        self: httpx.AsyncClient,
        url: str,
        *,
        headers: dict[str, str],
        json: dict[str, Any],
        timeout: float,
    ) -> httpx.Response:
        seen_clients.append(self)
        return _mock_response(
            200,
            {"choices": [{"message": {"content": _valid_extracted_json()}}]},
            url=url,
        )

    monkeypatch.setattr(httpx.AsyncClient, "post", fake_post)
    monkeypatch.setenv("LLM_PROVIDER", "openai")
    monkeypatch.setenv("OPENAI_API_KEY", "oa-key")

    app = create_app()
    assert app.state.llm_http_client is None

    with TestClient(app) as tc:
        lifespan_client = app.state.llm_http_client
        assert isinstance(lifespan_client, httpx.AsyncClient)
        assert not lifespan_client.is_closed
        assert get_shared_http_client() is lifespan_client

        for _ in range(3):
            r = tc.post(
                "/internal/intelligence/extract",
                headers=_headers(),
                json={
                    "transcript": "I finished the login page. Waiting on Priya Nair.",
                    "employee_name": "Rahul Mehta",
                    "known_names": ["Priya Nair"],
                },
            )
            assert r.status_code == 200
            assert r.json()["method"] == "llm"

        r_skill = tc.post(
            "/internal/skills/standup-extraction/execute",
            headers=_headers(),
            json={
                "input": {
                    "transcript": "I finished the login page. Waiting on Priya Nair.",
                    "employee_name": "Rahul Mehta",
                    "known_names": ["Priya Nair"],
                }
            },
        )
        assert r_skill.status_code == 200
        assert r_skill.json()["output"]["method"] == "llm"

    assert len(seen_clients) == 4
    assert all(c is lifespan_client for c in seen_clients)
    assert lifespan_client.is_closed
    assert app.state.llm_http_client is None
    assert get_shared_http_client() is None


def test_provider_without_lifespan_uses_transient_client_and_closes_cleanly(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    seen_clients: list[httpx.AsyncClient] = []

    async def fake_post(
        self: httpx.AsyncClient,
        url: str,
        *,
        headers: dict[str, str],
        json: dict[str, Any],
        timeout: float,
    ) -> httpx.Response:
        seen_clients.append(self)
        return _mock_response(
            200,
            {"choices": [{"message": {"content": _valid_extracted_json()}}]},
            url=url,
        )

    monkeypatch.setattr(httpx.AsyncClient, "post", fake_post)
    assert get_shared_http_client() is None

    settings = Settings(mode="local", llm_provider="openai", llm_api_key="oa-key")
    provider = registry.get("openai")
    result = asyncio.run(provider.extract_json("Finished login page.", "Rahul Mehta", settings))
    assert result is not None
    assert len(seen_clients) == 1
    assert seen_clients[0].is_closed


def test_pooled_async_client_reuses_single_tcp_connection(monkeypatch: pytest.MonkeyPatch) -> None:
    response_body = json.dumps(
        {"choices": [{"message": {"content": _valid_extracted_json()}}]}
    ).encode("utf-8")
    http_reply = (
        b"HTTP/1.1 200 OK\r\n"
        b"Content-Type: application/json\r\n"
        b"Connection: keep-alive\r\n"
        + f"Content-Length: {len(response_body)}\r\n\r\n".encode("ascii")
        + response_body
    )

    async def _run() -> int:
        connections_opened = 0

        async def handle_client(reader: asyncio.StreamReader, writer: asyncio.StreamWriter) -> None:
            nonlocal connections_opened
            connections_opened += 1
            try:
                while True:
                    header_bytes = await reader.readuntil(b"\r\n\r\n")
                    content_length = 0
                    for line in header_bytes.decode("latin1").split("\r\n"):
                        if line.lower().startswith("content-length:"):
                            content_length = int(line.split(":", 1)[1].strip())
                    if content_length:
                        await reader.readexactly(content_length)
                    writer.write(http_reply)
                    await writer.drain()
            except (asyncio.IncompleteReadError, ConnectionResetError):
                pass
            finally:
                writer.close()
                await writer.wait_closed()

        server = await asyncio.start_server(handle_client, "127.0.0.1", 0)
        port = server.sockets[0].getsockname()[1]
        monkeypatch.setenv("LLM_PROVIDER", "openai")
        monkeypatch.setenv("OPENAI_API_KEY", "oa-key")
        monkeypatch.setenv("LLM_BASE_URL", f"http://127.0.0.1:{port}/v1")

        app = create_app()
        async with app.router.lifespan_context(app):
            transport = httpx.ASGITransport(app=app)
            async with httpx.AsyncClient(transport=transport, base_url="http://testserver") as api_client:
                for _ in range(20):
                    resp = await api_client.post(
                        "/internal/intelligence/extract",
                        headers=_headers(),
                        json={
                            "transcript": "I finished the login page. Waiting on Priya Nair.",
                            "employee_name": "Rahul Mehta",
                            "known_names": ["Priya Nair"],
                        },
                    )
                    assert resp.status_code == 200
                    assert resp.json()["method"] == "llm"

        server.close()
        await server.wait_closed()
        return connections_opened

    assert asyncio.run(_run()) == 1


def test_health_does_not_stall_during_concurrent_llm_extractions(monkeypatch: pytest.MonkeyPatch) -> None:
    in_flight = 0
    max_in_flight = 0

    async def slow_post(
        url: str,
        *,
        headers: dict[str, str],
        json: dict[str, Any],
        timeout: float,
    ) -> httpx.Response:
        nonlocal in_flight, max_in_flight
        in_flight += 1
        max_in_flight = max(max_in_flight, in_flight)
        try:
            await asyncio.sleep(0.3)
            return _mock_response(
                200,
                {"choices": [{"message": {"content": _valid_extracted_json()}}]},
                url=url,
            )
        finally:
            in_flight -= 1

    monkeypatch.setenv("LLM_PROVIDER", "openai")
    monkeypatch.setenv("OPENAI_API_KEY", "oa-key")

    async def _run() -> tuple[list[int], list[float], int]:
        app = create_app()
        async with app.router.lifespan_context(app):
            monkeypatch.setattr(app.state.llm_http_client, "post", slow_post)
            transport = httpx.ASGITransport(app=app)
            async with httpx.AsyncClient(transport=transport, base_url="http://testserver") as api_client:
                extract_tasks = [
                    asyncio.create_task(
                        api_client.post(
                            "/internal/intelligence/extract",
                            headers=_headers(),
                            json={
                                "transcript": "I finished the login page. Waiting on Priya Nair.",
                                "employee_name": "Rahul Mehta",
                                "known_names": ["Priya Nair"],
                            },
                        )
                    )
                    for _ in range(45)
                ]
                # Wait briefly so all 45 extractions are actively in flight.
                await asyncio.sleep(0.05)
                health_latencies_ms: list[float] = []
                for _ in range(5):
                    t0 = time.perf_counter()
                    h = await api_client.get("/health")
                    health_latencies_ms.append((time.perf_counter() - t0) * 1000.0)
                    assert h.status_code == 200
                    assert h.json()["status"] == "ok"

                responses = await asyncio.gather(*extract_tasks)
                assert all(r.status_code == 200 and r.json()["method"] == "llm" for r in responses)
                return [r.status_code for r in responses], health_latencies_ms, max_in_flight

    statuses, health_ms, peak_concurrency = asyncio.run(_run())
    assert len(statuses) == 45
    assert peak_concurrency == 45
    assert max(health_ms) < 50.0
