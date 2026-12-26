"""Regression tests for single-load report inputs, narrow call projections, and SQL date windowing."""
from __future__ import annotations

import sqlite3
from datetime import date, timedelta

from fastapi.testclient import TestClient

from app import config, db
from app.main import create_app
from app.schemas import ExtractedUpdate
from app.services import broker, rbac, reports
from app.services import commitments as commit_svc
from app.services import dependencies as dep_svc
from app.services.updates import record_update


def _seed_multi_day_history(conn: sqlite3.Connection, add_employee, report_day: str = "2026-12-20"):
    rahul = add_employee("Rahul Mehta", "+910100", role="Backend Engineer · Platform")
    priya = add_employee("Priya Nair", "+910101", role="Frontend Engineer · Frontend")
    arjun = add_employee("Arjun Rao", "+910102", role="QA Engineer · Platform")

    end = date.fromisoformat(report_day)
    # Historical updates well outside the 3-day dependency window (10..6 days before report_day).
    for days_ago in (10, 9, 8, 7, 6):
        day = (end - timedelta(days=days_ago)).isoformat()
        record_update(
            conn,
            rahul,
            day,
            ExtractedUpdate(
                employee_name="Rahul Mehta",
                today_plan=f"Historical task {days_ago}",
                blockers=[f"Old blocker waiting on Priya Nair {days_ago}"],
                dependencies=[f"Priya Nair - old dependency {days_ago}"],
            ),
        )
        record_update(
            conn,
            arjun,
            day,
            ExtractedUpdate(employee_name="Arjun Rao", blockers=["Still waiting for staging test credentials."]),
        )

    # Recent updates inside the 3-day dependency window.
    cur_r = conn.execute(
        "INSERT INTO calls (employee_id, execution_id, status, call_date, transcript) "
        "VALUES (?, 'exec-r-today', 'completed', ?, ?)",
        (rahul, report_day, "SENSITIVE_TRANSCRIPT_SHOULD_NOT_BE_SELECTED " * 20),
    )
    record_update(
        conn,
        rahul,
        report_day,
        ExtractedUpdate(
            employee_name="Rahul Mehta",
            yesterday_update="Worked on auth API.",
            today_plan="Finish auth API.",
            blockers=["Waiting for frontend API requirements from Priya Nair."],
            dependencies=["Priya Nair - frontend API requirements"],
        ),
        call_id=int(cur_r.lastrowid),
    )
    cur_p = conn.execute(
        "INSERT INTO calls (employee_id, execution_id, status, call_date, transcript) "
        "VALUES (?, 'exec-p-today', 'completed', ?, ?)",
        (priya, report_day, "ANOTHER_TRANSCRIPT_BLOB " * 20),
    )
    record_update(
        conn,
        priya,
        report_day,
        ExtractedUpdate(
            employee_name="Priya Nair",
            yesterday_update="Worked on login UI.",
            today_plan="Wire auth integration.",
            blockers=["Waiting for backend API documentation from Rahul Mehta."],
            dependencies=["Rahul Mehta - backend API documentation"],
        ),
        call_id=int(cur_p.lastrowid),
    )
    conn.execute(
        "INSERT INTO calls (employee_id, execution_id, status, call_date, transcript) "
        "VALUES (?, 'exec-a-pending', 'queued', ?, ?)",
        (arjun, report_day, "PENDING_TRANSCRIPT"),
    )
    conn.commit()
    return {"rahul": rahul, "priya": priya, "arjun": arjun}


def test_build_daily_report_loads_each_input_once_and_omits_transcript(conn, add_employee, monkeypatch):
    report_day = "2026-12-20"
    ids = _seed_multi_day_history(conn, add_employee, report_day)

    counts = {"load_updates": 0, "list_commitments": 0, "_names": 0, "_calls_on": 0}

    orig_load_updates = reports.load_updates
    orig_list_commitments = commit_svc.list_commitments
    orig_names = reports._names
    orig_calls_on = reports._calls_on

    def wrapped_load_updates(*args, **kwargs):
        counts["load_updates"] += 1
        return orig_load_updates(*args, **kwargs)

    def wrapped_list_commitments(*args, **kwargs):
        counts["list_commitments"] += 1
        return orig_list_commitments(*args, **kwargs)

    def wrapped_names(*args, **kwargs):
        counts["_names"] += 1
        return orig_names(*args, **kwargs)

    def wrapped_calls_on(*args, **kwargs):
        counts["_calls_on"] += 1
        return orig_calls_on(*args, **kwargs)

    monkeypatch.setattr(reports, "load_updates", wrapped_load_updates)
    monkeypatch.setattr(commit_svc, "list_commitments", wrapped_list_commitments)
    monkeypatch.setattr(reports, "_names", wrapped_names)
    monkeypatch.setattr(reports, "_calls_on", wrapped_calls_on)

    traced_sql: list[str] = []
    conn.set_trace_callback(traced_sql.append)
    try:
        report = reports.build_daily_report(conn, report_day)
    finally:
        conn.set_trace_callback(None)

    assert counts == {"load_updates": 1, "list_commitments": 1, "_names": 1, "_calls_on": 1}

    # Verify SQL query budget: no duplicate full-history or calls queries.
    updates_queries = [q for q in traced_sql if "FROM updates WHERE" in q]
    calls_queries = [q for q in traced_sql if "FROM calls c WHERE" in q]
    assert len(updates_queries) == 1
    assert len(calls_queries) == 1
    assert "SELECT c.id, c.employee_id, c.status FROM calls c" in calls_queries[0]
    assert "c.*" not in calls_queries[0]
    assert "transcript" not in calls_queries[0].lower()
    assert len(traced_sql) <= 12

    # Sanity-check report contents.
    assert report["summary"]["calls_completed"] == 2
    assert report["summary"]["calls_pending"] == 1
    assert any(i["kind"] == "circular_dependency" for i in report["insights"])

    # Scoped report must still detect global cross-team insights (e.g. Rahul <-> Priya) before filtering.
    scoped = reports.build_daily_report(conn, report_day, employee_ids={ids["rahul"]})
    assert any(i["kind"] == "circular_dependency" for i in scoped["insights"])


