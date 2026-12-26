"""Comprehensive tests for the async validated Skill runtime, lifecycle, discovery, and routes."""
from __future__ import annotations

import asyncio
import importlib.metadata
import logging
import threading
import time
from typing import Any

import pytest
from fastapi.testclient import TestClient

from app.auth import INTERNAL_TOKEN_HEADER, expected_internal_token
from app.main import create_app
from app.schemas import SkillMetadata
from app.skills import (
    ENTRYPOINT_GROUP,
    DuplicateSkillError,
    Skill,
    SkillRegistry,
    SkillSchemaError,
    SkillTimeoutError,
)
from app.skills.builtins.standup_extraction import StandupExtractionSkill


def _headers() -> dict[str, str]:
    return {INTERNAL_TOKEN_HEADER: expected_internal_token()}


def _make_meta(
    skill_id: str = "demo-skill",
    *,
    input_schema: dict[str, Any] | None = None,
    output_schema: dict[str, Any] | None = None,
    config_schema: dict[str, Any] | None = None,
    timeout_seconds: float | None = None,
    enabled: bool = True,
) -> SkillMetadata:
    return SkillMetadata(
        id=skill_id,
        name=f"Skill {skill_id}",
        version="1.0.0",
        description="Test skill",
        category="test",
        input_schema=input_schema
        if input_schema is not None
        else {
            "type": "object",
            "required": ["text"],
            "properties": {"text": {"type": "string"}},
        },
        output_schema=output_schema
        if output_schema is not None
        else {
            "type": "object",
            "required": ["ok_text"],
            "properties": {"ok_text": {"type": "string"}},
        },
        config_schema=config_schema
        if config_schema is not None
        else {
            "type": "object",
            "properties": {"mode": {"type": "string", "enum": ["fast", "strict"]}},
        },
        timeout_seconds=timeout_seconds,
        enabled=enabled,
    )


class _SimpleSkill(Skill):
    def __init__(self, skill_id: str = "simple-skill", **meta_kwargs: Any) -> None:
        self._meta = _make_meta(skill_id, **meta_kwargs)

    @property
    def metadata(self) -> SkillMetadata:
        return self._meta

    def execute(self, payload: dict[str, Any], config: dict[str, Any] | None = None) -> dict[str, Any]:
        return {"ok_text": payload["text"]}


def test_duplicate_skill_id_rejected_and_halts_startup(monkeypatch: pytest.MonkeyPatch) -> None:
    reg = SkillRegistry()
    reg.register(_SimpleSkill("dup-skill"))
    with pytest.raises(DuplicateSkillError, match="dup-skill"):
        reg.register(_SimpleSkill("dup-skill"))

    # Simulate an entry point returning a duplicate ID during FastAPI lifespan startup.
    class _FakeEP:
        name = "dup-ep"

        def load(self) -> Any:
            return _SimpleSkill("dup-skill")

    reg2 = SkillRegistry()
    reg2._builtins_discovered = True
    reg2.register(_SimpleSkill("dup-skill"))
    monkeypatch.setattr(
        importlib.metadata,
        "entry_points",
        lambda *, group=None: [_FakeEP()] if group == ENTRYPOINT_GROUP else [],
    )
    app = create_app(skill_registry=reg2)
    with pytest.raises(DuplicateSkillError, match="dup-skill"):
        with TestClient(app):
            pass


def test_malformed_json_schema_rejected_on_registration() -> None:
    reg = SkillRegistry()
    bad_input = _SimpleSkill("bad-in", input_schema={"type": "not-a-valid-type"})
    with pytest.raises(SkillSchemaError, match="input_schema"):
        reg.register(bad_input)

    bad_output = _SimpleSkill("bad-out", output_schema={"required": "not-a-list"})
    with pytest.raises(SkillSchemaError, match="output_schema"):
        reg.register(bad_output)

    bad_config = _SimpleSkill("bad-cfg", config_schema={"type": 12345})
    with pytest.raises(SkillSchemaError, match="config_schema"):
        reg.register(bad_config)


