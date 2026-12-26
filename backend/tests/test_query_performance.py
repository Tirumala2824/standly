"""Regression tests for SQLite secondary indexes and batched list endpoint queries."""
from __future__ import annotations

import json
import sqlite3
from datetime import date as Date

from fastapi.testclient import TestClient

from app import config
from app.db import connect, init_db
from app.main import create_app
from app.routes import calls as calls_route
from app.routes import data as data_route
from app.routes import employees as employees_route
from app.services import commitments as commit_svc
from app.services import rbac

EXPECTED_INDEXES = {
    "idx_calls_employee_id",
    "idx_updates_call_id",
    "idx_updates_date_id",
    "idx_commitment_events_commitment_id",
}


def _existing_indexes(conn: sqlite3.Connection) -> set[str]:
    return {
        str(r[0])
        for r in conn.execute("SELECT name FROM sqlite_master WHERE type = 'index'").fetchall()
    }


def _plan_lines(conn: sqlite3.Connection, sql: str, params: tuple = ()) -> list[str]:
    return [str(r["detail"]) for r in conn.execute("EXPLAIN QUERY PLAN " + sql, params).fetchall()]


def _trace_sql(conn: sqlite3.Connection, fn, *args):
    queries: list[str] = []
    conn.set_trace_callback(queries.append)
    try:
        result = fn(*args)
    finally:
        conn.set_trace_callback(None)
    return result, queries


def _seed_scaled_dataset(conn: sqlite3.Connection, count: int) -> dict:
    rbac.seed_rbac_defaults(conn)
    emp_ids: list[int] = []
    emp_names: list[str] = []
    for i in range(1, count + 1):
        name = f"Engineer {i:03d}"
        emp_names.append(name)
        cur = conn.execute(
            "INSERT INTO employees (team_id, name, phone, role, consent) VALUES (1, ?, ?, ?, 1)",
            (name, f"+9191000{i:05d}", "Backend Engineer · Backend Development"),
        )
        emp_ids.append(int(cur.lastrowid))

    day = "2026-12-15"
    for i, emp_id in enumerate(emp_ids, start=1):
        # 2 calls per employee so latest-call selection is exercised
        conn.execute(
            "INSERT INTO calls (employee_id, execution_id, status, source, call_date) VALUES (?, ?, 'failed', 'seed', '2026-12-14')",
            (emp_id, f"old-exec-{count}-{i}"),
        )
        cur_call = conn.execute(
            "INSERT INTO calls (employee_id, execution_id, status, source, call_date) VALUES (?, ?, 'completed', 'seed', ?)",
            (emp_id, f"new-exec-{count}-{i}", day),
        )
        call_id = int(cur_call.lastrowid)
        cur_upd = conn.execute(
            "INSERT INTO updates (employee_id, call_id, update_date, today_plan) VALUES (?, ?, ?, ?)",
            (emp_id, call_id, day, f"Ship task {i}"),
        )
        upd_id = int(cur_upd.lastrowid)
        cur_c = conn.execute(
            "INSERT INTO commitments (employee_id, source_update_id, description, expected_date, status) VALUES (?, ?, ?, ?, 'open')",
            (emp_id, upd_id, f"Task {i}", day),
        )
        cid = int(cur_c.lastrowid)
        conn.execute(
            "INSERT INTO commitment_events (commitment_id, status, note, source_update_id, event_date, actor) "
            "VALUES (?, 'open', 'created', ?, ?, 'standly')",
            (cid, upd_id, day),
        )
        conn.execute(
            "INSERT INTO commitment_events (commitment_id, status, note, source_update_id, event_date, actor) "
            "VALUES (?, 'in_progress', 'working', ?, ?, 'standly')",
            (cid, upd_id, day),
        )
        iid = f"ins-{count}-{i:03d}"
        conn.execute(
            "INSERT INTO insights (id, subject_key, kind, title, severity, employees, evidence_ids, recommended_action, first_seen_date, last_seen_date) "
            "VALUES (?, ?, 'recurring_blocker', ?, 'high', ?, '[]', 'Check in', ?, ?)",
            (iid, f"subj-{count}-{i}", f"Blocker {i}", json.dumps([emp_names[i - 1]]), day, day),
        )
        conn.execute(
            "INSERT INTO actions (insight_id, kind, description, target_employee_id, payload, state, created_date) "
            "VALUES (?, 'follow_up_question', ?, ?, '{}', 'proposed', ?)",
            (iid, f"Follow up {i}", emp_id, day),
        )
    conn.commit()
    role = rbac.resolve_role(conn, "c_level")
    user = {
        "accountId": "org-exec-01",
        "name": "Meenakshi Rao",
        "email": "cto@technova.example",
        "team": "Executive Leadership",
        "role": role,
    }
    scope = rbac.get_scope(conn, user)
    return {"user": user, "scope": scope, "day": day, "emp_ids": emp_ids}


