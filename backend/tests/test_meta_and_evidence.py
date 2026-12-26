"""Tests for GET /api/meta/summary RBAC scoping and evidence call_id propagation."""
from __future__ import annotations

import json

import pytest
from fastapi.testclient import TestClient

from app import config
from app.db import connect, init_db
from app.main import create_app
from app.schemas import ExtractedUpdate
from app.services import rbac
from app.services.updates import record_update


@pytest.fixture
def meta_env(tmp_path, monkeypatch):
    """Multi-team, multi-day environment with linked calls, updates, blockers, dependencies, and delayed commitments."""
    db_path = tmp_path / "meta_evidence.db"
    monkeypatch.setattr(config, "settings", config.Settings(db_path=db_path, mode="local", bolna_api_key=None))
    conn = connect(db_path)
    init_db(conn)
    rbac.seed_rbac_defaults(conn)

    be_lead = int(
        conn.execute(
            "INSERT INTO employees (team_id, name, phone, consent, role) "
            "VALUES (1, 'Rahul Sharma', '+91-90000-0001', 1, 'Tech Lead · Backend Development')"
        ).lastrowid
    )
    be_dev = int(
        conn.execute(
            "INSERT INTO employees (team_id, name, phone, consent, role) "
            "VALUES (1, 'Kiran Patel', '+91-90000-0002', 1, 'Backend Engineer · Backend Development')"
        ).lastrowid
    )
    fe_dev = int(
        conn.execute(
            "INSERT INTO employees (team_id, name, phone, consent, role) "
            "VALUES (1, 'Divya Rao', '+91-90000-0003', 1, 'Frontend Developer · Frontend Development')"
        ).lastrowid
    )

    def add_call_and_update(
        emp_id: int,
        day: str,
        exec_id: str,
        ext: ExtractedUpdate,
    ) -> tuple[int, int]:
        call_id = int(
            conn.execute(
                "INSERT INTO calls (employee_id, execution_id, status, source, call_date) "
                "VALUES (?, ?, 'completed', 'simulated', ?)",
                (emp_id, exec_id, day),
            ).lastrowid
        )
        upd_id = record_update(conn, emp_id, day, ext, call_id=call_id)
        return call_id, upd_id

    # Multi-day recurring blocker + delayed commitment for Kiran (Backend)
    c1, u1 = add_call_and_update(
        be_dev,
        "2026-12-16",
        "exec-be-1",
        ExtractedUpdate(
            employee_name="Kiran Patel",
            today_plan="Finish payments migration.",
            expected_date="2026-12-17",
            blockers=["Waiting for staging database credentials."],
        ),
    )
    c2, u2 = add_call_and_update(
        be_dev,
        "2026-12-17",
        "exec-be-2",
        ExtractedUpdate(
            employee_name="Kiran Patel",
            previous_commitment_status="not_completed",
            blockers=["Still waiting for staging database credentials."],
        ),
    )
    # Circular dependency between Rahul (Backend) and Divya (Frontend) on 2026-12-18
    c3, u3 = add_call_and_update(
        be_lead,
        "2026-12-18",
        "exec-be-3",
        ExtractedUpdate(
            employee_name="Rahul Sharma",
            blockers=["Waiting on frontend API contract from Divya."],
            dependencies=["Divya Rao - frontend API contract"],
        ),
    )
    c4, u4 = add_call_and_update(
        fe_dev,
        "2026-12-18",
        "exec-fe-1",
        ExtractedUpdate(
            employee_name="Divya Rao",
            blockers=["Waiting on backend auth schema from Rahul."],
            dependencies=["Rahul Sharma - backend auth schema"],
        ),
    )
    # Extra call without an update for Divya to ensure calls_count != total_updates_count
    conn.execute(
        "INSERT INTO calls (employee_id, execution_id, status, source, call_date) "
        "VALUES (?, 'exec-fe-2', 'no_answer', 'simulated', '2026-12-18')",
        (fe_dev,),
    )
    conn.commit()
    conn.close()

    client = TestClient(create_app())
    return {
        "client": client,
        "db_path": db_path,
        "update_to_call": {u1: c1, u2: c2, u3: c3, u4: c4},
    }


def _login(client: TestClient, email: str, passcode: str) -> dict[str, str]:
    res = client.post("/api/auth/login", json={"email": email, "passcode": passcode})
    assert res.status_code == 200, res.text
    token = res.cookies.get(rbac.SESSION_COOKIE)
    assert token
    return {"Cookie": f"{rbac.SESSION_COOKIE}={token}"}


def test_meta_summary_requires_auth(meta_env):
    res = meta_env["client"].get("/api/meta/summary")
    assert res.status_code == 401