def test_input_and_config_validation_returns_422_without_leaking_pii(caplog: pytest.LogCaptureFixture) -> None:
    reg = SkillRegistry()
    reg._builtins_discovered = True
    reg._entrypoints_discovered = True
    reg.register(
        _SimpleSkill(
            "pii-guard-skill",
            input_schema={
                "type": "object",
                "required": ["count"],
                "properties": {"count": {"type": "integer"}},
            },
        )
    )
    client = TestClient(create_app(skill_registry=reg))
    sensitive_marker = "private-transcript-pii-98765"

    with caplog.at_level(logging.DEBUG):
        resp = client.post(
            "/internal/skills/pii-guard-skill/execute",
            headers=_headers(),
            json={"input": {"count": sensitive_marker}},
        )

    assert resp.status_code == 422
    body = resp.json()
    assert "detail" in body and isinstance(body["detail"], str)
    assert isinstance(body["errors"], list) and len(body["errors"]) == 1
    assert body["errors"][0]["target"] == "input"
    assert body["errors"][0]["path"] == "count"
    assert body["errors"][0]["validator"] == "type"
    assert sensitive_marker not in resp.text
    assert sensitive_marker not in caplog.text

    # Invalid config should also return HTTP 422 with structured target="config"
    cfg_resp = client.post(
        "/internal/skills/pii-guard-skill/execute",
        headers=_headers(),
        json={"input": {"count": 3}, "config": {"mode": "invalid-mode"}},
    )
    assert cfg_resp.status_code == 422
    cfg_body = cfg_resp.json()
    assert cfg_body["errors"][0]["target"] == "config"
    assert cfg_body["errors"][0]["path"] == "mode"
    assert "invalid-mode" not in cfg_resp.text


def test_output_schema_violation_returns_500_without_leaking_data() -> None:
    class _BrokenOutputSkill(Skill):
        @property
        def metadata(self) -> SkillMetadata:
            return _make_meta("broken-output")

        def execute(self, payload: dict[str, Any], config: dict[str, Any] | None = None) -> dict[str, Any]:
            return {"ok_text": 99999, "leaked_secret": "do-not-expose-me"}

    reg = SkillRegistry()
    reg._builtins_discovered = True
    reg._entrypoints_discovered = True
    reg.register(_BrokenOutputSkill())
    client = TestClient(create_app(skill_registry=reg))

    resp = client.post(
        "/internal/skills/broken-output/execute",
        headers=_headers(),
        json={"input": {"text": "hello"}},
    )
    assert resp.status_code == 500
    body = resp.json()
    assert "malformed output" in body["detail"]
    assert body["errors"][0]["target"] == "output"
    assert "do-not-expose-me" not in resp.text
    assert "99999" not in resp.text


def test_async_skill_and_sync_skill_thread_offloading() -> None:
    loop_thread_id: int | None = None
    async_exec_thread_id: int | None = None
    sync_exec_thread_id: int | None = None

    class _AsyncSkill(Skill):
        @property
        def metadata(self) -> SkillMetadata:
            return _make_meta("native-async")

        async def execute(self, payload: dict[str, Any], config: dict[str, Any] | None = None) -> dict[str, Any]:
            nonlocal async_exec_thread_id
            async_exec_thread_id = threading.get_ident()
            await asyncio.sleep(0.01)
            return {"ok_text": f"async:{payload['text']}"}

    class _SyncSkill(Skill):
        @property
        def metadata(self) -> SkillMetadata:
            return _make_meta("legacy-sync")

        def execute(self, payload: dict[str, Any], config: dict[str, Any] | None = None) -> dict[str, Any]:
            nonlocal sync_exec_thread_id
            sync_exec_thread_id = threading.get_ident()
            return {"ok_text": f"sync:{payload['text']}"}

    async def _run() -> None:
        nonlocal loop_thread_id
        loop_thread_id = threading.get_ident()
        reg = SkillRegistry()
        reg._builtins_discovered = True
        reg._entrypoints_discovered = True
        reg.register(_AsyncSkill())
        reg.register(_SyncSkill())

        r1 = await reg.execute("native-async", {"text": "hi"})
        r2 = await reg.execute("legacy-sync", {"text": "hi"})
        assert r1.output == {"ok_text": "async:hi"}
        assert r2.output == {"ok_text": "sync:hi"}

    asyncio.run(_run())
    assert loop_thread_id is not None
    assert async_exec_thread_id == loop_thread_id
    assert sync_exec_thread_id is not None
    assert sync_exec_thread_id != loop_thread_id


