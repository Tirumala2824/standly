"""SQLite WAL mode, pure-read endpoints, atomic upserts, migration deduplication, and rollback tests."""
from __future__ import annotations

import json
import sqlite3
import threading
import time
from concurrent.futures import ThreadPoolExecutor
from datetime import datetime

import pytest
from fastapi import Depends
from fastapi.testclient import TestClient

from app import config, db, seed
from app.config import IST_TZ
from app.main import create_app
from app.schemas import ExtractedUpdate
from app.services import actions, insights, privacy, rbac, reports, webhooks
from app.services.updates import record_update

DEMO_NOW = datetime(2026, 12, 18, 10, 30, tzinfo=IST_TZ)


def test_connect_configures_wal_normal_foreign_keys_and_busy_timeout(tmp_path):
    conn = db.connect(tmp_path / "pragmas.db")
    try:
        assert conn.execute("PRAGMA journal_mode").fetchone()[0].lower() == "wal"
        assert conn.execute("PRAGMA synchronous").fetchone()[0] == 1
        assert conn.execute("PRAGMA foreign_keys").fetchone()[0] == 1
        assert conn.execute("PRAGMA busy_timeout").fetchone()[0] == db.BUSY_TIMEOUT_MS
    finally:
        conn.close()


def test_read_endpoints_succeed_on_read_only_connection_with_zero_writes(tmp_path, monkeypatch):
    db_path = tmp_path / "readonly.db"
    monkeypatch.setattr(
        config,
        "settings",
        config.Settings(db_path=db_path, mode="demo", demo_now=DEMO_NOW, bolna_api_key=None),
    )
    seed.load(db_path=db_path)

    app = create_app()
    client = TestClient(app)
    assert client.post(
        "/api/auth/login",
        json={"email": "em.platform@technova.example", "passcode": "mgr-eng"},
    ).status_code == 200

    # Override get_conn with a strictly read-only SQLite connection (mode=ro + query_only=ON).
    def readonly_conn():
        c = sqlite3.connect(f"file:{db_path}?mode=ro", uri=True, check_same_thread=False)
        c.row_factory = sqlite3.Row
        c.execute("PRAGMA query_only = ON")
        try:
            yield c
        finally:
            c.close()

    app.dependency_overrides[db.get_conn] = readonly_conn
    try:
        ins_res = client.get("/api/insights?as_of=2026-12-18")
        assert ins_res.status_code == 200
        ins_list = ins_res.json()
        assert ins_list

        detail_res = client.get(f"/api/insights/{ins_list[0]['id']}?as_of=2026-12-18")
        assert detail_res.status_code == 200

        daily_res = client.get("/api/reports/daily?date=2026-12-18")
        assert daily_res.status_code == 200
        assert daily_res.json()["summary"]["insight_count"] == len(ins_list)

        # Historical and future dates must also work as pure reads.
        assert client.get("/api/reports/daily?date=2026-12-17").status_code == 200
        assert client.get("/api/reports/daily?date=2026-12-20").status_code == 200

        md_res = client.get("/api/reports/daily.md?date=2026-12-18")
        assert md_res.status_code == 200
        assert "# Standly daily brief" in md_res.text

        voice_res = client.post(
            "/api/voice/query",
            json={"question": "What should the Tech Lead review first?", "date": "2026-12-18"},
        )
        assert voice_res.status_code == 200
        assert voice_res.json()["grounded"] is True
    finally:
        app.dependency_overrides.clear()