@pytest.mark.parametrize(
    ("email", "passcode"),
    [
        ("cto@technova.example", "exec-cto"),
        ("em.platform@technova.example", "mgr-eng"),
        ("rahul.sharma@technova.example", "lead-be"),
        ("divya.rao@technova.example", "team-fe"),
    ],
)
def test_meta_summary_matches_rbac_scoped_endpoints(meta_env, email, passcode):
    client = meta_env["client"]
    headers = _login(client, email, passcode)

    meta_res = client.get("/api/meta/summary", headers=headers)
    assert meta_res.status_code == 200
    meta = meta_res.json()

    dir_data = client.get("/api/auth/directory", headers=headers).json()
    calls_data = client.get("/api/calls", headers=headers).json()
    updates_data = client.get("/api/updates", headers=headers).json()

    expected_dates = sorted({u["update_date"] for u in updates_data})
    assert meta["visible_people_count"] == len(dir_data["visibleUsers"])
    assert meta["calls_count"] == len(calls_data)
    assert meta["total_updates_count"] == len(updates_data)
    assert meta["available_update_dates"] == expected_dates
    assert meta["latest_update_date"] == (expected_dates[-1] if expected_dates else None)


def test_meta_summary_scoping_differences_across_roles(meta_env):
    client = meta_env["client"]
    cto = client.get("/api/meta/summary", headers=_login(client, "cto@technova.example", "exec-cto")).json()
    lead = client.get("/api/meta/summary", headers=_login(client, "rahul.sharma@technova.example", "lead-be")).json()
    team = client.get("/api/meta/summary", headers=_login(client, "divya.rao@technova.example", "team-fe")).json()

    # CTO sees all 5 calls and 4 updates across 3 dates
    assert cto["calls_count"] == 5
    assert cto["total_updates_count"] == 4
    assert cto["available_update_dates"] == ["2026-12-16", "2026-12-17", "2026-12-18"]
    assert cto["latest_update_date"] == "2026-12-18"

    # Backend Tech Lead sees only Backend calls (3) and Backend updates (3 across 3 dates)
    assert lead["calls_count"] == 3
    assert lead["total_updates_count"] == 3
    assert lead["available_update_dates"] == ["2026-12-16", "2026-12-17", "2026-12-18"]

    # Frontend contributor (self scope) sees only Divya's 2 calls and 1 update on 2026-12-18
    assert team["calls_count"] == 2
    assert team["total_updates_count"] == 1
    assert team["available_update_dates"] == ["2026-12-18"]
    assert team["latest_update_date"] == "2026-12-18"
    assert cto["visible_people_count"] > lead["visible_people_count"] > team["visible_people_count"]


def test_meta_summary_zero_calls_when_role_lacks_call_read_permission(meta_env):
    conn = connect(meta_env["db_path"])
    conn.execute(
        """INSERT INTO roles (id, label, role_group, tier, inherits, scope, visible_role_ids, tone, permissions)
           VALUES ('observer', 'Observer', 'custom', 10, '[]', 'self', '["observer"]', '#cccccc', ?)""",
        (json.dumps(["dashboard:view", "brief:read"]),),
    )
    conn.execute(
        """INSERT INTO auth_accounts (id, name, email, title, team, role_id, passcode_hash, source)
           VALUES ('org-obs-01', 'Observer User', 'observer@technova.example', 'Observer', 'QA', 'observer', ?, 'policy_directory')""",
        (rbac.hash_secret("obs-pass"),),
    )
    conn.commit()
    conn.close()

    client = meta_env["client"]
    headers = _login(client, "observer@technova.example", "obs-pass")
    res = client.get("/api/meta/summary", headers=headers)
    assert res.status_code == 200
    body = res.json()
    assert body["calls_count"] == 0
    assert body["total_updates_count"] == 0
    assert body["latest_update_date"] is None
    assert body["available_update_dates"] == []


def test_evidence_includes_call_id_across_insights_reports_and_graph(meta_env):
    client = meta_env["client"]
    headers = _login(client, "cto@technova.example", "exec-cto")
    update_to_call = meta_env["update_to_call"]

    # 1. GET /api/insights
    insights_res = client.get("/api/insights?as_of=2026-12-18", headers=headers)
    assert insights_res.status_code == 200
    insights = insights_res.json()
    kinds = {i["kind"] for i in insights}
    assert {"circular_dependency", "recurring_blocker", "delayed_commitment"} <= kinds
    for ins in insights:
        assert ins["evidence"]
        for ev in ins["evidence"]:
            assert "call_id" in ev
            assert ev["call_id"] == update_to_call[ev["update_id"]]

    # 2. GET /api/insights/{insight_id}
    for ins in insights:
        detail_res = client.get(f"/api/insights/{ins['id']}?as_of=2026-12-18", headers=headers)
        assert detail_res.status_code == 200
        detail = detail_res.json()
        for ev in detail["evidence"]:
            assert "call_id" in ev
            assert ev["call_id"] == update_to_call[ev["update_id"]]

    # 3. GET /api/reports/daily
    report_res = client.get("/api/reports/daily?date=2026-12-18", headers=headers)
    assert report_res.status_code == 200
    report = report_res.json()
    assert report["insights"]
    for ins in report["insights"]:
        for ev in ins["evidence"]:
            assert "call_id" in ev
            assert ev["call_id"] == update_to_call[ev["update_id"]]

    # 4. GET /api/dependencies/graph
    graph_res = client.get("/api/dependencies/graph?as_of=2026-12-18", headers=headers)
    assert graph_res.status_code == 200
    graph = graph_res.json()
    assert graph["edges"]
    for edge in graph["edges"]:
        assert edge["evidence"]
        for ev in edge["evidence"]:
            assert "call_id" in ev
            assert ev["call_id"] == update_to_call[ev["update_id"]]