def test_timeout_cancels_cleanly_and_returns_504_without_blocking() -> None:
    cancelled_cleaned_up = False

    class _SlowAsyncSkill(Skill):
        @property
        def metadata(self) -> SkillMetadata:
            return _make_meta("slow-async", timeout_seconds=0.05)

        async def execute(self, payload: dict[str, Any], config: dict[str, Any] | None = None) -> dict[str, Any]:
            nonlocal cancelled_cleaned_up
            try:
                await asyncio.sleep(5.0)
                return {"ok_text": "done"}
            except asyncio.CancelledError:
                cancelled_cleaned_up = True
                raise

    class _SlowSyncSkill(Skill):
        @property
        def metadata(self) -> SkillMetadata:
            return _make_meta("slow-sync")

        def execute(self, payload: dict[str, Any], config: dict[str, Any] | None = None) -> dict[str, Any]:
            time.sleep(0.3)
            return {"ok_text": "done"}

    reg = SkillRegistry(default_timeout_seconds=0.05)
    reg._builtins_discovered = True
    reg._entrypoints_discovered = True
    reg.register(_SlowAsyncSkill())
    reg.register(_SlowSyncSkill())
    reg.register(_SimpleSkill("fast-skill"))

    client = TestClient(create_app(skill_registry=reg))
    resp = client.post(
        "/internal/skills/slow-async/execute",
        headers=_headers(),
        json={"input": {"text": "wait"}},
    )
    assert resp.status_code == 504
    assert "timed out" in resp.json()["detail"]
    assert cancelled_cleaned_up is True

    # Verify concurrent non-blocking behavior: slow sync skill times out while fast skill finishes immediately.
    async def _concurrent_check() -> None:
        slow_task = asyncio.create_task(reg.execute("slow-sync", {"text": "x"}))
        fast_res = await reg.execute("fast-skill", {"text": "quick"})
        assert fast_res.output == {"ok_text": "quick"}
        with pytest.raises(SkillTimeoutError):
            await slow_task

    asyncio.run(_concurrent_check())


def test_lifecycle_hooks_in_lifespan_health_and_ready() -> None:
    events: list[str] = []
    state = {"healthy": True}

    class _LifecycleSkill(Skill):
        @property
        def metadata(self) -> SkillMetadata:
            return _make_meta("lifecycle-skill")

        async def init(self) -> None:
            events.append("init")

        async def health_check(self) -> bool | dict[str, Any]:
            return {"healthy": state["healthy"], "detail": "ok" if state["healthy"] else "down"}

        async def shutdown(self) -> None:
            events.append("shutdown")

        def execute(self, payload: dict[str, Any], config: dict[str, Any] | None = None) -> dict[str, Any]:
            return {"ok_text": payload["text"]}

    reg = SkillRegistry()
    reg._builtins_discovered = True
    reg._entrypoints_discovered = True
    reg.register(_LifecycleSkill())
    app = create_app(skill_registry=reg)

    with TestClient(app) as client:
        assert events == ["init"]

        h1 = client.get("/health")
        assert h1.status_code == 200
        h1_json = h1.json()
        assert h1_json["status"] == "ok"
        assert h1_json["service"] == "standly-ai"
        assert h1_json["skills_loaded"] == 1
        assert h1_json["skills"]["lifecycle-skill"]["healthy"] is True

        r1 = client.get("/ready")
        assert r1.status_code == 200
        assert r1.json()["status"] == "ready"
        assert r1.json()["skills"]["lifecycle-skill"]["healthy"] is True

        # Flip skill to unhealthy and verify /ready reflects 503 not_ready
        state["healthy"] = False
        r2 = client.get("/ready")
        assert r2.status_code == 503
        r2_json = r2.json()
        assert r2_json["status"] == "not_ready"
        assert r2_json["service"] == "standly-ai"
        assert r2_json["skills_loaded"] == 1
        assert "lifecycle-skill" in r2_json["unhealthy_skills"]
        assert r2_json["skills"]["lifecycle-skill"]["healthy"] is False

        h2 = client.get("/health")
        assert h2.status_code == 200
        assert h2.json()["status"] == "degraded"

    assert events == ["init", "shutdown"]


