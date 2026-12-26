"""Regression tests for RBAC SQLite query budgets, preloading, and single-scope reuse."""
from __future__ import annotations

import json
import sqlite3
from pathlib import Path

import pytest
from fastapi.testclient import TestClient

from app import config, db
from app.main import create_app
from app.services import rbac


def _seed_scaled_org(conn: sqlite3.Connection, employee_count: int) -> str:
    rbac.seed_rbac_defaults(conn)
    teams = [
        "Backend Development",
        "Frontend Development",
        "Platform Infrastructure",
        "Data Engineering",
        "Mobile Engineering",
    ]
    titles = [
        "Backend Engineer",
        "Frontend Developer",
        "Engineering Manager",
        "Tech Lead",
        "Director of Platform",
    ]
    day = "2026-12-18"
    emp_ids: list[int] = []
    for i in range(1, employee_count + 1):
        role_text = f"{titles[i % len(titles)]} · {teams[i % len(teams)]}"
        cur = conn.execute(
            "INSERT INTO employees (team_id, name, phone, consent, role) VALUES (1, ?, ?, 1, ?)",
            (f"Engineer {i:03d}", f"+91-90000-{i:04d}", role_text),
        )
        emp_ids.append(int(cur.lastrowid))

    for idx, emp_id in enumerate(emp_ids[:15]):
        blockers = json.dumps(["Waiting on API spec"]) if idx % 3 == 0 else "[]"
        deps = json.dumps([f"Engineer {((idx + 1) % employee_count) + 1:03d}"]) if idx % 2 == 0 else "[]"
        upd_id = int(
            conn.execute(
                """INSERT INTO updates
                   (employee_id, update_date, yesterday_update, today_plan, blockers, dependencies, uncertain_dependencies)
                   VALUES (?, ?, 'Yesterday work', 'Today plan', ?, ?, '[]')""",
                (emp_id, day, blockers, deps),
            ).lastrowid
        )
        if idx < 5:
            conn.execute(
                """INSERT INTO promises
                   (owner_id, beneficiary_id, subject, due_date, due_time, source_update_id, quote, state, created_date)
                   VALUES (?, ?, ?, ?, '17:00', ?, 'Will deliver by 5 PM', 'open', ?)""",
                (emp_id, emp_ids[(idx + 1) % employee_count], f"deliverable-{idx}", day, upd_id, day),
            )

    conn.commit()
    return day


def _make_actor(conn: sqlite3.Connection, role_id: str = "manager") -> dict:
    role = rbac.resolve_role(conn, role_id)
    assert role is not None
    return {
        "accountId": "org-mgr-01",
        "email": "em.platform@technova.example",
        "name": "Vikramaditya Bose",
        "title": "Engineering Manager",
        "team": "Engineering Management",
        "roleId": role["id"],
        "role": role,
    }


@pytest.mark.parametrize("employee_count", [50, 200])
def test_build_directory_executes_constant_four_queries(conn: sqlite3.Connection, employee_count: int) -> None:
    _seed_scaled_org(conn, employee_count)
    actor = _make_actor(conn, "manager")

    # Cold-cache path: constant 4 SELECT queries regardless of employee count
    rbac.invalidate_policy_cache(conn)
    cold_executed: list[str] = []
    conn.set_trace_callback(cold_executed.append)
    try:
        directory = rbac.build_directory(conn, actor)
    finally:
        conn.set_trace_callback(None)

    cold_selects = [q for q in cold_executed if q.strip().upper().startswith("SELECT")]
    assert len(cold_selects) == 4, f"Expected 4 cold SELECT queries for {employee_count} employees, got {len(cold_selects)}: {cold_selects}"
    assert directory["totalUsersInSource"] >= employee_count
    assert "FROM roles" in cold_selects[0]
    assert "FROM role_rules" in cold_selects[1]
    assert "FROM employees" in cold_selects[2]
    assert "FROM auth_accounts" in cold_selects[3]

    # Warm-cache path: skips roles and role_rules SELECTs, executing only employees + auth_accounts
    warm_executed: list[str] = []
    conn.set_trace_callback(warm_executed.append)
    try:
        warm_directory = rbac.build_directory(conn, actor)
    finally:
        conn.set_trace_callback(None)

    warm_selects = [q for q in warm_executed if q.strip().upper().startswith("SELECT")]
    assert len(warm_selects) == 2, f"Expected 2 warm SELECT queries for {employee_count} employees, got {len(warm_selects)}: {warm_selects}"
    assert warm_directory["totalUsersInSource"] == directory["totalUsersInSource"]
    assert "FROM employees" in warm_selects[0]
    assert "FROM auth_accounts" in warm_selects[1]


