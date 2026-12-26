"""Regression tests for the versioned in-process RBAC policy cache and directory query bounds."""
from __future__ import annotations

import sqlite3
from concurrent.futures import ThreadPoolExecutor

from fastapi.testclient import TestClient

from app import config, db
from app.db import connect, init_db
from app.main import create_app
from app.schemas import ExtractedUpdate
from app.services import rbac
from app.services.updates import record_update


def _login(client: TestClient, email: str, passcode: str) -> None:
    res = client.post("/api/auth/login", json={"email": email, "passcode": passcode})
    assert res.status_code == 200, res.text


def _seed_50_employees(db_path):
    conn = connect(db_path)
    init_db(conn)
    rbac.seed_rbac_defaults(conn)
    roles = [
        "Backend Engineer · Backend Development",
        "Frontend Developer · Frontend Development",
        "Tech Lead · Backend Development",
        "Engineering Manager · Platform",
        "Senior Developer · Data Engineering",
    ]
    emp_ids: list[int] = []
    for i in range(1, 51):
        role = roles[i % len(roles)]
        cur = conn.execute(
            "INSERT INTO employees (team_id, name, phone, consent, role) VALUES (1, ?, ?, 1, ?)",
            (f"Engineer {i:02d}", f"+91-91000-{i:04d}", role),
        )
        emp_ids.append(int(cur.lastrowid))

    # Add a few updates and a promise so graph, updates, and timeline have real rows
    upd1 = record_update(
        conn,
        emp_ids[0],
        "2026-12-20",
        ExtractedUpdate(
            employee_name="Engineer 01",
            today_plan="Ship auth cache",
            blockers=["Waiting on Engineer 02 for schema review"],
            dependencies=["Engineer 02"],
        ),
    )
    record_update(
        conn,
        emp_ids[1],
        "2026-12-20",
        ExtractedUpdate(
            employee_name="Engineer 02",
            today_plan="Review schema",
            blockers=[],
        ),
    )
    conn.execute(
        """INSERT INTO promises (owner_id, beneficiary_id, subject, due_date, due_time, source_update_id, quote, state, created_date)
           VALUES (?, ?, 'schema review', '2026-12-20', '16:00', ?, 'Will review by 4 PM', 'open', '2026-12-20')""",
        (emp_ids[1], emp_ids[0], upd1),
    )
    conn.commit()
    conn.close()
    return emp_ids


def _trace_selects(conn: sqlite3.Connection) -> list[str]:
    queries: list[str] = []

    def _cb(sql: str) -> None:
        stripped = sql.strip()
        if stripped.upper().startswith("SELECT"):
            queries.append(stripped)

    conn.set_trace_callback(_cb)
    return queries


def test_cold_and_warm_cache_build_directory_query_counts(tmp_path):
    db_path = tmp_path / "dir_counts.db"
    _seed_50_employees(db_path)

    rbac.invalidate_policy_cache()
    conn = connect(db_path)
    try:
        actor = {
            "accountId": "org-mgr-01",
            "email": "em.platform@technova.example",
            "name": "Vikramaditya Bose",
            "title": "Engineering Manager",
            "team": "Engineering Management",
            "roleId": "manager",
            "role": rbac.resolve_role(conn, "manager"),
        }
        # Invalidate so build_directory starts with a cold cache
        rbac.invalidate_policy_cache(conn)
        cold_queries = _trace_selects(conn)
        directory = rbac.build_directory(conn, actor)
        conn.set_trace_callback(None)

        assert directory["totalUsersInSource"] >= 50
        # Cold-cache build_directory: roles, role_rules, employees, auth_accounts = 4 SELECT queries
        assert len(cold_queries) == 4, f"Expected 4 cold SELECT queries, got {len(cold_queries)}: {cold_queries}"

        # Warm-cache build_directory: zero roles / role_rules queries, only employees + auth_accounts
        warm_queries = _trace_selects(conn)
        directory2 = rbac.build_directory(conn, actor)
        conn.set_trace_callback(None)

        assert directory2["totalUsersInSource"] == directory["totalUsersInSource"]
        assert not any("FROM roles" in q for q in warm_queries)
        assert not any("FROM role_rules" in q for q in warm_queries)
        assert len(warm_queries) == 2
    finally:
        conn.close()