def test_entrypoint_discovery_loads_external_skills(monkeypatch: pytest.MonkeyPatch) -> None:
    class _ExternalClassSkill(Skill):
        @property
        def metadata(self) -> SkillMetadata:
            return _make_meta("ext-class-skill")

        async def execute(self, payload: dict[str, Any], config: dict[str, Any] | None = None) -> dict[str, Any]:
            return {"ok_text": f"ext:{payload['text']}"}

    class _FakeEP:
        def __init__(self, name: str, target: Any) -> None:
            self.name = name
            self._target = target

        def load(self) -> Any:
            return self._target

    eps = [
        _FakeEP("ext_class", _ExternalClassSkill),
        _FakeEP("ext_factory", lambda: _SimpleSkill("ext-factory-skill")),
    ]
    monkeypatch.setattr(
        importlib.metadata,
        "entry_points",
        lambda *, group=None: eps if group == ENTRYPOINT_GROUP else [],
    )

    reg = SkillRegistry()
    reg._builtins_discovered = True
    loaded = reg.discover_entrypoints()
    assert loaded == 2

    client = TestClient(create_app(skill_registry=reg))
    ids = {s["id"] for s in client.get("/internal/skills", headers=_headers()).json()}
    assert ids == {"ext-class-skill", "ext-factory-skill"}

    resp = client.post(
        "/internal/skills/ext-class-skill/execute",
        headers=_headers(),
        json={"input": {"text": "plugin"}},
    )
    assert resp.status_code == 200
    assert resp.json()["skill_id"] == "ext-class-skill"
    assert resp.json()["output"] == {"ok_text": "ext:plugin"}


def test_intelligence_extract_routes_through_skill_registry_with_roster_and_aliases() -> None:
    executed: list[str] = []

    class _SpyRegistry(SkillRegistry):
        async def execute(
            self,
            skill_id: str,
            payload: dict[str, Any],
            config: dict[str, Any] | None = None,
            *,
            timeout_seconds: float | None = None,
        ):
            executed.append(skill_id)
            return await super().execute(skill_id, payload, config=config, timeout_seconds=timeout_seconds)

    reg = _SpyRegistry()
    reg._builtins_discovered = True
    reg._entrypoints_discovered = True
    reg.register(StandupExtractionSkill())

    client = TestClient(create_app(skill_registry=reg))
    resp = client.post(
        "/internal/intelligence/extract",
        headers=_headers(),
        json={
            "transcript": (
                "user: Yesterday I finished the auth migration. "
                "I am blocked waiting on Pri for frontend API requirements. "
                "Today I will write integration tests."
            ),
            "employee_name": "Rahul Mehta",
            "known_names": ["Priya Nair", "Arjun Verma"],
            "roster": {"1": "Rahul Mehta", "2": "Priya Nair", "3": "Arjun Verma"},
            "aliases": [["Pri", 2, None]],
            "today": "2026-12-18",
        },
    )
    assert resp.status_code == 200
    assert executed == ["standup-extraction"]
    body = resp.json()
    assert body["method"] == "rules"
    assert any("Priya Nair" in d for d in body["update"]["dependencies"])