def test_classify_employee_role_standalone_and_preloaded_match(conn: sqlite3.Connection) -> None:
    rbac.seed_rbac_defaults(conn)
    roles = rbac._raw_roles(conn)
    rules = rbac._load_role_rules(conn)

    samples = [
        None,
        "",
        "Chief Technology Officer",
        "VP of Engineering",
        "Director of Platform · Core",
        "Engineering Manager · Backend",
        "Tech Lead · Frontend Development",
        "Senior Backend Engineer · Backend Development",
    ]

    for role_text in samples:
        standalone = rbac.classify_employee_role(conn, role_text)
        executed: list[str] = []
        conn.set_trace_callback(executed.append)
        try:
            preloaded = rbac.classify_employee_role(conn, role_text, roles=roles, rules=rules)
        finally:
            conn.set_trace_callback(None)

        assert preloaded == standalone
        assert executed == []


def test_dashboard_endpoints_query_budget_and_single_build_directory(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    db_path = tmp_path / "query_budget.db"
    monkeypatch.setattr(config, "settings", config.Settings(db_path=db_path, mode="local", bolna_api_key=None))
    conn = db.connect(db_path)
    db.init_db(conn)
    day = _seed_scaled_org(conn, 50)
    conn.close()

    client = TestClient(create_app())
    login = client.post(
        "/api/auth/login",
        json={"email": "em.platform@technova.example", "passcode": "mgr-eng"},
    )
    assert login.status_code == 200, login.text

    def measure_endpoint(url: str) -> tuple[int, int, object]:
        queries: list[str] = []
        build_dir_calls = 0

        orig_connect = db.connect
        orig_build_directory = rbac.build_directory

        def traced_connect(path: str | Path) -> sqlite3.Connection:
            c = orig_connect(path)
            c.set_trace_callback(queries.append)
            return c

        def counted_build_directory(c: sqlite3.Connection, actor: dict) -> dict:
            nonlocal build_dir_calls
            build_dir_calls += 1
            return orig_build_directory(c, actor)

        monkeypatch.setattr(db, "connect", traced_connect)
        monkeypatch.setattr(rbac, "build_directory", counted_build_directory)
        try:
            res = client.get(url)
            assert res.status_code == 200, f"{url}: {res.status_code} {res.text}"
            return len(queries), build_dir_calls, res.json()
        finally:
            monkeypatch.setattr(db, "connect", orig_connect)
            monkeypatch.setattr(rbac, "build_directory", orig_build_directory)

    updates_q, updates_bd, updates_body = measure_endpoint(f"/api/updates?date={day}")
    assert updates_bd == 1
    assert updates_q < 10, f"GET /api/updates executed {updates_q} queries (expected < 10)"
    assert isinstance(updates_body, list) and len(updates_body) > 0

    graph_q, graph_bd, graph_body = measure_endpoint(f"/api/dependencies/graph?as_of={day}")
    assert graph_bd == 1, f"GET /api/dependencies/graph called build_directory {graph_bd} times (expected 1)"
    assert graph_q < 20, f"GET /api/dependencies/graph executed {graph_q} queries (expected < 20)"
    assert isinstance(graph_body, dict) and "nodes" in graph_body and "edges" in graph_body and "promises" in graph_body

    timeline_q, timeline_bd, timeline_body = measure_endpoint(f"/api/timeline?date={day}")
    assert timeline_bd == 1, f"GET /api/timeline called build_directory {timeline_bd} times (expected 1)"
    assert timeline_q < 20, f"GET /api/timeline executed {timeline_q} queries (expected < 20)"
    assert isinstance(timeline_body, list) and len(timeline_body) > 0


def test_runtime_role_create_and_delete_reflected_immediately(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    db_path = tmp_path / "fresh_roles.db"
    monkeypatch.setattr(config, "settings", config.Settings(db_path=db_path, mode="local", bolna_api_key=None))
    conn = db.connect(db_path)
    db.init_db(conn)
    rbac.seed_rbac_defaults(conn)
    conn.close()

    client = TestClient(create_app())
    login = client.post(
        "/api/auth/login",
        json={"email": "cto@technova.example", "passcode": "exec-cto"},
    )
    assert login.status_code == 200, login.text

    before_ids = {r["roleId"] for r in client.get("/api/rbac/audit").json()["roleCoverage"]}
    assert "staff_eng" not in before_ids

    created = client.post(
        "/api/rbac/roles",
        json={
            "id": "staff_eng",
            "label": "Staff Engineer",
            "tier": 55,
            "inherits": ["team"],
            "scope": "team",
            "visibleRoleIds": ["staff_eng", "team"],
            "permissions": ["dashboard:view"],
        },
    )
    assert created.status_code == 201, created.text

    after_create_ids = {r["roleId"] for r in client.get("/api/rbac/audit").json()["roleCoverage"]}
    assert "staff_eng" in after_create_ids

    deleted = client.delete("/api/rbac/roles/staff_eng")
    assert deleted.status_code == 200, deleted.text

    after_delete_ids = {r["roleId"] for r in client.get("/api/rbac/audit").json()["roleCoverage"]}
    assert "staff_eng" not in after_delete_ids