def test_warm_cache_require_session_and_dashboard_query_bounds_at_50_employees(tmp_path, monkeypatch):
    db_path = tmp_path / "bench50.db"
    monkeypatch.setattr(config, "settings", config.Settings(db_path=db_path, mode="local", bolna_api_key=None))
    _seed_50_employees(db_path)

    client = TestClient(create_app())
    _login(client, "em.platform@technova.example", "mgr-eng")

    # Warm up policy cache
    assert client.get("/api/auth/me").status_code == 200

    # Intercept connect() to trace every SELECT executed during each HTTP request
    traced_selects: list[str] = []
    real_connect = db.connect

    def _traced_connect(path):
        c = real_connect(path)

        def _cb(sql: str) -> None:
            s = sql.strip()
            if s.upper().startswith("SELECT"):
                traced_selects.append(s)

        c.set_trace_callback(_cb)
        return c

    monkeypatch.setattr(db, "connect", _traced_connect)

    # Track build_directory invocation count
    build_calls = 0
    real_build_directory = rbac.build_directory

    def _counted_build_directory(*args, **kwargs):
        nonlocal build_calls
        build_calls += 1
        return real_build_directory(*args, **kwargs)

    monkeypatch.setattr(rbac, "build_directory", _counted_build_directory)

    # 1. Warm-cache require_session (/api/auth/me) executes zero roles/role_rules queries
    traced_selects.clear()
    res = client.get("/api/auth/me")
    assert res.status_code == 200
    assert not any("FROM roles" in q for q in traced_selects)
    assert not any("FROM role_rules" in q for q in traced_selects)

    # 2. GET /api/updates at 50 employees: < 6 SELECT queries, zero roles/role_rules queries
    traced_selects.clear()
    build_calls = 0
    res = client.get("/api/updates")
    assert res.status_code == 200
    assert build_calls == 1
    assert not any("FROM roles" in q for q in traced_selects)
    assert not any("FROM role_rules" in q for q in traced_selects)
    assert len(traced_selects) < 6, f"Expected < 6 queries on /api/updates, got {len(traced_selects)}: {traced_selects}"

    # 3. GET /api/dependencies/graph at 50 employees: build_directory once, < 15 SELECT queries
    traced_selects.clear()
    build_calls = 0
    res = client.get("/api/dependencies/graph?as_of=2026-12-20")
    assert res.status_code == 200
    assert build_calls == 1
    assert not any("FROM roles" in q for q in traced_selects)
    assert not any("FROM role_rules" in q for q in traced_selects)
    assert len(traced_selects) < 15, f"Expected < 15 queries on /api/dependencies/graph, got {len(traced_selects)}: {traced_selects}"

    # 4. GET /api/timeline at 50 employees: build_directory once, bounded queries
    traced_selects.clear()
    build_calls = 0
    res = client.get("/api/timeline?date=2026-12-20")
    assert res.status_code == 200
    assert build_calls == 1
    assert not any("FROM roles" in q for q in traced_selects)
    assert not any("FROM role_rules" in q for q in traced_selects)
    assert len(traced_selects) < 10, f"Expected < 10 queries on /api/timeline, got {len(traced_selects)}: {traced_selects}"


def test_role_create_and_delete_invalidate_cache_immediately(tmp_path, monkeypatch):
    db_path = tmp_path / "rbac_mut.db"
    monkeypatch.setattr(config, "settings", config.Settings(db_path=db_path, mode="local", bolna_api_key=None))
    conn = connect(db_path)
    init_db(conn)
    rbac.seed_rbac_defaults(conn)
    conn.close()

    client = TestClient(create_app())
    _login(client, "cto@technova.example", "exec-cto")

    # Warm cache via GET /api/rbac/roles
    before = client.get("/api/rbac/roles")
    assert before.status_code == 200
    assert all(r["id"] != "staff_eng" for r in before.json()["roles"])

    # Create role -> immediately visible on next GET
    created = client.post(
        "/api/rbac/roles",
        json={
            "id": "staff_eng",
            "label": "Staff Engineer",
            "group": "custom",
            "tier": 55,
            "inherits": ["team"],
            "scope": "team",
            "visibleRoleIds": ["staff_eng", "team"],
            "permissions": ["dashboard:view"],
        },
    )
    assert created.status_code == 201
    after_create = client.get("/api/rbac/roles")
    assert after_create.status_code == 200
    assert any(r["id"] == "staff_eng" and r["label"] == "Staff Engineer" for r in after_create.json()["roles"])

    # Delete role -> immediately absent on next GET
    deleted = client.delete("/api/rbac/roles/staff_eng")
    assert deleted.status_code == 200
    after_delete = client.get("/api/rbac/roles")
    assert after_delete.status_code == 200
    assert all(r["id"] != "staff_eng" for r in after_delete.json()["roles"])


def test_external_sqlite_write_triggers_cache_refresh_via_data_version(tmp_path):
    db_path = tmp_path / "external_write.db"
    conn1 = connect(db_path)
    init_db(conn1)
    rbac.seed_rbac_defaults(conn1)

    try:
        # Warm cache on conn1
        assert rbac.resolve_role(conn1, "external_role") is None
        assert rbac.classify_employee_role(conn1, "Principal Architect")["id"] == "team"

        # External write on a completely separate connection (simulating another process)
        conn2 = connect(db_path)
        try:
            conn2.execute(
                """INSERT INTO roles (id, label, role_group, tier, inherits, scope, visible_role_ids, tone, permissions)
                   VALUES ('external_role', 'Principal', 'custom', 75, '["team"]', 'all', '["*"]', '#ffffff', '["dashboard:view"]')"""
            )
            conn2.execute(
                "INSERT INTO role_rules (role_id, match_terms, priority) VALUES ('external_role', '[\"principal\"]', 5)"
            )
            conn2.commit()
        finally:
            conn2.close()

        # Reused conn1 detects PRAGMA data_version change and refreshes
        refreshed = rbac.resolve_role(conn1, "external_role")
        assert refreshed is not None
        assert refreshed["label"] == "Principal"
        assert rbac.classify_employee_role(conn1, "Principal Architect")["id"] == "external_role"

        # A freshly opened conn3 also observes the external write (never serves stale cache)
        conn3 = connect(db_path)
        try:
            conn3.execute("UPDATE roles SET label = 'Principal v2' WHERE id = 'external_role'")
            conn3.commit()
        finally:
            conn3.close()

        conn4 = connect(db_path)
        try:
            latest = rbac.resolve_role(conn4, "external_role")
            assert latest is not None
            assert latest["label"] == "Principal v2"
        finally:
            conn4.close()
    finally:
        conn1.close()


