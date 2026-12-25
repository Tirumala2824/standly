"""End-to-end: the seeded PRD scenario driven through the HTTP API in demo mode (pinned clock)."""
import json
import re
from datetime import datetime

import pytest
from fastapi.testclient import TestClient

from app import config, seed
from app.config import IST_TZ
from app.db import connect
from app.main import create_app
from app.services import bolna_client, reports

DEMO_NOW = datetime(2026, 12, 18, 10, 30, tzinfo=IST_TZ)


@pytest.fixture
def demo(tmp_path, monkeypatch):
    monkeypatch.setattr(config, "settings", config.Settings(db_path=tmp_path / "demo.db", mode="demo", demo_now=DEMO_NOW,
                                                            bolna_api_key=None))
    seed.load(db_path=config.settings.db_path)
    client = TestClient(create_app())
    assert client.post("/api/auth/login", json={"email": "em.platform@technova.example", "passcode": "mgr-eng"}).status_code == 200
    ids = {r["name"]: r["id"] for r in client.get("/api/employees").json()}
    return client, ids


def by_kind(report, kind):
    return [i for i in report["insights"] if i["kind"] == kind]


def test_seed_is_synthetic_and_cannot_ring_a_real_phone():
    data = json.loads(seed.SEED_FILE.read_text(encoding="utf-8"))
    assert all(not bolna_client.is_dialable_phone(e["phone"]) for e in data["employees"])
    names = {e["name"] for e in data["employees"]}
    assert {"Rahul Mehta", "Priya Nair", "Arjun Rao"} <= names


def test_seed_is_deterministic(tmp_path):
    a, b = tmp_path / "a.db", tmp_path / "b.db"
    seed.load(db_path=a)
    seed.load(db_path=b)
    ids = [sorted(i["id"] for i in reports.compute_insights(connect(p), "2026-12-18")) for p in (a, b)]
    assert ids[0] == ids[1] and ids[0]


def test_morning_dashboard_before_the_trio_is_called(demo):
    client, ids = demo
    r = client.get("/api/reports/daily?date=2026-12-18").json()
    s = r["summary"]
    assert s["calls_completed"] == 30 and s["calls_pending"] == 0
    assert {p["employee"] for p in r["not_called_yet"]} == {"Rahul Mehta", "Priya Nair", "Arjun Rao"}
    assert s["eligible_engineers"] == 33  # Farah Khan has not consented
    [circ] = [i for i in by_kind(r, "circular_dependency") if set(i["employees"]) == {"Rahul Mehta", "Priya Nair"}]
    assert {e["employee"] for e in circ["evidence"]} == {"Rahul Mehta", "Priya Nair"} and len(circ["evidence"]) == 2
    [arjun] = [i for i in by_kind(r, "recurring_blocker") if i["employees"] == ["Arjun Rao"]]
    assert arjun["days_reported"] == 2 and arjun["severity"] == "medium"
    # Nothing is verified until a lead says so.
    commitments = client.get("/api/commitments?as_of=2026-12-18").json()
    assert not any(c["verified"] for c in commitments)


def test_no_consent_call_is_refused(demo):
    client, ids = demo
    r = client.post("/api/calls/initiate", json={"employee_id": ids["Farah Khan"]})
    assert r.status_code == 409 and "consent" in r.json()["detail"]