def test_compute_and_build_insights_respect_empty_preloaded_inputs(conn, add_employee):
    report_day = "2026-12-20"
    _seed_multi_day_history(conn, add_employee, report_day)

    traced_sql: list[str] = []
    conn.set_trace_callback(traced_sql.append)
    try:
        out = reports.build_insights(conn, report_day, updates=[], commitments=[], names={})
    finally:
        conn.set_trace_callback(None)

    assert out == []
    # Only person_aliases should be queried; updates, commitments, and employees must not be re-queried.
    assert not any("FROM updates" in q for q in traced_sql)
    assert not any("FROM commitments" in q for q in traced_sql)
    assert not any("FROM employees" in q for q in traced_sql)


def test_load_updates_since_filters_in_sql(conn, add_employee):
    report_day = "2026-12-20"
    _seed_multi_day_history(conn, add_employee, report_day)
    cutoff = (date.fromisoformat(report_day) - timedelta(days=dep_svc.WINDOW_DAYS)).isoformat()

    traced_sql: list[str] = []
    conn.set_trace_callback(traced_sql.append)
    try:
        bounded = reports.load_updates(conn, report_day, since=cutoff)
    finally:
        conn.set_trace_callback(None)

    assert len(traced_sql) == 1
    assert f"update_date >= '{cutoff}'" in traced_sql[0]
    assert f"update_date <= '{report_day}'" in traced_sql[0]
    assert all(cutoff <= u["update_date"] <= report_day for u in bounded)
    assert len(bounded) == 2

    unbounded = reports.load_updates(conn, report_day)
    assert len(unbounded) == 12


def test_broker_open_asks_uses_bounded_window_sql(conn, add_employee):
    report_day = "2026-12-20"
    ids = _seed_multi_day_history(conn, add_employee, report_day)
    cutoff = (date.fromisoformat(report_day) - timedelta(days=dep_svc.WINDOW_DAYS)).isoformat()

    traced_sql: list[str] = []
    conn.set_trace_callback(traced_sql.append)
    try:
        asks = broker.open_asks(conn, ids["priya"], report_day)
    finally:
        conn.set_trace_callback(None)

    assert len(asks) == 1
    assert asks[0]["from_id"] == ids["rahul"]
    assert asks[0]["since"] == report_day

    updates_queries = [q for q in traced_sql if "FROM updates" in q]
    assert len(updates_queries) == 1
    assert f"update_date >= '{cutoff}'" in updates_queries[0]
    assert f"update_date <= '{report_day}'" in updates_queries[0]


def test_dependency_graph_endpoint_uses_bounded_window_sql(tmp_path, monkeypatch):
    report_day = "2026-12-20"
    cutoff = (date.fromisoformat(report_day) - timedelta(days=dep_svc.WINDOW_DAYS)).isoformat()

    db_path = tmp_path / "dep_window.db"
    monkeypatch.setattr(config, "settings", config.Settings(db_path=db_path, mode="local", bolna_api_key=None))
    c = db.connect(db_path)
    db.init_db(c)
    rbac.seed_rbac_defaults(c)

    def _add(name: str, phone: str, role: str | None = None) -> int:
        cur = c.execute(
            "INSERT INTO employees (team_id, name, phone, consent, role) VALUES (1, ?, ?, 1, ?)",
            (name, phone, role),
        )
        c.commit()
        return int(cur.lastrowid)

    _seed_multi_day_history(c, _add, report_day)
    c.close()

    client = TestClient(create_app())
    assert client.post("/api/auth/login", json={"email": "cto@technova.example", "passcode": "exec-cto"}).status_code == 200

    traced_sql: list[str] = []
    orig_connect = db.connect

    def traced_connect(path=None):
        conn = orig_connect(path)
        conn.set_trace_callback(traced_sql.append)
        return conn

    monkeypatch.setattr(db, "connect", traced_connect)
    resp = client.get(f"/api/dependencies/graph?as_of={report_day}")
    assert resp.status_code == 200
    body = resp.json()
    assert len(body["edges"]) == 2
    assert all(e["mutual"] for e in body["edges"])

    updates_queries = [q for q in traced_sql if "FROM updates" in q]
    assert len(updates_queries) == 1
    assert f"update_date >= '{cutoff}'" in updates_queries[0]
    assert f"update_date <= '{report_day}'" in updates_queries[0]