def test_concurrent_persist_and_propose_are_atomic_and_deduplicated(tmp_path):
    db_path = tmp_path / "concurrent.db"
    setup_conn = db.connect(db_path)
    db.init_db(setup_conn)
    setup_conn.close()

    subject_key = "circular:1:2"
    ins_id = insights.stable_id(subject_key)
    workers = 8
    barrier = threading.Barrier(workers)

    def worker(idx: int) -> int | None:
        c = db.connect(db_path)
        try:
            computed = [
                {
                    "id": ins_id,
                    "subject_key": subject_key,
                    "kind": "circular_dependency",
                    "title": "Potential dependency conflict: Rahul & Priya",
                    "severity": "high",
                    "employees": ["Rahul Mehta", "Priya Nair"],
                    "evidence": [{"update_id": 100 + idx, "employee": "Rahul Mehta", "update_date": "2026-12-18", "quote": "q"}],
                    "recommended_action": "Hold a 15-minute sync.",
                    "detected_on": "2026-12-17" if idx % 2 == 0 else "2026-12-18",
                }
            ]
            barrier.wait()
            insights.persist(c, computed, "2026-12-18")
            aid = actions.propose(
                c,
                "coordinate_sync",
                "Hold a 15-minute sync between Rahul Mehta and Priya Nair.",
                insight_id=ins_id,
                payload={"employees": ["Rahul Mehta", "Priya Nair"]},
                created_date="2026-12-18",
            )
            c.commit()
            return aid
        finally:
            c.close()

    with ThreadPoolExecutor(max_workers=workers) as pool:
        action_ids = list(pool.map(worker, range(workers)))

    assert all(aid is not None for aid in action_ids)
    assert len(set(action_ids)) == 1

    check = db.connect(db_path)
    try:
        rows = check.execute("SELECT * FROM insights WHERE subject_key = ?", (subject_key,)).fetchall()
        assert len(rows) == 1
        assert json.loads(rows[0]["evidence_ids"]) == [100 + i for i in range(workers)]
        assert rows[0]["first_seen_date"] == "2026-12-17"
        assert rows[0]["last_seen_date"] == "2026-12-18"

        act_rows = check.execute("SELECT * FROM actions WHERE kind = 'coordinate_sync' AND insight_id = ?", (ins_id,)).fetchall()
        assert len(act_rows) == 1
    finally:
        check.close()


def test_global_alias_upserts_atomically_without_duplicates(tmp_path, monkeypatch):
    db_path = tmp_path / "aliases.db"
    monkeypatch.setattr(config, "settings", config.Settings(db_path=db_path, mode="local", bolna_api_key=None))
    c = db.connect(db_path)
    db.init_db(c)
    rbac.seed_rbac_defaults(c)
    sneha_iyer = int(c.execute(
        "INSERT INTO employees (team_id, name, phone, consent, role) VALUES (1, 'Sneha Iyer', '+910401', 1, 'FE · Frontend Development')"
    ).lastrowid)
    sneha_rao = int(c.execute(
        "INSERT INTO employees (team_id, name, phone, consent, role) VALUES (1, 'Sneha Rao', '+910402', 1, 'BE · Backend Development')"
    ).lastrowid)
    naveen = int(c.execute(
        "INSERT INTO employees (team_id, name, phone, consent, role) VALUES (1, 'Naveen Kumar', '+910403', 1, 'BE · Backend Development')"
    ).lastrowid)
    record_update(
        c,
        naveen,
        "2026-12-17",
        ExtractedUpdate(employee_name="Naveen Kumar", blockers=["Waiting on Sneha for the SMTP credentials."]),
    )
    c.commit()
    c.close()

    client = TestClient(create_app())
    assert client.post("/api/auth/login", json={"email": "cto@technova.example", "passcode": "exec-cto"}).status_code == 200

    # First global alias (speaker_id = None) -> Sneha Iyer.
    r1 = client.post("/api/aliases", json={"alias": "Sneha", "employee_id": sneha_iyer, "speaker_id": None})
    assert r1.status_code == 201
    # Second global alias for the same alias -> Sneha Rao should update in place, not duplicate.
    r2 = client.post("/api/aliases", json={"alias": "Sneha", "employee_id": sneha_rao, "speaker_id": None})
    assert r2.status_code == 201

    check = db.connect(db_path)
    try:
        rows = check.execute("SELECT alias, employee_id, speaker_id FROM person_aliases WHERE alias = 'Sneha'").fetchall()
        assert len(rows) == 1
        assert rows[0]["employee_id"] == sneha_rao
        assert rows[0]["speaker_id"] is None
    finally:
        check.close()

    ins = client.get("/api/insights?as_of=2026-12-17").json()
    assert any(i["kind"] == "one_way_dependency" and i["employees"] == ["Naveen Kumar", "Sneha Rao"] for i in ins)


