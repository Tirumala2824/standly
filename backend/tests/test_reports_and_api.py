import json

from fastapi.testclient import TestClient

from app import config
from app.db import connect, init_db
from app.main import create_app
from app.schemas import ExtractedUpdate
from app.services import rbac, reports
from app.services.updates import record_update


def seed_scenario(conn, add_employee):
    rahul = add_employee("Rahul Mehta", "+910030")
    priya = add_employee("Priya Nair", "+910031")
    arjun = add_employee("Arjun Rao", "+910032")
    days = {
        "2026-12-14": [
            (rahul, ExtractedUpdate(employee_name="Rahul Mehta", today_plan="Complete authentication API.")),
            (priya, ExtractedUpdate(employee_name="Priya Nair", today_plan="Finish frontend authentication integration.")),
            (arjun, ExtractedUpdate(employee_name="Arjun Rao", blockers=["Waiting for test credentials."])),
        ],
        "2026-12-15": [
            (rahul, ExtractedUpdate(employee_name="Rahul Mehta", previous_commitment_status="not_completed",
                                    blockers=["Waiting for the frontend API requirements from Priya."],
                                    dependencies=["Priya - frontend API requirements"])),
            (priya, ExtractedUpdate(employee_name="Priya Nair", previous_commitment_status="not_completed",
                                    blockers=["Waiting for the backend API documentation from Rahul."],
                                    dependencies=["Rahul - backend API documentation"])),
            (arjun, ExtractedUpdate(employee_name="Arjun Rao", blockers=["Still waiting for test credentials."])),
        ],
        "2026-12-16": [
            (arjun, ExtractedUpdate(employee_name="Arjun Rao", blockers=["Unable to start integration testing without test credentials."])),
        ],
    }
    for date, entries in days.items():
        for emp, ext in entries:
            record_update(conn, emp, date, ext)
    conn.commit()
    return {"rahul": rahul, "priya": priya, "arjun": arjun}


def test_prd_scenario_produces_circular_dependency_and_recurring_blocker(conn, add_employee):
    seed_scenario(conn, add_employee)
    insights = reports.build_insights(conn, "2026-12-16")
    kinds = [i["kind"] for i in insights]
    assert "circular_dependency" in kinds
    assert "recurring_blocker" in kinds
    for i in insights:
        assert i["evidence"], "every insight must cite source updates"
        assert "recommended_action" in i


def test_daily_report_has_no_performance_fields(conn, add_employee):
    seed_scenario(conn, add_employee)
    report = reports.build_daily_report(conn, "2026-12-16")
    text = json.dumps(report).lower()
    for banned in ("performance", "score", "rating", "discipline", "productivity"):
        assert banned not in text
    assert report["summary"]["employees_registered"] == 3


def test_call_counts_are_scoped_to_the_report_date_and_people(conn, add_employee):
    a = add_employee("Asha Iyer", "+910060")
    b = add_employee("Bala Kumar", "+910061")

    def completed_call(emp, day, execution_id):
        cur = conn.execute("INSERT INTO calls (employee_id, execution_id, status) VALUES (?, ?, 'completed')",
                           (emp, execution_id))
        record_update(conn, emp, day, ExtractedUpdate(employee_name="x", today_plan=f"plan {execution_id}"),
                      call_id=int(cur.lastrowid))

    completed_call(a, "2026-12-15", "e1")
    completed_call(a, "2026-12-16", "e2")
    completed_call(b, "2026-12-16", "e3")
    # 20:00 UTC on the 15th is 01:30 IST on the 16th: pending *for the 16th*, not the 15th.
    conn.execute("INSERT INTO calls (employee_id, execution_id, status, created_at) "
                 "VALUES (?, 'e4', 'queued', '2026-12-15 20:00:00')", (b,))
    conn.commit()

    s15 = reports.build_daily_report(conn, "2026-12-15")["summary"]
    s16 = reports.build_daily_report(conn, "2026-12-16")["summary"]
    assert (s15["calls_completed"], s15["calls_pending"]) == (1, 0)
    assert (s16["calls_completed"], s16["calls_pending"]) == (2, 1)

    only_a = reports.build_daily_report(conn, "2026-12-16", employee_ids={a})["summary"]
    assert (only_a["calls_completed"], only_a["calls_pending"]) == (1, 0)