def test_cache_isolation_across_databases_and_memory_bypass(tmp_path):
    db_a = tmp_path / "a.db"
    db_b = tmp_path / "b.db"
    conn_a = connect(db_a)
    conn_b = connect(db_b)
    mem_conn = connect(":memory:")
    try:
        for c in (conn_a, conn_b, mem_conn):
            init_db(c)
            rbac.seed_rbac_defaults(c)

        conn_a.execute(
            """INSERT INTO roles (id, label, role_group, tier, inherits, scope, visible_role_ids, tone, permissions)
               VALUES ('only_in_a', 'Only A', 'custom', 50, '[]', 'team', '["only_in_a"]', '#c8ff3e', '["dashboard:view"]')"""
        )
        conn_a.commit()
        rbac.invalidate_policy_cache(conn_a)

        assert rbac.resolve_role(conn_a, "only_in_a") is not None
        assert rbac.resolve_role(conn_b, "only_in_a") is None

        # :memory: connection bypasses cache and sees direct writes immediately
        assert rbac.resolve_role(mem_conn, "mem_role") is None
        mem_conn.execute(
            """INSERT INTO roles (id, label, role_group, tier, inherits, scope, visible_role_ids, tone, permissions)
               VALUES ('mem_role', 'Mem Role', 'custom', 50, '[]', 'team', '["mem_role"]', '#c8ff3e', '["dashboard:view"]')"""
        )
        mem_conn.commit()
        assert rbac.resolve_role(mem_conn, "mem_role") is not None
    finally:
        conn_a.close()
        conn_b.close()
        mem_conn.close()


def test_cached_roles_are_defensively_copied_and_thread_safe(tmp_path):
    db_path = tmp_path / "immutable_threadsafe.db"
    conn = connect(db_path)
    init_db(conn)
    rbac.seed_rbac_defaults(conn)
    conn.close()

    c = connect(db_path)
    try:
        role = rbac.resolve_role(c, "manager")
        assert role is not None
        orig_perms = list(role["effectivePermissions"])
        role["label"] = "CORRUPTED"
        role["permissions"].append("hacked:perm")
        role["effectivePermissions"].append("hacked:perm")
        role["effectiveVisibleRoleIds"].append("hacked_role")

        fresh = rbac.resolve_role(c, "manager")
        assert fresh is not None
        assert fresh["label"] == "Manager"
        assert "hacked:perm" not in fresh["permissions"]
        assert fresh["effectivePermissions"] == orig_perms
        assert "hacked_role" not in fresh["effectiveVisibleRoleIds"]
    finally:
        c.close()

    def _worker(idx: int) -> str:
        wconn = connect(db_path)
        try:
            r = rbac.resolve_role(wconn, "manager")
            assert r is not None
            classified = rbac.classify_employee_role(wconn, "Tech Lead · Backend")
            assert classified["id"] == "team_lead"
            return f"{idx}:{r['id']}"
        finally:
            wconn.close()

    with ThreadPoolExecutor(max_workers=8) as pool:
        results = list(pool.map(_worker, range(32)))
    assert len(results) == 32
    assert all(r.endswith(":manager") for r in results)


def test_employee_creation_immediately_visible_with_warm_policy_cache(tmp_path, monkeypatch):
    db_path = tmp_path / "emp_mut.db"
    monkeypatch.setattr(config, "settings", config.Settings(db_path=db_path, mode="local", bolna_api_key=None))
    conn = connect(db_path)
    init_db(conn)
    rbac.seed_rbac_defaults(conn)
    conn.close()

    client = TestClient(create_app())
    _login(client, "director.platform@technova.example", "exec-dir")

    # Warm cache
    res0 = client.get("/api/employees")
    assert res0.status_code == 200
    assert len(res0.json()) == 0

    # Add engineer via POST /api/employees
    created = client.post(
        "/api/employees",
        json={"name": "Aarav Nair", "phone": "+91-99999-0001", "role": "Backend Engineer · Platform", "consent": True},
    )
    assert created.status_code == 201

    # Immediately visible in /api/employees and /api/auth/directory
    res1 = client.get("/api/employees")
    assert res1.status_code == 200
    assert [e["name"] for e in res1.json()] == ["Aarav Nair"]

    directory = client.get("/api/auth/directory")
    assert directory.status_code == 200
    assert any(u["name"] == "Aarav Nair" and u["roleId"] == "team" for u in directory.json()["visibleUsers"])