def test_migrate_deduplicates_legacy_null_keyed_rows_idempotently(tmp_path):
    db_path = tmp_path / "legacy.db"
    c = db.connect(db_path)
    # Create legacy schema with nullable UNIQUE constraints and duplicate NULL-keyed rows.
    c.executescript(
        """
        CREATE TABLE teams (id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE);
        INSERT INTO teams (id, name) VALUES (1, 'Default Team');
        CREATE TABLE employees (
            id INTEGER PRIMARY KEY,
            team_id INTEGER NOT NULL REFERENCES teams(id),
            name TEXT NOT NULL,
            phone TEXT NOT NULL,
            role TEXT,
            consent INTEGER NOT NULL DEFAULT 0,
            calling_window_start TEXT NOT NULL DEFAULT '10:00',
            calling_window_end TEXT NOT NULL DEFAULT '18:00'
        );
        INSERT INTO employees (id, team_id, name, phone, consent) VALUES (1, 1, 'Sneha Iyer', '+910001', 1);
        INSERT INTO employees (id, team_id, name, phone, consent) VALUES (2, 1, 'Sneha Rao', '+910002', 1);
        CREATE TABLE actions (
            id INTEGER PRIMARY KEY,
            insight_id TEXT,
            promise_id INTEGER,
            kind TEXT NOT NULL,
            description TEXT NOT NULL,
            target_employee_id INTEGER REFERENCES employees(id),
            payload TEXT NOT NULL DEFAULT '{}',
            state TEXT NOT NULL DEFAULT 'proposed',
            decided_by TEXT,
            decided_at TEXT,
            decision_note TEXT,
            delivered_call_id INTEGER,
            created_date TEXT,
            created_at TEXT NOT NULL DEFAULT (datetime('now')),
            UNIQUE (kind, insight_id, promise_id, target_employee_id)
        );
        INSERT INTO actions (id, insight_id, promise_id, kind, description, target_employee_id)
        VALUES (10, 'ins-1', NULL, 'coordinate_sync', 'first', NULL),
               (11, 'ins-1', NULL, 'coordinate_sync', 'duplicate', NULL);
        CREATE TABLE person_aliases (
            id INTEGER PRIMARY KEY,
            alias TEXT NOT NULL,
            employee_id INTEGER NOT NULL REFERENCES employees(id),
            speaker_id INTEGER REFERENCES employees(id),
            source TEXT NOT NULL DEFAULT 'lead',
            created_at TEXT NOT NULL DEFAULT (datetime('now')),
            UNIQUE (alias, speaker_id)
        );
        INSERT INTO person_aliases (id, alias, employee_id, speaker_id)
        VALUES (20, 'Sneha', 1, NULL),
               (21, 'Sneha', 2, NULL);
        """
    )
    c.commit()

    # Running init_db twice must deduplicate cleanly and be idempotent.
    db.init_db(c)
    db.init_db(c)

    act_rows = c.execute("SELECT id, description FROM actions").fetchall()
    assert [(r["id"], r["description"]) for r in act_rows] == [(10, "first")]

    alias_rows = c.execute("SELECT id, employee_id FROM person_aliases").fetchall()
    assert [(r["id"], r["employee_id"]) for r in alias_rows] == [(21, 2)]

    # Normalized unique indexes must now reject raw duplicate NULL-keyed inserts.
    with pytest.raises(sqlite3.IntegrityError):
        c.execute(
            "INSERT INTO actions (insight_id, promise_id, kind, description, target_employee_id) "
            "VALUES ('ins-1', NULL, 'coordinate_sync', 'dup', NULL)"
        )
    with pytest.raises(sqlite3.IntegrityError):
        c.execute("INSERT INTO person_aliases (alias, employee_id, speaker_id) VALUES ('Sneha', 1, NULL)")
    c.close()


def test_exception_after_privacy_audit_rolls_back_domain_and_audit_log(tmp_path, monkeypatch):
    db_path = tmp_path / "rollback.db"
    monkeypatch.setattr(config, "settings", config.Settings(db_path=db_path, mode="local", bolna_api_key=None))
    c = db.connect(db_path)
    db.init_db(c)
    rbac.seed_rbac_defaults(c)
    emp_id = int(c.execute(
        "INSERT INTO employees (team_id, name, phone, consent) VALUES (1, 'Rahul Mehta', '+910501', 1)"
    ).lastrowid)
    c.commit()
    c.close()

    app = create_app()

    @app.post("/api/_test/fail-after-audit")
    def fail_after_audit(conn: sqlite3.Connection = Depends(db.get_conn)):
        conn.execute("UPDATE employees SET consent = 0 WHERE id = ?", (emp_id,))
        privacy.audit(conn, "Lead", "consent_withdrawn", "employee", emp_id, "should roll back")
        raise RuntimeError("simulated crash after audit")

    client = TestClient(app, raise_server_exceptions=False)
    res = client.post("/api/_test/fail-after-audit")
    assert res.status_code == 500

    check = db.connect(db_path)
    try:
        assert check.execute("SELECT consent FROM employees WHERE id = ?", (emp_id,)).fetchone()[0] == 1
        assert check.execute("SELECT COUNT(*) FROM audit_log").fetchone()[0] == 0
    finally:
        check.close()