def test_insight_review_api(tmp_path, monkeypatch):
    monkeypatch.setattr(config, "settings", config.Settings(db_path=tmp_path / "rev.db", bolna_api_key=None))
    conn = connect(config.settings.db_path)
    init_db(conn)
    rbac.seed_rbac_defaults(conn)
    ids = []
    for name, phone in (("Rahul Mehta", "+910070"), ("Priya Nair", "+910071")):
        ids.append(int(conn.execute("INSERT INTO employees (team_id, name, phone, consent) VALUES (1, ?, ?, 1)",
                                    (name, phone)).lastrowid))
    record_update(conn, ids[0], "2026-12-16", ExtractedUpdate(
        employee_name="Rahul Mehta", blockers=["Waiting for the frontend API requirements from Priya."]))
    record_update(conn, ids[1], "2026-12-16", ExtractedUpdate(
        employee_name="Priya Nair", blockers=["Waiting for the backend API documentation from Rahul."]))
    conn.commit()
    conn.close()

    client = TestClient(create_app())

    # A contributor can read insights but cannot review them (human review is a lead decision).
    assert client.post("/api/auth/login", json={"email": "divya.rao@technova.example", "passcode": "team-fe"}).status_code == 200
    assert client.post("/api/insights/abc/review", json={"decision": "accepted", "as_of": "2026-12-16"}).status_code == 403

    assert client.post("/api/auth/login", json={"email": "cto@technova.example", "passcode": "exec-cto"}).status_code == 200
    [ins] = [i for i in client.get("/api/insights?as_of=2026-12-16").json() if i["kind"] == "circular_dependency"]
    assert ins["review"] is None

    bad = client.post(f"/api/insights/{ins['id']}/review", json={"decision": "escalate", "as_of": "2026-12-16"})
    assert bad.status_code == 422
    assert client.post("/api/insights/nope/review", json={"decision": "accepted", "as_of": "2026-12-16"}).status_code == 404

    r = client.post(f"/api/insights/{ins['id']}/review",
                    json={"decision": "dismissed", "reason": "already_resolved", "as_of": "2026-12-16"})
    assert r.status_code == 201
    assert r.json()["decision"] == "dismissed"
    [after] = [i for i in client.get("/api/insights?as_of=2026-12-16").json() if i["id"] == ins["id"]]
    assert after["review"]["decision"] == "dismissed" and after["review"]["reason"] == "already_resolved"


def test_api_smoke(tmp_path, monkeypatch):
    monkeypatch.setattr(config, "settings", config.Settings(db_path=tmp_path / "api.db", bolna_api_key=None))
    conn = connect(config.settings.db_path)
    init_db(conn)
    rbac.seed_rbac_defaults(conn)
    conn.close()

    client = TestClient(create_app())

    # Unauthenticated calls must be rejected (401)
    assert client.get("/api/employees").status_code == 401
    assert client.get("/api/reports/daily?date=2026-12-16").status_code == 401
    assert client.get("/api/voice/status").status_code == 401
    assert client.post("/api/webhooks/bolna", content=b"{}").status_code == 401

    # Sign in as C-Level executive
    login_res = client.post("/api/auth/login", json={"email": "cto@technova.example", "passcode": "exec-cto"})
    assert login_res.status_code == 200
    assert login_res.json()["user"]["roleId"] == "c_level"

    emp = client.post("/api/employees", json={"name": "Rahul Mehta", "phone": "+910040", "consent": False}).json()
    assert emp["id"] and emp["consent"] is False
    assert client.get("/api/employees").json()[0]["name"] == "Rahul Mehta"
    assert client.get("/api/reports/daily?date=2026-12-16").status_code == 200
    assert client.get("/api/voice/status").json()["mode"] == "dry_run"
    assert client.post("/api/voice/query", json={"question": "open items"}).status_code == 200
    r = client.post("/api/calls/initiate", json={"employee_id": emp["id"]})
    assert r.status_code == 409  # no consent: the call must never be placed

    # Verify audit covers all 6 baseline roles
    audit = client.get("/api/rbac/audit").json()
    assert audit["missingRoles"] == []
    assert audit["definedRoleCount"] == 6

    # Dynamic role create & delete without code changes
    created = client.post(
        "/api/rbac/roles",
        json={"id": "observer_x", "label": "Observer X", "scope": "team", "visibleRoleIds": ["team"]},
    )
    assert created.status_code == 201
    assert client.delete("/api/rbac/roles/observer_x").status_code == 200

    # Sign in as Manager — must get 403 on role creation and executive audit
    mgr_login = client.post("/api/auth/login", json={"email": "em.platform@technova.example", "passcode": "mgr-eng"})
    assert mgr_login.status_code == 200
    assert client.post("/api/rbac/roles", json={"id": "nope", "label": "Nope"}).status_code == 403
    assert client.get("/api/rbac/audit").status_code == 403
    mgr_dir = client.get("/api/auth/directory").json()
    assert len(mgr_dir["hiddenRoles"]) == 3
