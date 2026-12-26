"""Security defaults, PII handling, retention, self-service, corrections and the Bolna payload adapter."""
import json
from pathlib import Path

import pytest
from fastapi.testclient import TestClient

from app import config
from app.db import connect, init_db
from app.main import create_app
from app.schemas import ExtractedUpdate
from app.services import bolna_client, extraction, privacy, rbac, webhooks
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


@pytest.mark.parametrize("raw,mapped", [("stopped", "cancelled"), ("canceled", "cancelled"), ("cancelled", "cancelled"),
                                        ("error", "failed"), ("balance-low", "failed"),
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


def test_invalid_standly_mode_fails_closed_and_seeds_nothing(monkeypatch, tmp_path):
    monkeypatch.setenv("STANDLY_MODE", "prod")
    with pytest.raises(rbac.InsecureConfiguration):
        config.Settings(db_path=tmp_path / "bad.db")
    with pytest.raises(rbac.InsecureConfiguration):
        config.Settings(db_path=tmp_path / "bad.db", mode="prod")
    assert not (tmp_path / "bad.db").exists()


@pytest.mark.parametrize(
    "session_secret,webhook_secret,cors_origins",
    [
        ("x", "w" * 32, ("https://standly.example.com",)),
        ("s" * 32, "y", ("https://standly.example.com",)),
        ("s" * 31, "w" * 32, ("https://standly.example.com",)),
        (" " * 32, "w" * 32, ("https://standly.example.com",)),
        ("s" * 32, "w" * 32, ("*",)),
        ("s" * 32, "w" * 32, ()),
        ("s" * 32, "w" * 32, ("http://standly.example.com",)),
        ("s" * 32, "w" * 32, ("https://localhost:3000",)),
        ("s" * 32, "w" * 32, ("https://127.0.0.1:3000",)),
        ("s" * 32, "w" * 32, ("https://standly.example.com/subpath",)),
    ],
)
def test_production_rejects_weak_secrets_and_insecure_cors(
    monkeypatch, tmp_path, session_secret, webhook_secret, cors_origins
):
    monkeypatch.setattr(
        config,
        "settings",
        config.Settings(
            db_path=tmp_path / "prod.db",
            mode="production",
            session_secret=session_secret,
            bolna_webhook_secret=webhook_secret,
            cors_origins=cors_origins,
        ),
    )
    with pytest.raises(rbac.InsecureConfiguration):
        rbac.check_production_secrets()


def test_production_create_app_rejects_wildcard_cors_and_accepts_valid_https(monkeypatch, tmp_path):
    monkeypatch.setattr(
        config,
        "settings",
        config.Settings(
            db_path=tmp_path / "prod.db",
            mode="production",
            session_secret="s" * 32,
            bolna_webhook_secret="w" * 32,
            cors_origins=("*",),
        ),
    )
    with pytest.raises(rbac.InsecureConfiguration):
        create_app()

    monkeypatch.setattr(
        config,
        "settings",
        config.Settings(
            db_path=tmp_path / "prod.db",
            mode="production",
            session_secret="s" * 32,
            bolna_webhook_secret="w" * 32,
            cors_origins=("https://standly.example.com",),
        ),
    )
    rbac.check_production_secrets()
    assert create_app() is not None


def _seeded_client(tmp_path, monkeypatch, proxy_hops: int = 0) -> tuple[TestClient, Path]:
    db_path = tmp_path / "auth.db"
    monkeypatch.setattr(
        config,
        "settings",
        config.Settings(db_path=db_path, mode="local", bolna_api_key=None, proxy_hops=proxy_hops),
    )
    c = connect(db_path)
    init_db(c)
    rbac.seed_rbac_defaults(c)
    c.close()
    return TestClient(create_app()), db_path


def test_sessions_store_sha256_hash_and_cleanup_expired_rows(tmp_path, monkeypatch):
    tc, db_path = _seeded_client(tmp_path, monkeypatch)
    res = tc.post("/api/auth/login", json={"email": "cto@technova.example", "passcode": "exec-cto"})
    assert res.status_code == 200
    raw_token = res.cookies.get(rbac.SESSION_COOKIE)
    assert raw_token

    c = connect(db_path)
    rows = c.execute("SELECT token_hash, account_id, expires_at, revoked_at FROM auth_sessions").fetchall()
    assert len(rows) == 1
    assert rows[0]["token_hash"] == rbac.hash_session_token(raw_token)
    assert rows[0]["token_hash"] != raw_token
    assert rows[0]["revoked_at"] is None

    expired_token = rbac.create_session(c, "org-exec-01", ttl_seconds=-10)
    c.close()
    assert TestClient(create_app()).get(
        "/api/auth/me", headers={"Authorization": f"Bearer {expired_token}"}
    ).status_code == 401

    c = connect(db_path)
    assert rbac.cleanup_expired_sessions(c) == 1
    assert c.execute("SELECT COUNT(*) FROM auth_sessions").fetchone()[0] == 1
    c.close()


def test_demoted_account_loses_permissions_on_next_request(tmp_path, monkeypatch):
    tc, db_path = _seeded_client(tmp_path, monkeypatch)
    assert tc.post("/api/auth/login", json={"email": "cto@technova.example", "passcode": "exec-cto"}).status_code == 200
    before = tc.get("/api/auth/me")
    assert before.status_code == 200
    assert before.json()["roleId"] == "c_level"
    assert "roles:manage" in before.json()["permissions"]

    c = connect(db_path)
    c.execute("UPDATE auth_accounts SET role_id = 'team' WHERE email = 'cto@technova.example'")
    c.commit()
    c.close()

    after = tc.get("/api/auth/me")
    assert after.status_code == 200
    assert after.json()["roleId"] == "team"
    assert "roles:manage" not in after.json()["permissions"]


def test_logout_and_account_deletion_revoke_cookie_and_bearer(tmp_path, monkeypatch):
    tc, db_path = _seeded_client(tmp_path, monkeypatch)
    res = tc.post("/api/auth/login", json={"email": "cto@technova.example", "passcode": "exec-cto"})
    assert res.status_code == 200
    token = res.cookies.get(rbac.SESSION_COOKIE)
    assert token

    fresh = TestClient(create_app())
    assert fresh.get("/api/auth/me", headers={"Authorization": f"Bearer {token}"}).status_code == 200
    assert tc.post("/api/auth/logout").status_code == 200
    assert fresh.get("/api/auth/me", headers={"Authorization": f"Bearer {token}"}).status_code == 401
    fresh.cookies.set(rbac.SESSION_COOKIE, token)
    assert fresh.get("/api/auth/me").status_code == 401
    fresh.cookies.clear()

    res2 = tc.post("/api/auth/login", json={"email": "cto@technova.example", "passcode": "exec-cto"})
    assert res2.status_code == 200
    token2 = res2.cookies.get(rbac.SESSION_COOKIE)
    assert token2

    c = connect(db_path)
    c.execute("DELETE FROM auth_accounts WHERE email = 'cto@technova.example'")
    c.commit()
    c.close()

    assert tc.get("/api/auth/me").status_code == 401
    assert fresh.get("/api/auth/me", headers={"Authorization": f"Bearer {token2}"}).status_code == 401


def test_cookie_flags_are_proxy_gated_on_login_and_logout(tmp_path, monkeypatch):
    tc0, _ = _seeded_client(tmp_path / "h0", monkeypatch, proxy_hops=0)
    login0 = tc0.post(
        "/api/auth/login",
        json={"email": "cto@technova.example", "passcode": "exec-cto"},
        headers={"x-forwarded-proto": "https"},
    )
    assert login0.status_code == 200
    login0_cookie = login0.headers.get("set-cookie", "")
    assert "httponly" in login0_cookie.lower()
    assert "samesite=lax" in login0_cookie.lower()
    assert "secure" not in login0_cookie.lower()

    logout0 = tc0.post("/api/auth/logout", headers={"x-forwarded-proto": "https"})
    assert logout0.status_code == 200
    logout0_cookie = logout0.headers.get("set-cookie", "")
    assert "httponly" in logout0_cookie.lower()
    assert "samesite=lax" in logout0_cookie.lower()
    assert "secure" not in logout0_cookie.lower()

    tc1, _ = _seeded_client(tmp_path / "h1", monkeypatch, proxy_hops=1)
    login1 = tc1.post(
        "/api/auth/login",
        json={"email": "cto@technova.example", "passcode": "exec-cto"},
        headers={"x-forwarded-proto": "https"},
    )
    assert login1.status_code == 200
    login1_cookie = login1.headers.get("set-cookie", "")
    assert "httponly" in login1_cookie.lower()
    assert "secure" in login1_cookie.lower()

    logout1 = tc1.post("/api/auth/logout", headers={"x-forwarded-proto": "https"})
    assert logout1.status_code == 200
    logout1_cookie = logout1.headers.get("set-cookie", "")
    assert "httponly" in logout1_cookie.lower()
    assert "secure" in logout1_cookie.lower()


def test_login_throttling_returns_429_with_retry_after_and_respects_proxy_hops(tmp_path, monkeypatch):
    tc, _ = _seeded_client(tmp_path / "email", monkeypatch, proxy_hops=0)
    statuses = []
    retry_after = None
    for _ in range(10):
        resp = tc.post("/api/auth/login", json={"email": "cto@technova.example", "passcode": "wrong"})
        statuses.append(resp.status_code)
        if resp.status_code == 429:
            retry_after = resp.headers.get("retry-after")
            break
    assert 429 in statuses and len(statuses) < 10
    assert retry_after is not None and int(retry_after) >= 1

    # Rotating X-Forwarded-For with proxy_hops=0 must not bypass per-IP throttling.
    tc_ip, _ = _seeded_client(tmp_path / "ip", monkeypatch, proxy_hops=0)
    ip_statuses = []
    for i in range(10):
        resp = tc_ip.post(
            "/api/auth/login",
            json={"email": f"user{i}@technova.example", "passcode": "wrong"},
            headers={"x-forwarded-for": f"203.0.113.{i + 1}"},
        )
        ip_statuses.append(resp.status_code)
        if resp.status_code == 429:
            assert int(resp.headers["retry-after"]) >= 1
            break
    assert 429 in ip_statuses and len(ip_statuses) < 10


def test_unknown_email_login_runs_constant_time_scrypt(tmp_path, monkeypatch):
    tc, _ = _seeded_client(tmp_path, monkeypatch, proxy_hops=0)
    calls: list[str] = []
    real_verify = rbac.verify_secret

    def _spy(secret: str, stored: str) -> bool:
        calls.append(stored)
        return real_verify(secret, stored)

    monkeypatch.setattr(rbac, "verify_secret", _spy)
    r_known = tc.post("/api/auth/login", json={"email": "cto@technova.example", "passcode": "wrong"})
    r_unknown = tc.post("/api/auth/login", json={"email": "nobody@technova.example", "passcode": "wrong"})
    assert r_known.status_code == 401 and r_unknown.status_code == 401
    assert len(calls) == 2
    assert calls[1] == rbac.DUMMY_PASSCODE_HASH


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


def test_edit_employee_enforces_rbac_scope_and_role_visibility(tmp_path, monkeypatch):
    tc, db_path = _seeded_client(tmp_path, monkeypatch)

    # Seed one Backend Development employee and one Frontend Development employee.
    c = connect(db_path)
    be_emp_id = int(
        c.execute(
            "INSERT INTO employees (team_id, name, phone, consent, role, calling_window_start) "
            "VALUES (1, 'Kiran Patel', '+91-90000-0101', 1, 'Backend Engineer · Backend Development', '10:00')"
        ).lastrowid
    )
    fe_emp_id = int(
        c.execute(
            "INSERT INTO employees (team_id, name, phone, consent, role, calling_window_start) "
            "VALUES (1, 'Sneha Iyer', '+91-90000-0102', 1, 'Senior React Developer · Frontend Development', '10:00')"
        ).lastrowid
    )
    c.commit()
    c.close()

    # Create a custom team-scoped role with team:manage via POST /api/rbac/roles.
    assert tc.post("/api/auth/login", json={"email": "cto@technova.example", "passcode": "exec-cto"}).status_code == 200
    role_resp = tc.post(
        "/api/rbac/roles",
        json={
            "id": "be_team_mgr",
            "label": "Backend Team Manager",
            "group": "custom",
            "tier": 50,
            "inherits": ["team_lead"],
            "scope": "team",
            "visibleRoleIds": ["be_team_mgr", "team_lead", "team"],
            "permissions": ["team:manage"],
        },
    )
    assert role_resp.status_code == 201

    c = connect(db_path)
    c.execute(
        """INSERT INTO auth_accounts (id, name, email, title, team, role_id, passcode_hash, source)
           VALUES ('org-be-mgr', 'Ananya Verma', 'be.mgr@technova.example', 'Backend Team Manager',
                   'Backend Development', 'be_team_mgr', ?, 'policy_directory')""",
        (rbac.hash_secret("be-mgr-pass"),),
    )
    c.commit()
    c.close()

    # Log in as the team-scoped Backend Development manager.
    mgr = TestClient(create_app())
    assert mgr.post("/api/auth/login", json={"email": "be.mgr@technova.example", "passcode": "be-mgr-pass"}).status_code == 200

    # Out-of-scope Frontend employee must return 404 and leave the database unmodified.
    out_of_scope = mgr.patch(
        f"/api/employees/{fe_emp_id}",
        json={"calling_window_start": "09:30", "consent": False},
    )
    assert out_of_scope.status_code == 404
    c = connect(db_path)
    fe_row = c.execute("SELECT calling_window_start, consent FROM employees WHERE id = ?", (fe_emp_id,)).fetchone()
    assert fe_row["calling_window_start"] == "10:00"
    assert bool(fe_row["consent"]) is True
    c.close()

    # In-scope Backend employee update (including an in-scope role) succeeds with 200.
    in_scope = mgr.patch(
        f"/api/employees/{be_emp_id}",
        json={"calling_window_start": "09:30", "role": "Senior Backend Engineer · Backend Development"},
    )
    assert in_scope.status_code == 200
    assert in_scope.json()["calling_window_start"] == "09:30"
    assert in_scope.json()["role"] == "Senior Backend Engineer · Backend Development"

    # Reclassifying an in-scope employee into a hidden role tier must be rejected with 403.
    hidden_tier = mgr.patch(
        f"/api/employees/{be_emp_id}",
        json={"role": "VP of Engineering · Backend Development"},
    )
    assert hidden_tier.status_code == 403

    # Reclassifying an in-scope employee into another team must be rejected with 403.
    other_team = mgr.patch(
        f"/api/employees/{be_emp_id}",
        json={"role": "Backend Engineer · Frontend Development"},
    )
    assert other_team.status_code == 403

    # Dropping the team suffix (leaving the employee unassigned) must also be rejected with 403.
    no_team = mgr.patch(
        f"/api/employees/{be_emp_id}",
        json={"role": "Backend Engineer"},
    )
    assert no_team.status_code == 403

    c = connect(db_path)
    be_row = c.execute("SELECT role FROM employees WHERE id = ?", (be_emp_id,)).fetchone()
    assert be_row["role"] == "Senior Backend Engineer · Backend Development"
    c.close()

    # Default director (scope=all, visibleRoleIds=['*']) retains full update capability.
    director = TestClient(create_app())
    assert director.post(
        "/api/auth/login",
        json={"email": "director.platform@technova.example", "passcode": "exec-dir"},
    ).status_code == 200
    dir_patch = director.patch(
        f"/api/employees/{fe_emp_id}",
        json={"role": "VP of Engineering · Frontend Development"},
    )
    assert dir_patch.status_code == 200
    assert dir_patch.json()["role"] == "VP of Engineering · Frontend Development"


def _seed_call_visibility_env(tmp_path, monkeypatch):
    tc, db_path = _seeded_client(tmp_path, monkeypatch)
    c = connect(db_path)
    director_emp = int(
        c.execute(
            "INSERT INTO employees (team_id, name, phone, consent, role) "
            "VALUES (1, 'Kavita Desai', '+91-90000-1001', 1, 'Director of Platform Engineering · Executive Leadership')"
        ).lastrowid
    )
    be_emp = int(
        c.execute(
            "INSERT INTO employees (team_id, name, phone, consent, role) "
            "VALUES (1, 'Kiran Patel', '+91-90000-1002', 1, 'Backend Engineer · Backend Development')"
        ).lastrowid
    )
    fe_emp = int(
        c.execute(
            "INSERT INTO employees (team_id, name, phone, consent, role) "
            "VALUES (1, 'Divya Rao', '+91-90000-1003', 1, 'Frontend Developer · Frontend Development')"
        ).lastrowid
    )
    dir_call = int(
        c.execute(
            "INSERT INTO calls (employee_id, execution_id, status, transcript, source, call_date) "
            "VALUES (?, 'ex-dir-1', 'completed', 'user: DIRECTOR_CONFIDENTIAL_MARKER', 'simulated', '2026-12-18')",
            (director_emp,),
        ).lastrowid
    )
    be_call = int(
        c.execute(
            "INSERT INTO calls (employee_id, execution_id, status, transcript, source, call_date) "
            "VALUES (?, 'ex-be-1', 'completed', 'user: BACKEND_UPDATE_MARKER', 'simulated', '2026-12-18')",
            (be_emp,),
        ).lastrowid
    )
    fe_call = int(
        c.execute(
            "INSERT INTO calls (employee_id, execution_id, status, transcript, source, call_date) "
            "VALUES (?, 'ex-fe-1', 'completed', 'user: FRONTEND_UPDATE_MARKER', 'simulated', '2026-12-18')",
            (fe_emp,),
        ).lastrowid
    )
    # Custom team-scoped role with calls:read_all
    c.execute(
        """INSERT INTO roles (id, label, role_group, tier, inherits, scope, visible_role_ids, tone, permissions)
           VALUES ('be_call_reader', 'Backend Call Reader', 'custom', 50, '[]', 'team',
                   '["be_call_reader", "team_lead", "team"]', '#c8ff3e', '["calls:read_all"]')"""
    )
    c.execute(
        """INSERT INTO auth_accounts (id, name, email, title, team, role_id, passcode_hash, source)
           VALUES ('org-be-reader', 'Ananya Verma', 'be.reader@technova.example', 'Backend Call Reader',
                   'Backend Development', 'be_call_reader', ?, 'policy_directory')""",
        (rbac.hash_secret("be-reader"),),
    )
    # Custom role without calls:read_all or calls:read_own
    c.execute(
        """INSERT INTO roles (id, label, role_group, tier, inherits, scope, visible_role_ids, tone, permissions)
           VALUES ('no_call_access', 'No Call Access', 'custom', 30, '[]', 'all', '["*"]', '#9ce8ff', '["dashboard:view"]')"""
    )
    c.execute(
        """INSERT INTO auth_accounts (id, name, email, title, team, role_id, passcode_hash, source)
           VALUES ('org-no-calls', 'Nikhil Rao', 'no.calls@technova.example', 'Observer',
                   'Backend Development', 'no_call_access', ?, 'policy_directory')""",
        (rbac.hash_secret("no-calls"),),
    )
    c.commit()
    c.close()
    return tc, {
        "director_emp": director_emp,
        "be_emp": be_emp,
        "fe_emp": fe_emp,
        "dir_call": dir_call,
        "be_call": be_call,
        "fe_call": fe_call,
    }


def test_manager_cannot_list_view_or_sync_hidden_director_calls(tmp_path, monkeypatch):
    from app.services import bolna_client

    tc, ids = _seed_call_visibility_env(tmp_path, monkeypatch)
    assert tc.post("/api/auth/login", json={"email": "em.platform@technova.example", "passcode": "mgr-eng"}).status_code == 200

    res_list = tc.get("/api/calls")
    assert res_list.status_code == 200
    call_ids = {int(c["id"]) for c in res_list.json()}
    assert ids["dir_call"] not in call_ids
    assert {ids["be_call"], ids["fe_call"]} <= call_ids

    res_detail = tc.get(f"/api/calls/{ids['dir_call']}")
    assert res_detail.status_code == 403
    assert "DIRECTOR_CONFIDENTIAL_MARKER" not in res_detail.text

    # Nonexistent call ID still returns 404
    assert tc.get("/api/calls/999999").status_code == 404

    # In-scope call remains readable
    res_be = tc.get(f"/api/calls/{ids['be_call']}")
    assert res_be.status_code == 200
    assert "BACKEND_UPDATE_MARKER" in res_be.json()["transcript"]

    # Sync passes allowed_employee_ids excluding hidden director
    seen_allowed: list[set[int] | None] = []

    def _fake_sync(_conn, allowed_employee_ids=None, **_kwargs):
        seen_allowed.append(allowed_employee_ids)
        return {"synced": 0, "updated": 0, "results": [], "mode": "simulated"}

    monkeypatch.setattr(bolna_client, "sync_pending_calls", _fake_sync)
    res_sync = tc.post("/api/calls/sync")
    assert res_sync.status_code == 200
    assert len(seen_allowed) == 1
    assert seen_allowed[0] is not None
    assert ids["director_emp"] not in seen_allowed[0]
    assert {ids["be_emp"], ids["fe_emp"]} <= seen_allowed[0]


def test_team_scoped_custom_role_with_calls_read_all_only_sees_own_team_calls(tmp_path, monkeypatch):
    from app.services import bolna_client

    tc, ids = _seed_call_visibility_env(tmp_path, monkeypatch)
    assert tc.post("/api/auth/login", json={"email": "be.reader@technova.example", "passcode": "be-reader"}).status_code == 200

    res_list = tc.get("/api/calls")
    assert res_list.status_code == 200
    assert [int(c["id"]) for c in res_list.json()] == [ids["be_call"]]

    assert tc.get(f"/api/calls/{ids['be_call']}").status_code == 200
    assert tc.get(f"/api/calls/{ids['fe_call']}").status_code == 403
    assert tc.get(f"/api/calls/{ids['dir_call']}").status_code == 403

    seen_allowed: list[set[int] | None] = []

    def _fake_sync(_conn, allowed_employee_ids=None, **_kwargs):
        seen_allowed.append(allowed_employee_ids)
        return {"synced": 0, "updated": 0, "results": [], "mode": "simulated"}

    monkeypatch.setattr(bolna_client, "sync_pending_calls", _fake_sync)
    assert tc.post("/api/calls/sync").status_code == 200
    assert seen_allowed == [{ids["be_emp"]}]


@pytest.mark.parametrize(
    "email,passcode",
    [
        ("director.platform@technova.example", "exec-dir"),
        ("vp.eng@technova.example", "exec-vp"),
        ("cto@technova.example", "exec-cto"),
    ],
)
def test_executive_roles_retain_full_call_visibility(tmp_path, monkeypatch, email, passcode):
    tc, ids = _seed_call_visibility_env(tmp_path, monkeypatch)
    assert tc.post("/api/auth/login", json={"email": email, "passcode": passcode}).status_code == 200

    res_list = tc.get("/api/calls")
    assert res_list.status_code == 200
    call_ids = {int(c["id"]) for c in res_list.json()}
    assert {ids["dir_call"], ids["be_call"], ids["fe_call"]} <= call_ids

    res_dir = tc.get(f"/api/calls/{ids['dir_call']}")
    assert res_dir.status_code == 200
    assert "DIRECTOR_CONFIDENTIAL_MARKER" in res_dir.json()["transcript"]


def test_role_without_call_read_permissions_gets_403_on_call_endpoints(tmp_path, monkeypatch):
    tc, ids = _seed_call_visibility_env(tmp_path, monkeypatch)
    assert tc.post("/api/auth/login", json={"email": "no.calls@technova.example", "passcode": "no-calls"}).status_code == 200

    assert tc.get("/api/calls").status_code == 403
    assert tc.post("/api/calls/sync").status_code == 403
    assert tc.get(f"/api/calls/{ids['be_call']}").status_code == 403


def test_promise_state_enforces_rbac_scope(tmp_path, monkeypatch):
    tc, db_path = _seeded_client(tmp_path, monkeypatch)
    c = connect(db_path)
    be_lead = int(
        c.execute(
            "INSERT INTO employees (team_id, name, phone, consent, role) "
            "VALUES (1, 'Rahul Sharma', '+91-91000-0001', 1, 'Tech Lead · Backend Development')"
        ).lastrowid
    )
    be_dev = int(
        c.execute(
            "INSERT INTO employees (team_id, name, phone, consent, role) "
            "VALUES (1, 'Kiran Patel', '+91-91000-0002', 1, 'Backend Engineer · Backend Development')"
        ).lastrowid
    )
    fe_dev_1 = int(
        c.execute(
            "INSERT INTO employees (team_id, name, phone, consent, role) "
            "VALUES (1, 'Divya Rao', '+91-91000-0003', 1, 'Frontend Developer · Frontend Development')"
        ).lastrowid
    )
    fe_dev_2 = int(
        c.execute(
            "INSERT INTO employees (team_id, name, phone, consent, role) "
            "VALUES (1, 'Sneha Iyer', '+91-91000-0004', 1, 'Senior React Developer · Frontend Development')"
        ).lastrowid
    )
    fe_upd = record_update(c, fe_dev_1, "2026-12-18", ExtractedUpdate(employee_name="Divya Rao", today_plan="Ship UI"))
    be_upd = record_update(c, be_dev, "2026-12-18", ExtractedUpdate(employee_name="Kiran Patel", today_plan="Ship API"))

    fe_promise_id = int(
        c.execute(
            """INSERT INTO promises (owner_id, beneficiary_id, subject, due_date, due_time, source_update_id, quote, state, created_date)
               VALUES (?, ?, 'design tokens', '2026-12-18', '17:00', ?, 'Will share tokens', 'open', '2026-12-18')""",
            (fe_dev_1, fe_dev_2, fe_upd),
        ).lastrowid
    )
    be_promise_id = int(
        c.execute(
            """INSERT INTO promises (owner_id, beneficiary_id, subject, due_date, due_time, source_update_id, quote, state, created_date)
               VALUES (?, ?, 'payments API', '2026-12-18', '16:00', ?, 'Will share API', 'open', '2026-12-18')""",
            (be_dev, be_lead, be_upd),
        ).lastrowid
    )
    cross_team_promise_id = int(
        c.execute(
            """INSERT INTO promises (owner_id, beneficiary_id, subject, due_date, due_time, source_update_id, quote, state, created_date)
               VALUES (?, ?, 'API contract', '2026-12-18', '18:00', ?, 'Will send contract', 'open', '2026-12-18')""",
            (fe_dev_1, be_dev, fe_upd),
        ).lastrowid
    )
    c.commit()
    c.close()

    # Backend team_lead cannot update out-of-scope Frontend promise -> 404 and DB state unchanged
    assert tc.post("/api/auth/login", json={"email": "rahul.sharma@technova.example", "passcode": "lead-be"}).status_code == 200
    out_of_scope = tc.post(f"/api/promises/{fe_promise_id}/state", json={"state": "cancelled"})
    assert out_of_scope.status_code == 404
    assert out_of_scope.json()["detail"] == "promise not found"

    # Nonexistent promise returns the same 404 to prevent ID enumeration
    missing = tc.post("/api/promises/999999/state", json={"state": "cancelled"})
    assert missing.status_code == 404
    assert missing.json()["detail"] == "promise not found"

    c = connect(db_path)
    assert c.execute("SELECT state FROM promises WHERE id = ?", (fe_promise_id,)).fetchone()["state"] == "open"
    c.close()

    # In-scope Backend promise and cross-team promise (beneficiary in Backend) succeed with 200
    in_scope = tc.post(f"/api/promises/{be_promise_id}/state", json={"state": "delivered"})
    assert in_scope.status_code == 200
    assert in_scope.json() == {"id": be_promise_id, "state": "delivered"}

    cross_team = tc.post(f"/api/promises/{cross_team_promise_id}/state", json={"state": "delivered"})
    assert cross_team.status_code == 200
    assert cross_team.json() == {"id": cross_team_promise_id, "state": "delivered"}

    # Org-wide manager can update the Frontend promise with 200
    assert tc.post("/api/auth/login", json={"email": "em.platform@technova.example", "passcode": "mgr-eng"}).status_code == 200
    mgr_ok = tc.post(f"/api/promises/{fe_promise_id}/state", json={"state": "cancelled"})
    assert mgr_ok.status_code == 200
    assert mgr_ok.json() == {"id": fe_promise_id, "state": "cancelled"}
def test_from_bolna_redacts_pii_while_preserving_iso_date_and_status():
    raw = {
        "standup": {
            "yesterday_update": {"objective": "Emailed contact@example.com about sandbox setup"},
            "previous_commitment_status": {"objective": "in_progress"},
            "today_plan": {"objective": "Follow up at +1-555-010-1234 for ticket 987654321"},
            "blockers": {"objective": ["Waiting on Aditya Verma via contact@example.com and +1-555-010-1234"]},
            "dependencies": {"objective": ["Aditya Verma - credentials via +1-555-010-1234"]},
            "uncertain_dependencies": {"objective": ["Ping Priya at priya@example.com about 1234567890"]},
            "expected_date": {"objective": "2026-12-20"},
            "notes": {"objective": "Reference 987654321"},
        }
    }
    parsed = extraction.from_bolna(raw)
    assert parsed is not None
    serialized = json.dumps(parsed)
    for marker in ("contact@example.com", "priya@example.com", "+1-555-010-1234", "987654321", "1234567890"):
        assert marker not in serialized
    assert "[email]" in parsed["yesterday_update"]
    assert "[phone]" in parsed["today_plan"]
    assert "[email]" in parsed["blockers"][0] and "[phone]" in parsed["blockers"][0]
    assert "[phone]" in parsed["dependencies"][0]
    assert "[email]" in parsed["uncertain_dependencies"][0]
    assert parsed["notes"] == privacy.redact("Reference 987654321")
    assert parsed["expected_date"] == "2026-12-20"
    assert parsed["previous_commitment_status"] == "in_progress"


def test_extract_update_redacts_bolna_and_llm_paths_before_dependency_rule():
    names = ["Rahul Mehta", "Aditya Verma", "Priya Nair"]
    structured = {
        "yesterday_update": "Emailed contact@example.com",
        "today_plan": "Call +1-555-010-1234 regarding 987654321",
        "blockers": ["Waiting on Aditya Verma via contact@example.com"],
        "dependencies": [
            "Aditya Verma - credentials via +1-555-010-1234",
            "Priya Nair - slides via priya@example.com",
        ],
        "expected_date": "2026-12-22",
        "notes": "Ticket 987654321",
    }
    ext_bolna, method_bolna = extraction.extract_update("user: ok", "Rahul Mehta", names, structured=structured)
    assert method_bolna == "bolna"
    assert ext_bolna.employee_name == "Rahul Mehta"
    assert ext_bolna.expected_date == "2026-12-22"
    assert ext_bolna.dependencies == ["Aditya Verma - credentials via [phone]"]
    assert any("Priya Nair - slides via [email]" in u for u in ext_bolna.uncertain_dependencies)
    dumped_bolna = json.dumps(ext_bolna.model_dump())
    for marker in ("contact@example.com", "priya@example.com", "+1-555-010-1234", "987654321"):
        assert marker not in dumped_bolna

    llm_payload = json.dumps({
        "employee_name": "Rahul Mehta",
        "yesterday_update": "Shared logs with contact@example.com",
        "today_plan": "Follow up on +1-555-010-1234",
        "blockers": ["Blocked on Aditya Verma (contact@example.com)"],
        "dependencies": ["Aditya Verma - creds via +1-555-010-1234", "Priya Nair - deck via 987654321"],
        "expected_date": "2026-12-23",
        "notes": "Ref 987654321",
    })
    ext_llm, method_llm = extraction.extract_update(
        "user: ok", "Rahul Mehta", names, llm=lambda _t, _n: llm_payload
    )
    assert method_llm == "llm"
    assert ext_llm.employee_name == "Rahul Mehta"
    assert ext_llm.expected_date == "2026-12-23"
    assert ext_llm.dependencies == ["Aditya Verma - creds via [phone]"]
    dumped_llm = json.dumps(ext_llm.model_dump())
    for marker in ("contact@example.com", "+1-555-010-1234", "987654321"):
        assert marker not in dumped_llm


def test_webhook_redacts_extracted_data_across_updates_commitments_and_daily_brief(tmp_path, monkeypatch):
    db_path = tmp_path / "webhook_pii.db"
    secret = "wh-pii-sec"
    monkeypatch.setattr(
        config,
        "settings",
        config.Settings(
            db_path=db_path,
            mode="local",
            bolna_api_key=None,
            bolna_webhook_secret=secret,
        ),
    )
    c = connect(db_path)
    init_db(c)
    rbac.seed_rbac_defaults(c)
    rahul = int(c.execute(
        "INSERT INTO employees (team_id, name, phone, consent, role) VALUES "
        "(1, 'Rahul Mehta', '+91-XXXXX-0001', 1, 'Backend Engineer')"
    ).lastrowid)
    c.execute(
        "INSERT INTO employees (team_id, name, phone, consent, role) VALUES "
        "(1, 'Aditya Verma', '+91-XXXXX-0002', 1, 'Platform Engineer')"
    )
    c.execute(
        "INSERT INTO calls (employee_id, execution_id, status, source, call_date) "
        "VALUES (?, 'exec-pii-1', 'queued', 'live', '2026-12-18')",
        (rahul,),
    )
    c.commit()
    c.close()

    tc = TestClient(create_app())
    payload = {
        "id": "exec-pii-1",
        "status": "completed",
        "transcript": "assistant: Any blockers?\nuser: Waiting via contact@example.com or +1-555-010-1234 for 987654321.",
        "extracted_data": {
            "standup": {
                "yesterday_update": "Emailed contact@example.com about sandbox setup",
                "today_plan": "Follow up at +1-555-010-1234 for ticket 987654321",
                "blockers": ["Waiting on Aditya Verma via contact@example.com and +1-555-010-1234"],
                "dependencies": ["Aditya Verma - credentials via +1-555-010-1234"],
                "expected_date": "2026-12-20",
                "notes": "Reference 987654321",
            }
        },
    }
    resp = tc.post("/api/webhooks/bolna", json=payload, headers={"X-Standly-Webhook-Secret": secret})
    assert resp.status_code == 200
    assert resp.json() == {"result": "processed"}

    assert tc.post("/api/auth/login", json={"email": "cto@technova.example", "passcode": "exec-cto"}).status_code == 200
    updates = tc.get("/api/updates", params={"date": "2026-12-18"}).json()
    commitments_resp = tc.get("/api/commitments", params={"date": "2026-12-18"}).json()
    brief = tc.get("/api/reports/daily.md", params={"date": "2026-12-18"}).text

    assert len(updates) == 1
    assert updates[0]["extraction_method"] == "bolna"
    assert updates[0]["expected_date"] == "2026-12-20"
    assert "[email]" in updates[0]["yesterday_update"]
    assert "[phone]" in updates[0]["today_plan"]

    assert len(commitments_resp) >= 1
    assert any(cm["expected_date"] == "2026-12-20" for cm in commitments_resp)

    combined = json.dumps(updates) + json.dumps(commitments_resp) + brief
    for marker in ("contact@example.com", "+1-555-010-1234", "987654321"):
        assert marker not in combined


def test_sync_call_redacts_extracted_data_pii(conn, add_employee, monkeypatch):
    rahul = add_employee("Rahul Mehta", "+910401")
    add_employee("Aditya Verma", "+910402")
    conn.execute(
        "INSERT INTO calls (employee_id, execution_id, status, source, call_date) "
        "VALUES (?, 'live-pii-sync', 'queued', 'live', '2026-12-18')",
        (rahul,),
    )
    conn.commit()
    call_row = conn.execute("SELECT * FROM calls WHERE execution_id = 'live-pii-sync'").fetchone()

    monkeypatch.setattr(
        config,
        "settings",
        config.Settings(db_path=config.settings.db_path, mode="local", bolna_api_key="k-live", bolna_agent_id="a-1"),
    )
    monkeypatch.setattr(
        bolna_client,
        "fetch_execution",
        lambda _exec_id, **_kw: {
            "id": "live-pii-sync",
            "status": "completed",
            "transcript": "assistant: Hi\nuser: Contact contact@example.com or +1-555-010-1234.",
            "extracted_data": {
                "standup": {
                    "yesterday_update": "Reviewed with contact@example.com",
                    "today_plan": "Call +1-555-010-1234 for 987654321",
                    "blockers": ["Waiting on Aditya Verma via +1-555-010-1234"],
                    "dependencies": ["Aditya Verma - access via contact@example.com"],
                    "expected_date": "2026-12-21",
                    "notes": "Ref 987654321",
                }
            },
        },
    )

    res = bolna_client.sync_call(conn, call_row)
    assert res["processed_update"] is True
    upd = dict(conn.execute("SELECT * FROM updates WHERE call_id = ?", (call_row["id"],)).fetchone())
    cm_rows = [dict(r) for r in conn.execute("SELECT * FROM commitments WHERE employee_id = ?", (rahul,)).fetchall()]
    assert upd["extraction_method"] == "bolna"
    assert upd["expected_date"] == "2026-12-21"
    combined = json.dumps(upd) + json.dumps(cm_rows)
    for marker in ("contact@example.com", "+1-555-010-1234", "987654321"):
        assert marker not in combined
    assert "[email]" in upd["yesterday_update"] and "[phone]" in upd["today_plan"]
