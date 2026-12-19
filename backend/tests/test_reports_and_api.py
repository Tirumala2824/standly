import json

from fastapi.testclient import TestClient

from app import config
from app.db import connect, init_db
from app.main import create_app
from app.schemas import ExtractedUpdate
from app.services import reports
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


def test_api_smoke(tmp_path, monkeypatch):
    monkeypatch.setattr(config, "settings", config.Settings(db_path=tmp_path / "api.db", bolna_api_key=None))
    conn = connect(config.settings.db_path)
    init_db(conn)
    conn.close()
    client = TestClient(create_app())
    emp = client.post("/api/employees", json={"name": "Rahul Mehta", "phone": "+910040", "consent": False}).json()
    assert emp["id"] and emp["consent"] is False
    assert client.get("/api/employees").json()[0]["name"] == "Rahul Mehta"
    assert client.get("/api/reports/daily?date=2026-12-16").status_code == 200
    assert client.post("/api/webhooks/bolna", content=b"{}").status_code == 401
    r = client.post("/api/calls/initiate", json={"employee_id": emp["id"]})
    assert r.status_code == 409  # no consent: the call must never be placed