def test_webhook_and_correction_materialize_insights_before_next_read(tmp_path, monkeypatch):
    db_path = tmp_path / "materialize.db"
    monkeypatch.setattr(config, "settings", config.Settings(db_path=db_path, mode="local", bolna_api_key=None))
    c = db.connect(db_path)
    db.init_db(c)
    rbac.seed_rbac_defaults(c)
    rahul = int(c.execute(
        "INSERT INTO employees (team_id, name, phone, consent, role) VALUES (1, 'Rahul Mehta', '+910601', 1, 'BE · Backend Development')"
    ).lastrowid)
    priya = int(c.execute(
        "INSERT INTO employees (team_id, name, phone, consent, role) VALUES (1, 'Priya Nair', '+910602', 1, 'FE · Frontend Development')"
    ).lastrowid)
    c.execute("INSERT INTO calls (employee_id, execution_id, status, call_date) VALUES (?, 'ex-r', 'queued', '2026-12-18')", (rahul,))
    c.execute("INSERT INTO calls (employee_id, execution_id, status, call_date) VALUES (?, 'ex-p', 'queued', '2026-12-18')", (priya,))
    c.commit()

    secret = "test"
    p1 = json.dumps({
        "id": "ex-r",
        "status": "completed",
        "transcript": "user: I am waiting for the frontend API requirements from Priya Nair.",
    }).encode()
    p2 = json.dumps({
        "id": "ex-p",
        "status": "completed",
        "transcript": "user: I am waiting for the backend API documentation from Rahul Mehta.",
    }).encode()
    assert webhooks.ingest_event(c, p1, webhooks.sign(secret, p1), secret) == "processed"
    assert webhooks.ingest_event(c, p2, webhooks.sign(secret, p2), secret) == "processed"

    # Without any GET request, insights and coordinate_sync action must already be materialized.
    circ_rows = c.execute("SELECT * FROM insights WHERE kind = 'circular_dependency'").fetchall()
    assert len(circ_rows) == 1
    sync_rows = c.execute(
        "SELECT * FROM actions WHERE kind = 'coordinate_sync' AND insight_id = ?",
        (circ_rows[0]["id"],),
    ).fetchall()
    assert len(sync_rows) == 1

    # Also test update correction materializing a new insight before any GET request.
    arjun = int(c.execute(
        "INSERT INTO employees (team_id, name, phone, consent, role) VALUES (1, 'Arjun Rao', '+910603', 1, 'QA · QA & Testing')"
    ).lastrowid)
    record_update(c, arjun, "2026-12-17", ExtractedUpdate(employee_name="Arjun Rao", blockers=["Waiting for test credentials."]))
    u2 = record_update(c, arjun, "2026-12-18", ExtractedUpdate(employee_name="Arjun Rao", today_plan="Run tests."))
    c.commit()
    assert c.execute("SELECT COUNT(*) FROM insights WHERE kind = 'recurring_blocker'").fetchone()[0] == 0
    c.close()

    client = TestClient(create_app())
    assert client.post("/api/auth/login", json={"email": "cto@technova.example", "passcode": "exec-cto"}).status_code == 200
    patch_res = client.patch(f"/api/updates/{u2}", json={"blockers": ["Still waiting for test credentials."]})
    assert patch_res.status_code == 200

    check = db.connect(db_path)
    try:
        assert check.execute("SELECT COUNT(*) FROM insights WHERE kind = 'recurring_blocker'").fetchone()[0] == 1
    finally:
        check.close()