def test_all_builtin_skills_accept_frontend_default_sample_inputs() -> None:
    client = TestClient(create_app())
    samples: dict[str, dict[str, Any]] = {
        "standup-extraction": {
            "transcript": (
                "Yesterday I finished the auth migration. Today I am wiring up the billing tests. "
                "Blocked on Vikram for staging API keys."
            ),
            "employee_name": "Divya Rao",
            "known_names": ["Vikram Singh"],
            "today": "2026-04-20",
        },
        "daily-brief-synthesis": {
            "date": "2026-04-20",
            "summary": {
                "calls_completed": 5,
                "eligible_engineers": 6,
                "calls_pending": 1,
                "calls_failed": 0,
                "skipped_today": 0,
                "commitments_incomplete": 2,
                "awaiting_verification": 1,
                "active_blockers": 1,
                "new_insights": 1,
            },
            "insights": [
                {
                    "id": "ins-1",
                    "title": "Staging API keys blocking billing tests",
                    "severity": "medium",
                    "state": "open",
                    "body": "Divya Rao is waiting on Vikram Singh for staging API keys.",
                    "recommended_action": "Confirm ETA for staging API keys.",
                    "evidence": [
                        {
                            "update_id": 10,
                            "employee": "Divya Rao",
                            "update_date": "2026-04-20",
                            "quote": "Blocked on Vikram for staging API keys.",
                        }
                    ],
                }
            ],
        },
        "commitment-matching": {
            "open_commitments": [
                {"id": 1, "description": "Finish the auth migration", "status": "open"},
                {"id": 2, "description": "Wire up billing tests", "status": "open"},
            ],
            "update": {
                "employee_name": "Divya Rao",
                "yesterday_update": (
                    "I finished the auth migration, but billing tests are still blocked on staging keys."
                ),
                "previous_commitment_status": "in_progress",
                "blockers": ["Billing tests are blocked on staging keys."],
            },
        },
        "dependency-detection": {
            "names": {"1": "Rahul Mehta", "2": "Priya Nair"},
            "as_of": "2026-04-20",
            "updates": [
                {
                    "id": 10,
                    "employee_id": 1,
                    "update_date": "2026-04-20",
                    "blockers": ["Waiting on Priya Nair for frontend API requirements"],
                    "dependencies": [],
                },
                {
                    "id": 11,
                    "employee_id": 2,
                    "update_date": "2026-04-20",
                    "blockers": ["Blocked on Rahul Mehta for backend API documentation"],
                    "dependencies": [],
                },
            ],
        },
        "blocker-clustering": {
            "names": {"1": "Arjun Verma"},
            "updates": [
                {"id": 1, "employee_id": 1, "update_date": "2026-04-18", "blockers": ["Waiting for test credentials"]},
                {"id": 2, "employee_id": 1, "update_date": "2026-04-19", "blockers": ["Test credentials still pending"]},
                {
                    "id": 3,
                    "employee_id": 1,
                    "update_date": "2026-04-20",
                    "blockers": ["Cannot start testing without test credentials"],
                },
            ],
        },
        "eta-broker": {
            "employee_id": 1,
            "update_date": "2026-04-20",
            "roster": {"1": "Rahul Mehta", "2": "Priya Nair"},
            "updates": [
                {
                    "id": 5,
                    "employee_id": 2,
                    "update_date": "2026-04-20",
                    "blockers": ["Waiting on Rahul Mehta for backend API documentation"],
                    "dependencies": [],
                }
            ],
            "update": {
                "employee_name": "Rahul Mehta",
                "today_plan": "I will share the backend API documentation with Priya Nair by 3 PM.",
            },
        },
        "ask-standly": {
            "question": "What should I review first?",
            "date": "2026-04-20",
            "updates": [{"id": 10, "employee_name": "Rahul Mehta", "update_date": "2026-04-20"}],
            "insights": [
                {
                    "id": "ins-1",
                    "title": "Potential dependency conflict: Rahul Mehta and Priya Nair",
                    "severity": "high",
                    "needs_review": True,
                    "recommended_action": "Coordinate a 15-minute sync.",
                    "evidence": [
                        {
                            "update_id": 10,
                            "employee": "Rahul Mehta",
                            "update_date": "2026-04-20",
                            "quote": "Waiting on Priya",
                        }
                    ],
                }
            ],
            "commitments": [],
        },
    }

    for skill_id, payload in samples.items():
        resp = client.post(
            f"/internal/skills/{skill_id}/execute",
            headers=_headers(),
            json={"input": payload},
        )
        assert resp.status_code == 200, f"{skill_id} failed: {resp.text}"
        body = resp.json()
        assert body["skill_id"] == skill_id
        assert body["ok"] is True
        assert isinstance(body["output"], dict)