def test_init_db_creates_secondary_indexes_on_fresh_and_existing_databases(tmp_path):
    db_path = tmp_path / "indexes.db"
    conn = connect(db_path)
    init_db(conn)
    assert EXPECTED_INDEXES.issubset(_existing_indexes(conn))

    # Simulate an existing pre-migration database with live rows and none of the new indexes.
    conn.execute("INSERT INTO employees (team_id, name, phone, consent) VALUES (1, 'Asha', '+910001', 1)")
    for idx in EXPECTED_INDEXES:
        conn.execute(f"DROP INDEX IF EXISTS {idx}")
    conn.commit()
    assert EXPECTED_INDEXES.isdisjoint(_existing_indexes(conn))

    # Re-running init_db must idempotently recreate all four indexes without losing data.
    init_db(conn)
    init_db(conn)
    assert EXPECTED_INDEXES.issubset(_existing_indexes(conn))
    assert conn.execute("SELECT COUNT(*) FROM employees").fetchone()[0] == 1
    conn.close()


def test_explain_query_plan_uses_indexes_without_correlated_scans_or_temp_sorts(tmp_path):
    conn = connect(tmp_path / "plans.db")
    init_db(conn)
    _seed_scaled_dataset(conn, 25)

    # 1. GET /api/calls: grouped LEFT JOIN uses idx_updates_call_id with no correlated subquery or full updates scan.
    calls_plan = _plan_lines(
        conn,
        f"SELECT {calls_route.CALL_COLUMNS} {calls_route.CALL_FROM} ORDER BY c.id DESC",
    )
    calls_joined = "\n".join(calls_plan)
    assert "idx_updates_call_id" in calls_joined
    assert "CORRELATED SCALAR SUBQUERY" not in calls_joined
    assert "SCAN updates" not in calls_joined

    # 2. GET /api/calls/{call_id}: point lookup on idx_updates_call_id.
    detail_plan = _plan_lines(
        conn,
        f"SELECT {calls_route.CALL_COLUMNS}, c.transcript {calls_route.CALL_DETAIL_FROM} WHERE c.id = ?",
        (1, 1),
    )
    detail_joined = "\n".join(detail_plan)
    assert "idx_updates_call_id" in detail_joined
    assert "CORRELATED SCALAR SUBQUERY" not in detail_joined
    assert "SCAN updates" not in detail_joined

    # 3. GET /api/employees: latest call per employee uses idx_calls_employee_id without full scan or temp B-tree.
    emp_plan = _plan_lines(
        conn,
        """SELECT e.*, lc.id AS _last_call_id, lc.status AS _last_call_status,
                  lc.call_date AS _last_call_date, lc.source AS _last_call_source
           FROM employees e
           LEFT JOIN (
               SELECT employee_id, MAX(id) AS max_id
               FROM calls
               WHERE employee_id IN (1, 2, 3, 4, 5)
               GROUP BY employee_id
           ) latest ON latest.employee_id = e.id
           LEFT JOIN calls lc ON lc.id = latest.max_id
           WHERE e.id IN (1, 2, 3, 4, 5)
           ORDER BY e.id""",
    )
    emp_joined = "\n".join(emp_plan)
    assert "idx_calls_employee_id" in emp_joined
    assert "SCAN calls" not in emp_joined
    assert "USE TEMP B-TREE" not in emp_joined

    # 4. Commitment events loader uses idx_commitment_events_commitment_id without full scan or temp B-tree.
    events_plan = _plan_lines(
        conn,
        """SELECT ce.*, COALESCE(ce.event_date, u.update_date) AS day
           FROM commitment_events ce
           LEFT JOIN updates u ON u.id = ce.source_update_id
           WHERE ce.commitment_id IN (1, 2, 3, 4, 5)
           ORDER BY ce.commitment_id, ce.id""",
    )
    events_joined = "\n".join(events_plan)
    assert "idx_commitment_events_commitment_id" in events_joined
    assert "SCAN ce" not in events_joined
    assert "USE TEMP B-TREE" not in events_joined

    # 5. Date-filtered updates lookup uses idx_updates_date_id without full scan or temp B-tree.
    updates_plan = _plan_lines(
        conn,
        "SELECT id FROM updates WHERE update_date = ? ORDER BY id",
        ("2026-12-15",),
    )
    updates_joined = "\n".join(updates_plan)
    assert "idx_updates_date_id" in updates_joined
    assert "SCAN updates" not in updates_joined
    assert "USE TEMP B-TREE" not in updates_joined
    conn.close()