def test_parallel_dashboard_reads_and_concurrent_webhook_writes(tmp_path, monkeypatch):
    db_path = tmp_path / "parallel.db"
    monkeypatch.setattr(
        config,
        "settings",
        config.Settings(db_path=db_path, mode="demo", demo_now=DEMO_NOW, bolna_api_key=None),
    )
    seed.load(db_path=db_path)

    app = create_app()
    client = TestClient(app)
    assert client.post(
        "/api/auth/login",
        json={"email": "em.platform@technova.example", "passcode": "mgr-eng"},
    ).status_code == 200
    cookies = dict(client.cookies)

    setup = db.connect(db_path)
    rahul = setup.execute("SELECT id FROM employees WHERE name = 'Rahul Mehta'").fetchone()["id"]
    for i in range(4):
        setup.execute(
            "INSERT INTO calls (employee_id, execution_id, status, call_date) VALUES (?, ?, 'queued', '2026-12-18')",
            (rahul, f"par-ex-{i}"),
        )
    setup.commit()
    setup.close()

    read_paths = [
        "/api/reports/daily?date=2026-12-18",
        "/api/insights?as_of=2026-12-18",
        "/api/commitments?as_of=2026-12-18",
        "/api/actions",
        "/api/promises?as_of=2026-12-18",
        "/api/employees",
    ]

    def run_reads(idx: int) -> list[int]:
        tc = TestClient(app)
        tc.cookies.update(cookies)
        return [tc.get(p).status_code for p in read_paths]

    def run_webhook(idx: int) -> str:
        c = db.connect(db_path)
        try:
            secret = "test"
            payload = json.dumps({
                "id": f"par-ex-{idx}",
                "status": "completed",
                "transcript": "user: Still waiting for the frontend API requirements from Priya Nair.",
            }).encode()
            return webhooks.ingest_event(c, payload, webhooks.sign(secret, payload), secret)
        finally:
            c.close()

    with ThreadPoolExecutor(max_workers=8) as pool:
        read_futs = [pool.submit(run_reads, i) for i in range(4)]
        write_futs = [pool.submit(run_webhook, i) for i in range(4)]
        for f in read_futs:
            assert f.result() == [200] * len(read_paths)
        for f in write_futs:
            assert f.result() == "processed"


def test_commitment_status_and_alias_materialize_insights_and_actions_before_read(tmp_path, monkeypatch):
    db_path = tmp_path / "write_paths.db"
    monkeypatch.setattr(
        config,
        "settings",
        config.Settings(db_path=db_path, mode="local", demo_now=DEMO_NOW, bolna_api_key=None),
    )
    c = db.connect(db_path)
    db.init_db(c)
    rbac.seed_rbac_defaults(c)
    sneha_iyer = int(c.execute(
        "INSERT INTO employees (team_id, name, phone, consent, role) VALUES (1, 'Sneha Iyer', '+910701', 1, 'FE · Frontend Development')"
    ).lastrowid)
    sneha_rao = int(c.execute(
        "INSERT INTO employees (team_id, name, phone, consent, role) VALUES (1, 'Sneha Rao', '+910702', 1, 'BE · Backend Development')"
    ).lastrowid)
    naveen = int(c.execute(
        "INSERT INTO employees (team_id, name, phone, consent, role) VALUES (1, 'Naveen Kumar', '+910703', 1, 'BE · Backend Development')"
    ).lastrowid)

    # Create a commitment due yesterday that was mistakenly marked reported_done.
    record_update(
        c,
        naveen,
        "2026-12-16",
        ExtractedUpdate(
            employee_name="Naveen Kumar",
            today_plan="Finish checkout webhook retry worker.",
            expected_date="2026-12-17",
        ),
    )
    cid = int(c.execute("SELECT id FROM commitments WHERE employee_id = ?", (naveen,)).fetchone()["id"])
    c.execute("UPDATE commitments SET status = 'reported_done', reported_done = 1 WHERE id = ?", (cid,))

    # Create a pending circular dependency blocked only by an ambiguous first name ("Sneha").
    record_update(
        c,
        naveen,
        "2026-12-18",
        ExtractedUpdate(
            employee_name="Naveen Kumar",
            blockers=["Waiting on Sneha for the payment webhook contract."],
        ),
    )
    record_update(
        c,
        sneha_rao,
        "2026-12-18",
        ExtractedUpdate(
            employee_name="Sneha Rao",
            blockers=["Waiting on Naveen Kumar for the retry worker schema."],
        ),
    )
    c.commit()
    assert c.execute("SELECT COUNT(*) FROM insights WHERE kind = 'delayed_commitment'").fetchone()[0] == 0
    assert c.execute("SELECT COUNT(*) FROM insights WHERE kind = 'circular_dependency'").fetchone()[0] == 0
    assert c.execute("SELECT COUNT(*) FROM actions WHERE kind = 'coordinate_sync'").fetchone()[0] == 0
    c.close()

    client = TestClient(create_app())
    assert client.post("/api/auth/login", json={"email": "cto@technova.example", "passcode": "exec-cto"}).status_code == 200

    # 1. Updating commitment status back to open materializes delayed_commitment before any GET.
    status_res = client.post(f"/api/commitments/{cid}/status", json={"status": "open", "note": "still pending"})
    assert status_res.status_code == 200

    # 2. Adding an alias resolving "Sneha" -> Sneha Rao materializes circular_dependency + coordinate_sync before any GET.
    alias_res = client.post("/api/aliases", json={"alias": "Sneha", "employee_id": sneha_rao, "speaker_id": naveen})
    assert alias_res.status_code == 201

    check = db.connect(db_path)
    try:
        assert sneha_iyer != sneha_rao
        assert check.execute("SELECT COUNT(*) FROM insights WHERE kind = 'delayed_commitment'").fetchone()[0] == 1
        circ = check.execute("SELECT id FROM insights WHERE kind = 'circular_dependency'").fetchone()
        assert circ is not None
        sync_actions = check.execute(
            "SELECT * FROM actions WHERE kind = 'coordinate_sync' AND insight_id = ?",
            (circ["id"],),
        ).fetchall()
        assert len(sync_actions) == 1
    finally:
        check.close()


