"""Security defaults, PII handling, retention, self-service, corrections and the Bolna payload adapter."""
import json
from pathlib import Path

import pytest
from fastapi.testclient import TestClient

from app import config
from app.db import connect, init_db
from app.main import create_app
from app.schemas import ExtractedUpdate
from app.services import privacy, rbac, webhooks
from app.services.updates import record_update

FIXTURE = json.loads((Path(__file__).parent / "fixtures" / "bolna_execution_completed.json").read_text(encoding="utf-8"))


def test_documented_bolna_payload_is_normalized_and_redacted(conn, add_employee):
    emp = add_employee("Rahul Mehta", "+910300")
    conn.execute("INSERT INTO employees (team_id, name, phone, consent) VALUES (1, 'Priya Nair', '+910301', 1)")
    conn.execute("INSERT INTO calls (employee_id, execution_id, status, call_date) VALUES (?, ?, 'queued', '2026-12-18')",
                 (emp, FIXTURE["id"]))
    conn.commit()
    ev = webhooks.normalize_bolna_event(FIXTURE)
    assert (ev["execution_id"], ev["status"], ev["provider_status"], ev["duration_seconds"]) == (FIXTURE["id"], "completed", "completed", 62)
    body = json.dumps(FIXTURE).encode()
    assert webhooks.ingest_event(conn, body, None, "sec", secret_header="sec") == "processed"
    call = conn.execute("SELECT * FROM calls").fetchone()
    assert "rahul@example.com" not in call["transcript"] and "90000 00001" not in call["transcript"]
    assert "[email]" in call["transcript"] and "[phone]" in call["transcript"]
    assert call["duration_seconds"] == 62 and call["processing_status"] == "processed"
    upd = conn.execute("SELECT * FROM updates").fetchone()
    assert upd["previous_commitment_status"] == "not_completed" and "API credentials" in upd["blockers"]


@pytest.mark.parametrize("raw,mapped", [("stopped", "failed"), ("error", "failed"), ("balance-low", "failed"),
                                        ("no-answer", "no_answer"), ("busy", "busy"), ("call-disconnected", "disconnected"),
                                        ("rescheduled", "rescheduled"), ("initiated", "initiated")])
def test_every_documented_bolna_status_maps(raw, mapped):
    assert webhooks.normalize_bolna_event({"id": "x", "status": raw})["status"] == mapped


def test_voicemail_completion_is_not_an_update(conn, add_employee):
    emp = add_employee("Rahul Mehta", "+910302")
    conn.execute("INSERT INTO calls (employee_id, execution_id, status) VALUES (?, 'vm', 'queued')", (emp,))
    conn.commit()
    body = json.dumps({"id": "vm", "status": "completed", "answered_by_voice_mail": True,
                       "transcript": "assistant: Hi\nuser: (voicemail greeting)"}).encode()
    assert webhooks.ingest_event(conn, body, None, "s", secret_header="s") == "ignored"
    assert conn.execute("SELECT status FROM calls").fetchone()[0] == "no_response"
    assert conn.execute("SELECT COUNT(*) FROM updates").fetchone()[0] == 0


def test_processing_failure_is_recorded_and_the_event_can_be_retried(conn, add_employee, monkeypatch):
    emp = add_employee("Rahul Mehta", "+910303")
    conn.execute("INSERT INTO calls (employee_id, execution_id, status) VALUES (?, 'boom', 'queued')", (emp,))
    conn.commit()
    body = json.dumps({"id": "boom", "status": "completed", "transcript": "user: I finished it."}).encode()
    monkeypatch.setattr(webhooks, "process_transcript", lambda *a, **k: (_ for _ in ()).throw(RuntimeError("model down")))
    with pytest.raises(RuntimeError):
        webhooks.ingest_event(conn, body, None, "s", secret_header="s")
    row = conn.execute("SELECT processing_status, processing_error FROM calls").fetchone()
    assert row["processing_status"] == "failed" and "model down" in row["processing_error"]
    monkeypatch.undo()
    assert webhooks.ingest_event(conn, body, None, "s", secret_header="s") == "processed"


def test_transcripts_are_purged_after_retention_but_updates_remain(conn, add_employee):
    emp = add_employee("Rahul Mehta", "+910304")
    cur = conn.execute("INSERT INTO calls (employee_id, execution_id, status, transcript, call_date) "
                       "VALUES (?, 'old', 'completed', 'user: hi', '2026-10-01')", (emp,))
    record_update(conn, emp, "2026-10-01", ExtractedUpdate(employee_name="Rahul Mehta", today_plan="x"), call_id=int(cur.lastrowid))
    conn.execute("INSERT INTO calls (employee_id, execution_id, status, transcript, call_date) "
                 "VALUES (?, 'new', 'completed', 'user: hi', '2026-12-17')", (emp,))
    conn.commit()
    assert privacy.purge_transcripts(conn, "2026-12-18", 30) == 1
    kept = {r["execution_id"]: r["transcript"] for r in conn.execute("SELECT execution_id, transcript FROM calls")}
    assert kept == {"old": None, "new": "user: hi"}
    assert conn.execute("SELECT COUNT(*) FROM updates").fetchone()[0] == 1


def test_production_mode_refuses_to_start_without_secrets(monkeypatch, tmp_path):
    monkeypatch.setattr(config, "settings", config.Settings(db_path=tmp_path / "p.db", mode="production"))
    with pytest.raises(rbac.InsecureConfiguration):
        rbac.check_production_secrets()