def test_simulated_rahul_call_runs_the_full_pipeline(demo):
    client, ids = demo
    ctx = client.get(f"/api/calls/context/{ids['Rahul Mehta']}").json()["user_data"]
    assert ctx["teammates_waiting_on_you"][0]["name"] == "Priya Nair"

    out = client.post("/api/demo/simulate-call", json={"employee_id": ids["Rahul Mehta"], "scenario_id": "rahul-broker"})
    assert out.status_code == 201, out.text
    body = out.json()
    assert [t["result"] for t in body["trace"][1:]] == ["ignored", "processed", "duplicate"]
    assert body["source"] == "simulated" and body["update"]["update_date"] == "2026-12-18"
    assert body["update"]["dependencies"] == ["Priya Nair - frontend API requirements"]
    assert body["update"]["blockers"] and not any("nothing else" in b for b in body["update"]["blockers"])

    mine = {c["description"]: c for c in client.get(f"/api/commitments?as_of=2026-12-18&employee_id={ids['Rahul Mehta']}").json()}
    assert mine["Write the login rate-limit middleware."]["status"] == "reported_done"
    assert mine["Write the login rate-limit middleware."]["verified"] is False
    assert mine["Complete the authentication API."]["status"] == "in_progress"

    [promise] = client.get("/api/promises?as_of=2026-12-18").json()
    assert (promise["owner_name"], promise["beneficiary_name"], promise["due_time"]) == ("Rahul Mehta", "Priya Nair", "15:00")
    relay = [a for a in client.get("/api/actions").json() if a["kind"] == "relay_eta"]
    assert relay and relay[0]["state"] == "proposed"

    call = client.get(f"/api/calls/{body['call_id']}").json()
    assert call["is_simulated"] and call["processing_status"] == "processed" and call["duration_seconds"] == 74
    assert [e["provider_status"] for e in call["webhook_events"]] == ["call-disconnected", "completed"]

    # Lead verification is separate from reported completion.
    cid = mine["Write the login rate-limit middleware."]["id"]
    assert client.post(f"/api/commitments/{mine['Complete the authentication API.']['id']}/verify").status_code == 409
    assert client.post(f"/api/commitments/{cid}/verify").json()["verification_method"] == "lead"
    events = [e["status"] for e in client.get(f"/api/commitments/{cid}/events").json()]
    assert events == ["open", "reported_done", "verified"]


def test_arjun_third_day_makes_the_blocker_high_severity(demo):
    client, ids = demo
    client.post("/api/demo/simulate-call", json={"employee_id": ids["Arjun Rao"], "scenario_id": "arjun-recurring"})
    r = client.get("/api/reports/daily?date=2026-12-18").json()
    [arjun] = [i for i in by_kind(r, "recurring_blocker") if i["employees"] == ["Arjun Rao"]]
    assert arjun["days_reported"] == 3 and arjun["severity"] == "high"


def test_unanswered_simulated_call_creates_no_update(demo):
    client, ids = demo
    body = client.post("/api/demo/simulate-call", json={"employee_id": ids["Arjun Rao"], "scenario_id": "arjun-no-answer"}).json()
    assert body["update"] is None
    assert client.get(f"/api/calls/{body['call_id']}").json()["status"] == "no_response"
    s = client.get("/api/reports/daily?date=2026-12-18").json()["summary"]
    assert s["calls_failed"] == 1


def test_review_flow_and_reset_restores_the_known_state(demo):
    client, ids = demo
    r = client.get("/api/reports/daily?date=2026-12-18").json()
    [circ] = [i for i in by_kind(r, "circular_dependency") if set(i["employees"]) == {"Rahul Mehta", "Priya Nair"}]
    res = client.post(f"/api/insights/{circ['id']}/review", json={"decision": "accepted", "as_of": "2026-12-18"})
    assert res.status_code == 201
    [sync] = [a for a in client.get("/api/actions").json() if a["insight_id"] == circ["id"]]
    assert client.post(f"/api/actions/{sync['id']}/decision", json={"decision": "approved"}).json()["state"] == "approved"
    assert client.post("/api/demo/reset").json()["reset"] is True
    again = client.get(f"/api/insights/{circ['id']}?as_of=2026-12-18").json()
    assert again["state"] == "open" and again["review"] is None
    assert all(a["state"] == "proposed" for a in again["actions"])


def test_daily_brief_export_cites_updates_and_has_no_phone_numbers(demo):
    client, _ = demo
    md = client.get("/api/reports/daily.md?date=2026-12-18").text
    assert "Potential dependency conflict" in md and re.search(r"update #\d+", md)
    assert "XXXXX" not in md and not re.search(r"\+\d{8,}", md)


def test_ask_standly_answers_are_grounded(demo):
    client, _ = demo
    for q, intent in (("Which blockers have continued for two days?", "recurring"),
                      ("What should the Tech Lead review first?", "review_first"),
                      ("What evidence supports this dependency alert?", "evidence"),
                      ("What is blocking authentication integration?", "blockers")):
        a = client.post("/api/voice/query", json={"question": q, "date": "2026-12-18"}).json()
        assert a["intent"] == intent and a["grounded"] and all(s["update_id"] for s in a["sources"]), (q, a)
    none = client.post("/api/voice/query", json={"question": "zebra quantum lasagna", "date": "2026-12-18"}).json()
    assert none["grounded"] is False and none["sources"] == []