def test_date_rollover_delayed_commitment_is_read_only_and_reviewable(tmp_path, monkeypatch):
    db_path = tmp_path / "rollover.db"
    monkeypatch.setattr(
        config,
        "settings",
        config.Settings(db_path=db_path, mode="local", demo_now=DEMO_NOW, bolna_api_key=None),
    )
    c = db.connect(db_path)
    db.init_db(c)
    rbac.seed_rbac_defaults(c)
    rahul = int(c.execute(
        "INSERT INTO employees (team_id, name, phone, consent, role) VALUES (1, 'Rahul Mehta', '+910801', 1, 'BE · Backend Development')"
    ).lastrowid)
    # On 2026-12-18, expected_date='2026-12-18' is not delayed yet; on 2026-12-19 it rolls over to delayed.
    record_update(
        c,
        rahul,
        "2026-12-17",
        ExtractedUpdate(
            employee_name="Rahul Mehta",
            today_plan="Deliver OpenAPI spec for payments.",
            expected_date="2026-12-18",
        ),
    )
    c.commit()
    assert c.execute("SELECT COUNT(*) FROM insights WHERE kind = 'delayed_commitment'").fetchone()[0] == 0
    c.close()

    app = create_app()
    client = TestClient(app)
    assert client.post("/api/auth/login", json={"email": "cto@technova.example", "passcode": "exec-cto"}).status_code == 200

    # Read next day's daily report over a strictly read-only connection (zero writes allowed).
    def readonly_conn():
        ro = sqlite3.connect(f"file:{db_path}?mode=ro", uri=True, check_same_thread=False)
        ro.row_factory = sqlite3.Row
        ro.execute("PRAGMA query_only = ON")
        try:
            yield ro
        finally:
            ro.close()

    app.dependency_overrides[db.get_conn] = readonly_conn
    try:
        daily = client.get("/api/reports/daily?date=2026-12-19")
        assert daily.status_code == 200
        payload = daily.json()
        delayed = [i for i in payload["insights"] if i["kind"] == "delayed_commitment"]
        assert len(delayed) == 1
        ins = delayed[0]
        assert ins["first_seen_date"] == "2026-12-19"
        assert ins["is_new"] is True
        assert ins["needs_review"] is True
        assert payload["summary"]["new_insights"] >= 1
    finally:
        app.dependency_overrides.clear()

    # Confirm the read performed zero writes to insights.
    check = db.connect(db_path)
    try:
        assert check.execute("SELECT COUNT(*) FROM insights WHERE id = ?", (ins["id"],)).fetchone()[0] == 0
    finally:
        check.close()

    # Reviewing the unpersisted date-rollover insight must persist it first and succeed.
    review_res = client.post(
        f"/api/insights/{ins['id']}/review",
        json={"decision": "accepted", "as_of": "2026-12-19", "note": "Following up with Rahul"},
    )
    assert review_res.status_code == 201
    assert review_res.json()["decision"] == "accepted"

    check2 = db.connect(db_path)
    try:
        row = check2.execute("SELECT first_seen_date, last_seen_date FROM insights WHERE id = ?", (ins["id"],)).fetchone()
        assert row is not None
        assert row["first_seen_date"] == "2026-12-19"
        assert check2.execute("SELECT COUNT(*) FROM insight_reviews WHERE insight_id = ?", (ins["id"],)).fetchone()[0] == 1
    finally:
        check2.close()