def test_production_mode_never_seeds_demo_accounts(monkeypatch, tmp_path):
    monkeypatch.setattr(config, "settings", config.Settings(db_path=tmp_path / "p.db", mode="production",
                                                            session_secret="x" * 32, bolna_webhook_secret="y"))
    c = connect(config.settings.db_path)
    init_db(c)
    rbac.seed_rbac_defaults(c)
    assert c.execute("SELECT COUNT(*) FROM auth_accounts").fetchone()[0] == 0


def test_tokens_signed_with_another_key_are_rejected(monkeypatch, tmp_path):
    monkeypatch.setattr(config, "settings", config.Settings(db_path=tmp_path / "p.db", session_secret="key-one"))
    token = rbac.create_session_token({"accountId": "a", "roleId": "team"})
    assert rbac.verify_session_token(token)
    monkeypatch.setattr(config, "settings", config.Settings(db_path=tmp_path / "p.db", session_secret="key-two"))
    assert rbac.verify_session_token(token) is None


@pytest.fixture
def client(tmp_path, monkeypatch):
    monkeypatch.setattr(config, "settings", config.Settings(db_path=tmp_path / "api.db", mode="local", bolna_api_key=None))
    c = connect(config.settings.db_path)
    init_db(c)
    rbac.seed_rbac_defaults(c)
    divya = int(c.execute("INSERT INTO employees (team_id, name, phone, consent, role) VALUES "
                          "(1, 'Divya Rao', '+91-XXXXX-0013', 1, 'Frontend Developer · Frontend Development')").lastrowid)
    sneha = int(c.execute("INSERT INTO employees (team_id, name, phone, consent, role) VALUES "
                          "(1, 'Sneha Iyer', '+91-XXXXX-0010', 1, 'Senior React Developer · Frontend Development')").lastrowid)
    uid = record_update(c, divya, "2026-12-18", ExtractedUpdate(employee_name="Divya Rao", blockers=["I'm not blocked, all good."]))
    other = record_update(c, sneha, "2026-12-18", ExtractedUpdate(employee_name="Sneha Iyer", today_plan="Build the table."))
    c.commit()
    c.close()
    tc = TestClient(create_app())
    assert tc.post("/api/auth/login", json={"email": "divya.rao@technova.example", "passcode": "team-fe"}).status_code == 200
    return tc, {"divya": divya, "sneha": sneha, "own_update": uid, "other_update": other}


def test_engineer_self_service_view_correct_skip_export_and_withdraw(client):
    tc, ids = client
    me = tc.get("/api/me").json()
    assert me["employee"]["name"] == "Divya Rao" and "performance scores" in me["never_stored"]
    fixed = tc.patch(f"/api/updates/{ids['own_update']}", json={"blockers": [], "note": "that was not a blocker"})
    assert fixed.status_code == 200 and fixed.json()["blockers"] == [] and fixed.json()["corrected"] == 1
    assert tc.patch(f"/api/updates/{ids['other_update']}", json={"blockers": []}).status_code == 403
    assert tc.post("/api/me/skip-today").json()["skip_date"]
    assert tc.post("/api/me/consent", json={"consent": False}).json() == {"consent": False}
    assert tc.get("/api/me").json()["employee"]["consent"] is False
    assert "exported_at" in tc.get("/api/me/export").json()
    assert tc.post("/api/me/deletion-request").status_code == 202
    c = connect(config.settings.db_path)
    actions = [r[0] for r in c.execute("SELECT action FROM audit_log ORDER BY id")]
    assert {"update_corrected", "skip_today", "consent_withdrawn", "data_exported", "deletion_requested"} <= set(actions)


def test_reading_role_policy_requires_a_session(tmp_path, monkeypatch):
    monkeypatch.setattr(config, "settings", config.Settings(db_path=tmp_path / "r.db"))
    assert TestClient(create_app()).get("/api/rbac/roles").status_code == 401


def test_api_responses_include_security_headers(client):
    tc, _ = client
    for path in ("/api/health", "/api/me"):
        res = tc.get(path)
        assert res.status_code == 200
        assert res.headers["x-content-type-options"] == "nosniff"
        assert res.headers["x-frame-options"] == "DENY"
        assert res.headers["referrer-policy"] == "no-referrer"
        assert res.headers["cache-control"] == "no-store"


def test_cors_preflight_enforces_explicit_methods_and_headers(tmp_path, monkeypatch):
    monkeypatch.setattr(config, "settings", config.Settings(db_path=tmp_path / "cors.db"))
    tc = TestClient(create_app())

    allowed = tc.options(
        "/api/health",
        headers={
            "Origin": "http://localhost:3000",
            "Access-Control-Request-Method": "PATCH",
            "Access-Control-Request-Headers": "Content-Type, Accept",
        },
    )
    assert allowed.status_code == 200
    allow_methods = {m.strip() for m in allowed.headers["access-control-allow-methods"].split(",")}
    assert allow_methods == {"GET", "POST", "PATCH", "DELETE", "OPTIONS"}
    assert "*" not in allowed.headers["access-control-allow-methods"]
    allow_headers = {h.strip().lower() for h in allowed.headers["access-control-allow-headers"].split(",")}
    assert {"content-type", "accept"} <= allow_headers
    assert "*" not in allowed.headers["access-control-allow-headers"]
    assert allowed.headers["access-control-allow-credentials"] == "true"
    assert allowed.headers["x-content-type-options"] == "nosniff"

    disallowed_method = tc.options(
        "/api/health",
        headers={
            "Origin": "http://localhost:3000",
            "Access-Control-Request-Method": "PUT",
        },
    )
    assert disallowed_method.status_code == 400

    disallowed_header = tc.options(
        "/api/health",
        headers={
            "Origin": "http://localhost:3000",
            "Access-Control-Request-Method": "POST",
            "Access-Control-Request-Headers": "X-Unexpected-Header",
        },
    )
    assert disallowed_header.status_code == 400