def test_list_endpoints_execute_constant_sql_queries_as_data_grows(tmp_path):
    counts_by_size: dict[int, dict[str, int]] = {}
    for size in (5, 40):
        conn = connect(tmp_path / f"scale_{size}.db")
        init_db(conn)
        ctx = _seed_scaled_dataset(conn, size)
        user, scope = ctx["user"], ctx["scope"]
        as_of = Date.fromisoformat(ctx["day"])

        calls_res, calls_q = _trace_sql(conn, calls_route.history, None, user, conn)
        emp_res, emp_q = _trace_sql(conn, employees_route.list_employees, user, scope, conn)
        comm_res, comm_q = _trace_sql(conn, data_route.commitments, as_of, None, True, user, scope, conn)
        act_res, act_q = _trace_sql(conn, data_route.list_actions, None, user, scope, conn)

        assert len(calls_res) == size * 2
        assert len(emp_res) == size
        assert len(comm_res) == size
        assert all(len(c["events"]) == 2 for c in comm_res)
        assert len(act_res) == size

        counts_by_size[size] = {
            "calls": len(calls_q),
            "employees": len(emp_q),
            "commitments": len(comm_q),
            "actions": len(act_q),
        }
        conn.close()

    # Query counts must be constant across an 8x increase in dataset size.
    assert counts_by_size[5] == counts_by_size[40]
    # calls_route.history also invokes rbac.build_directory(conn, user) internally
    # (4 constant queries) in addition to the single batched calls+updates query.
    assert counts_by_size[40]["calls"] <= 5
    assert counts_by_size[40]["employees"] <= 1
    assert counts_by_size[40]["commitments"] <= 3
    assert counts_by_size[40]["actions"] <= 3