def test_webhook_ingest_rolls_back_dedupe_key_when_insight_sync_fails(tmp_path, monkeypatch):
    db_path = tmp_path / "webhook_atomic.db"
    c = db.connect(db_path)
    db.init_db(c)
    rahul = int(c.execute(
        "INSERT INTO employees (team_id, name, phone, consent, role) VALUES (1, 'Rahul Mehta', '+910901', 1, 'BE · Backend Development')"
    ).lastrowid)
    c.execute("INSERT INTO calls (employee_id, execution_id, status, call_date) VALUES (?, 'ex-atomic', 'queued', '2026-12-18')", (rahul,))
    c.commit()

    secret = "test"
    payload = json.dumps({
        "id": "ex-atomic",
        "status": "completed",
        "transcript": "user: Finished auth middleware and starting checkout tests today.",
    }).encode()
    sig = webhooks.sign(secret, payload)

    real_sync = reports.sync_insights

    def boom(*args, **kwargs):
        raise RuntimeError("simulated insight sync failure")

    monkeypatch.setattr(reports, "sync_insights", boom)
    with pytest.raises(RuntimeError, match="simulated insight sync failure"):
        webhooks.ingest_event(c, payload, sig, secret)

    # Dedupe key and update must have rolled back cleanly so a retry can succeed.
    assert c.execute("SELECT COUNT(*) FROM webhook_events").fetchone()[0] == 0
    assert c.execute("SELECT COUNT(*) FROM updates").fetchone()[0] == 0

    monkeypatch.setattr(reports, "sync_insights", real_sync)
    assert webhooks.ingest_event(c, payload, sig, secret) == "processed"
    assert c.execute("SELECT COUNT(*) FROM webhook_events WHERE result = 'processed'").fetchone()[0] == 1
    assert c.execute("SELECT COUNT(*) FROM updates").fetchone()[0] == 1
    c.close()


def test_twelve_concurrent_daily_reports_complete_without_lock_stalls(tmp_path, monkeypatch):
    db_path = tmp_path / "concurrent12.db"
    monkeypatch.setattr(
        config,
        "settings",
        config.Settings(db_path=db_path, mode="demo", demo_now=DEMO_NOW, bolna_api_key=None),
    )
    seed.load(db_path=db_path)

    app = create_app()
    client = TestClient(app)
    assert client.post(
        "/api/auth/login",
        json={"email": "em.platform@technova.example", "passcode": "mgr-eng"},
    ).status_code == 200
    cookies = dict(client.cookies)

    workers = 12
    barrier = threading.Barrier(workers)

    def fetch_daily(_: int) -> tuple[int, int, float]:
        tc = TestClient(app)
        tc.cookies.update(cookies)
        barrier.wait()
        t0 = time.perf_counter()
        res = tc.get("/api/reports/daily?date=2026-12-18")
        elapsed_ms = (time.perf_counter() - t0) * 1000.0
        count = res.json()["summary"]["insight_count"] if res.status_code == 200 else -1
        return res.status_code, count, elapsed_ms

    with ThreadPoolExecutor(max_workers=workers) as pool:
        results = list(pool.map(fetch_daily, range(workers)))

    statuses = [r[0] for r in results]
    counts = [r[1] for r in results]
    latencies_ms = [r[2] for r in results]

    assert statuses == [200] * workers
    assert len(set(counts)) == 1 and counts[0] > 0
    # Must stay dramatically below the 22,787.44 ms rollback-journal write-lock baseline.
    assert max(latencies_ms) < 5000.0