def test_batched_endpoints_preserve_response_shape_sorting_nulls_and_rbac(tmp_path, monkeypatch):
    db_path = tmp_path / "parity.db"
    monkeypatch.setattr(config, "settings", config.Settings(db_path=db_path, mode="local", bolna_api_key=None))
    conn = connect(db_path)
    init_db(conn)
    rbac.seed_rbac_defaults(conn)

    # Backend team (visible to Rahul Sharma team_lead) vs Frontend team (Divya Rao).
    e1 = int(conn.execute(
        "INSERT INTO employees (team_id, name, phone, role, consent) VALUES (1, 'Rahul Sharma', '+910101', 'Tech Lead · Backend Development', 1)"
    ).lastrowid)
    e2 = int(conn.execute(
        "INSERT INTO employees (team_id, name, phone, role, consent) VALUES (1, 'Ananya Dev', '+910102', 'Backend Engineer · Backend Development', 1)"
    ).lastrowid)
    e3 = int(conn.execute(
        "INSERT INTO employees (team_id, name, phone, role, consent) VALUES (1, 'Divya Rao', '+910103', 'Frontend Developer · Frontend Development', 0)"
    ).lastrowid)

    # e1 has two calls; first has no update, second has two updates (update_id must be MIN(id)).
    c1 = int(conn.execute(
        "INSERT INTO calls (employee_id, execution_id, status, source, call_date) VALUES (?, 'c1', 'failed', 'seed', '2026-12-14')",
        (e1,),
    ).lastrowid)
    c2 = int(conn.execute(
        "INSERT INTO calls (employee_id, execution_id, status, source, call_date) VALUES (?, 'c2', 'completed', 'live', '2026-12-15')",
        (e1,),
    ).lastrowid)
    # e2 has no calls (last_call must be None).
    # e3 has one call.
    c3 = int(conn.execute(
        "INSERT INTO calls (employee_id, execution_id, status, source, call_date) VALUES (?, 'c3', 'completed', 'seed', '2026-12-15')",
        (e3,),
    ).lastrowid)

    u1 = int(conn.execute(
        "INSERT INTO updates (employee_id, call_id, update_date, today_plan) VALUES (?, ?, '2026-12-15', 'Plan A')",
        (e1, c2),
    ).lastrowid)
    conn.execute(
        "INSERT INTO updates (employee_id, call_id, update_date, today_plan) VALUES (?, ?, '2026-12-15', 'Plan A duplicate')",
        (e1, c2),
    )

    # Commitments: one with 2 events, one with 0 events, one for e3 (out of Rahul's scope).
    cm1 = int(conn.execute(
        "INSERT INTO commitments (employee_id, source_update_id, description, expected_date, status) VALUES (?, ?, 'Finish API', '2026-12-16', 'open')",
        (e1, u1),
    ).lastrowid)
    conn.execute(
        "INSERT INTO commitment_events (commitment_id, status, note, source_update_id, event_date, actor) VALUES (?, 'open', 'first', ?, '2026-12-15', 'standly')",
        (cm1, u1),
    )
    conn.execute(
        "INSERT INTO commitment_events (commitment_id, status, note, source_update_id, event_date, actor) VALUES (?, 'in_progress', 'second', ?, '2026-12-15', 'standly')",
        (cm1, u1),
    )
    cm2 = int(conn.execute(
        "INSERT INTO commitments (employee_id, source_update_id, description, expected_date, status) VALUES (?, NULL, 'No events item', '2026-12-16', 'open')",
        (e2,),
    ).lastrowid)
    conn.execute(
        "INSERT INTO commitments (employee_id, source_update_id, description, expected_date, status) VALUES (?, NULL, 'Frontend item', '2026-12-16', 'open')",
        (e3,),
    )

    # Actions: visible insight, out-of-scope insight, missing insight, and insight_id=None (target_employee_id).
    conn.execute(
        "INSERT INTO insights (id, subject_key, kind, title, severity, employees, evidence_ids, recommended_action, first_seen_date, last_seen_date) "
        "VALUES ('ins-be', 'sk-be', 'recurring_blocker', 'BE blocker', 'high', ?, '[]', 'Act', '2026-12-15', '2026-12-15')",
        (json.dumps(["Ananya Dev"]),),
    )
    conn.execute(
        "INSERT INTO insights (id, subject_key, kind, title, severity, employees, evidence_ids, recommended_action, first_seen_date, last_seen_date) "
        "VALUES ('ins-fe', 'sk-fe', 'recurring_blocker', 'FE blocker', 'high', ?, '[]', 'Act', '2026-12-15', '2026-12-15')",
        (json.dumps(["Divya Rao"]),),
    )
    conn.execute(
        "INSERT INTO actions (insight_id, kind, description, target_employee_id, payload, state) "
        "VALUES ('ins-be', 'follow_up_question', 'Ask Ananya', ?, '{}', 'proposed')",
        (e2,),
    )
    conn.execute(
        "INSERT INTO actions (insight_id, kind, description, target_employee_id, payload, state) "
        "VALUES ('ins-fe', 'follow_up_question', 'Ask Divya', ?, '{}', 'proposed')",
        (e3,),
    )
    conn.execute(
        "INSERT INTO actions (insight_id, kind, description, target_employee_id, payload, state) "
        "VALUES ('ins-missing', 'follow_up_question', 'Orphan action', ?, '{}', 'proposed')",
        (e1,),
    )
    conn.execute(
        "INSERT INTO actions (insight_id, kind, description, target_employee_id, payload, state) "
        "VALUES (NULL, 'relay_eta', 'Direct relay to Rahul', ?, '{}', 'proposed')",
        (e1,),
    )
    conn.commit()

    expected_cm1_events = commit_svc.events(conn, cm1)
    expected_e1_row = employees_route._row(conn, e1)
    expected_e2_row = employees_route._row(conn, e2)
    conn.close()

    client = TestClient(create_app())
    assert client.post("/api/auth/login", json={"email": "rahul.sharma@technova.example", "passcode": "lead-be"}).status_code == 200

    # /api/employees: scoped to Backend team (e1, e2), exact parity with _row(), ordered by id.
    emps = client.get("/api/employees").json()
    assert [e["id"] for e in emps] == [e1, e2]
    assert emps[0] == expected_e1_row
    assert emps[1] == expected_e2_row
    assert emps[0]["last_call"] == {"status": "completed", "call_date": "2026-12-15", "source": "live"}
    assert emps[1]["last_call"] is None
    assert all(not k.startswith("_last_call") for e in emps for k in e)

    # /api/calls & /api/calls/{id}: scoped to Backend team, exact update_id (MIN(id) or None), descending id.
    call_rows = client.get("/api/calls").json()
    assert [c["id"] for c in call_rows] == [c2, c1]
    assert call_rows[0]["update_id"] == u1
    assert call_rows[1]["update_id"] is None
    assert client.get(f"/api/calls/{c2}").json()["update_id"] == u1
    assert client.get(f"/api/calls/{c1}").json()["update_id"] is None
    assert client.get(f"/api/calls/{c3}").status_code == 403

    # /api/commitments?include_events=true: scoped to Backend team, exact event lists.
    comms = client.get("/api/commitments?as_of=2026-12-15&include_events=true").json()
    assert [c["id"] for c in comms] == [cm1, cm2]
    assert comms[0]["events"] == expected_cm1_events
    assert comms[1]["events"] == []

    # /api/actions: scoped to Backend team; excludes ins-fe and ins-missing; includes ins-be and direct relay.
    acts = client.get("/api/actions").json()
    descriptions = [a["description"] for a in acts]
    assert descriptions == ["Direct relay to Rahul", "Ask Ananya"]
    assert acts[0]["target_name"] == "Rahul Sharma"
    assert acts[1]["target_name"] == "Ananya Dev"


def test_chunked_in_queries_handle_over_500_ids(tmp_path):
    conn = connect(tmp_path / "chunked.db")
    init_db(conn)
    count = 550
    ctx = _seed_scaled_dataset(conn, count)
    user, scope = ctx["user"], ctx["scope"]
    as_of = Date.fromisoformat(ctx["day"])

    emps = employees_route.list_employees(user, scope, conn)
    assert len(emps) == count
    assert [e["id"] for e in emps] == sorted(e["id"] for e in emps)
    assert all(e["last_call"] is not None for e in emps)

    comms = data_route.commitments(as_of, None, True, user, scope, conn)
    assert len(comms) == count
    assert all(len(c["events"]) == 2 for c in comms)

    acts = data_route.list_actions(None, user, scope, conn)
    assert len(acts) == count
    conn.close()
