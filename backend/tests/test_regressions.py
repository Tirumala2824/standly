"""Regression suite for the failure modes that matter most (one section per regression class).

1 false blocker extraction       6 calls without consent
2 closing all commitments        7 incorrect daily reporting
3 false circular dependencies    8 leaked private transcripts
4 missing insight evidence       9 unauthorized actions
5 duplicate webhook ingestion   10 misleading demo-vs-production states
"""
import json

import pytest
from fastapi.testclient import TestClient

from app import config
from app.db import connect, init_db
from app.main import create_app
from app.schemas import ExtractedUpdate
from app.services import bolna_client, dependencies, reports, webhooks
from app.services import commitments as svc
from app.services.extraction import extract_rules
from app.services.rbac import seed_rbac_defaults
from app.services.updates import record_update

NAMES = ["Rahul Mehta", "Priya Nair", "Arjun Rao"]


def ext(name="Rahul Mehta", **kw):
    return ExtractedUpdate(employee_name=name, **kw)


# 1. False blocker extraction ---------------------------------------------------------------

@pytest.mark.parametrize("said", [
    "I need to finish the documentation today.",
    "I'm not blocked on anything.",
    "Nothing is pending from my side.",
    "I don't have any blockers.",
    "No blockers today.",
    "I can't wait to ship this.",
    "No, nothing else is pending from my side.",
])
def test_non_blocking_statements_are_not_blockers(said):
    assert extract_rules(f"user: {said}", "Rahul Mehta", NAMES).blockers == []


@pytest.mark.parametrize("said", [
    "I'm waiting for the API credentials.",
    "Not ready yet, waiting for the staging database.",
    "I need the VPN access from IT.",
    "I'm stuck on the flaky payment test.",
])
def test_real_blockers_still_detected(said):
    assert extract_rules(f"user: {said}", "Rahul Mehta", NAMES).blockers == [said]


# 2. One statement must not close unrelated commitments --------------------------------------

def _three(conn, emp):
    for day, plan in (("2026-12-10", "Finish login page."), ("2026-12-11", "Complete payment API."),
                      ("2026-12-12", "Write API documentation.")):
        record_update(conn, emp, day, ext(today_plan=plan))


def _status(conn, emp, as_of="2026-12-14"):
    return {c["description"]: c["status"] for c in svc.list_commitments(conn, as_of, emp)}


def test_finishing_the_login_page_changes_only_the_login_page(conn, add_employee):
    emp = add_employee("Rahul Mehta", "+910101")
    _three(conn, emp)
    record_update(conn, emp, "2026-12-14", ext(previous_commitment_status="completed",
                                                yesterday_update="I finished the login page."))
    assert _status(conn, emp) == {"Finish login page.": "reported_done", "Complete payment API.": "open",
                                  "Write API documentation.": "open"}


def test_compound_sentence_moves_each_commitment_on_its_own_clause(conn, add_employee):
    emp = add_employee("Rahul Mehta", "+910102")
    _three(conn, emp)
    record_update(conn, emp, "2026-12-14", ext(
        previous_commitment_status="completed",
        yesterday_update="I finished the login page, but the payment API is still blocked on the gateway keys.",
        blockers=["The payment API is still blocked on the gateway keys."]))
    s = _status(conn, emp)
    assert s["Finish login page."] == "reported_done"
    assert s["Complete payment API."] == "in_progress"          # blocked, never "done"
    assert s["Write API documentation."] == "open"


def test_clause_matching_two_commitments_equally_changes_neither(conn, add_employee):
    emp = add_employee("Rahul Mehta", "+910103")
    _three(conn, emp)
    uid = record_update(conn, emp, "2026-12-14", ext(previous_commitment_status="completed",
                                                      yesterday_update="I finished the API."))
    assert set(_status(conn, emp).values()) == {"open"}
    assert "equally" in conn.execute("SELECT notes FROM updates WHERE id = ?", (uid,)).fetchone()[0]


def test_single_commitment_not_closed_by_completion_of_other_work(conn, add_employee):
    emp = add_employee("Rahul Mehta", "+910104")
    record_update(conn, emp, "2026-12-10", ext(today_plan="Complete authentication API."))
    record_update(conn, emp, "2026-12-11", ext(previous_commitment_status="completed",
                                                yesterday_update="I finished the onboarding email templates."))
    assert _status(conn, emp, "2026-12-11")["Complete authentication API."] == "open"


def test_commitment_status_is_shown_as_it_was_on_the_requested_day(conn, add_employee):
    emp = add_employee("Rahul Mehta", "+910105")
    record_update(conn, emp, "2026-12-10", ext(today_plan="Complete authentication API."))
    record_update(conn, emp, "2026-12-11", ext(previous_commitment_status="not_completed",
                                                blockers=["Waiting for the authentication API credentials."]))
    record_update(conn, emp, "2026-12-12", ext(previous_commitment_status="completed",
                                                yesterday_update="Finished the authentication API."))
    assert _status(conn, emp, "2026-12-10")["Complete authentication API."] == "open"
    assert _status(conn, emp, "2026-12-11")["Complete authentication API."] == "in_progress"
    assert _status(conn, emp, "2026-12-12")["Complete authentication API."] == "reported_done"


# 3. False circular dependencies -------------------------------------------------------------

ORG = {1: "Rahul Mehta", 2: "Priya Nair", 3: "Priya Reddy", 4: "Sneha Iyer", 5: "Sneha Rao", 6: "Naveen Kumar"}


def u(i, emp, blockers=(), deps=(), day="2026-12-17"):
    return {"id": i, "employee_id": emp, "update_date": day, "blockers": list(blockers), "dependencies": list(deps)}


def test_full_name_links_only_that_person_when_first_names_are_shared():
    out = dependencies.detect([u(10, 6, deps=["Sneha Rao - SMTP credentials"])], ORG)
    assert [(d["kind"], d["employees"]) for d in out] == [("one_way_dependency", ["Naveen Kumar", "Sneha Rao"])]


def test_shared_first_name_alone_is_ambiguous_not_an_edge():
    out = dependencies.detect([u(10, 6, blockers=["Waiting on Sneha for the SMTP credentials."])], ORG)
    assert [d["kind"] for d in out] == ["ambiguous_dependency"]
    assert set(out[0]["candidates"]) == {"Sneha Iyer", "Sneha Rao"}
    assert dependencies.graph([u(10, 6, blockers=["Waiting on Sneha for the SMTP credentials."])], ORG, "2026-12-17")["edges"] == []


def test_ambiguous_names_never_form_a_circular_dependency():
    out = dependencies.detect([
        u(10, 1, blockers=["Waiting for the frontend API requirements from Priya."]),
        u(11, 2, blockers=["Waiting for the backend API documentation from Rahul Mehta."]),
    ], ORG)
    assert "circular_dependency" not in [d["kind"] for d in out]


def test_mutual_full_name_reference_is_circular_and_cites_both_updates():
    out = dependencies.detect([
        u(10, 1, blockers=["Waiting for the frontend API requirements from Priya Nair."]),
        u(11, 2, blockers=["Waiting for the backend API documentation from Rahul Mehta."]),
    ], ORG)
    [circ] = [d for d in out if d["kind"] == "circular_dependency"]
    assert {e["update_id"] for e in circ["evidence"]} == {10, 11}
    assert "frontend API requirements" in circ["body"] and "backend API documentation" in circ["body"]


def test_alias_from_a_lead_correction_resolves_the_ambiguity():
    aliases = [("Sneha", 5, 6)]  # when Naveen says "Sneha" he means Sneha Rao
    out = dependencies.detect([u(10, 6, blockers=["Waiting on Sneha for the SMTP credentials."])], ORG, aliases=aliases)
    assert [(d["kind"], d["employees"][1]) for d in out] == [("one_way_dependency", "Sneha Rao")]


# 4. Missing insight evidence ----------------------------------------------------------------

def test_every_insight_cites_existing_updates(conn, add_employee):
    a, b = add_employee("Rahul Mehta", "+910110"), add_employee("Priya Nair", "+910111")
    record_update(conn, a, "2026-12-17", ext(blockers=["Waiting for requirements from Priya Nair."]))
    record_update(conn, b, "2026-12-17", ext("Priya Nair", blockers=["Waiting for docs from Rahul Mehta."]))
    for ins in reports.build_insights(conn, "2026-12-17"):
        assert ins["evidence"]
        for e in ins["evidence"]:
            assert conn.execute("SELECT 1 FROM updates WHERE id = ?", (e["update_id"],)).fetchone()


# 5. Duplicate webhook ingestion -------------------------------------------------------------

def test_disconnected_then_completed_processes_once_and_redelivery_is_duplicate(conn, add_employee):
    emp = add_employee("Rahul Mehta", "+910120")
    conn.execute("INSERT INTO calls (employee_id, execution_id, status, call_date) VALUES (?, 'ex-5', 'queued', '2026-12-18')", (emp,))
    conn.commit()
    secret = "s"

    def send(payload):
        body = json.dumps(payload).encode()
        return webhooks.ingest_event(conn, body, webhooks.sign(secret, body), secret)

    assert send({"id": "ex-5", "status": "call-disconnected"}) == "ignored"
    done = {"id": "ex-5", "status": "completed", "transcript": "assistant: Hi\nuser: I finished the API docs."}
    assert send(done) == "processed"          # not swallowed as a duplicate of call-disconnected
    assert send(done) == "duplicate"
    assert conn.execute("SELECT COUNT(*) FROM updates").fetchone()[0] == 1
    assert conn.execute("SELECT update_date FROM updates").fetchone()[0] == "2026-12-18"  # the call's day


# 6. Calls without consent -------------------------------------------------------------------

def test_no_consent_and_skip_today_block_calls(conn, add_employee):
    from datetime import datetime
    now = datetime(2026, 12, 18, 11, 0, tzinfo=config.IST_TZ)
    no = add_employee("Farah Khan", "+910130", consent=False)
    with pytest.raises(bolna_client.CallNotAllowed, match="consent"):
        bolna_client.initiate_call(conn, no, now=now)
    skip = add_employee("Rahul Mehta", "+910131")
    conn.execute("UPDATE employees SET skip_date = '2026-12-18' WHERE id = ?", (skip,))
    with pytest.raises(bolna_client.CallNotAllowed, match="skip"):
        bolna_client.initiate_call(conn, skip, now=now)
    assert conn.execute("SELECT COUNT(*) FROM calls").fetchone()[0] == 0


def test_calling_window_uses_the_engineers_timezone(conn, add_employee):
    from datetime import datetime
    emp = add_employee("Asha Iyer", "+910132")
    conn.execute("UPDATE employees SET timezone = 'Europe/London' WHERE id = ?", (emp,))
    conn.commit()
    with pytest.raises(bolna_client.CallNotAllowed, match="Europe/London"):  # 11:00 IST is 05:30 in London
        bolna_client.initiate_call(conn, emp, now=datetime(2026, 12, 18, 11, 0, tzinfo=config.IST_TZ))


# 7. Incorrect daily reporting ---------------------------------------------------------------

def test_report_counts_are_scoped_to_day_team_and_consent(conn, add_employee):
    be = add_employee("Asha Iyer", "+910140", role="Backend Developer · Backend Development")
    fe = add_employee("Bala Kumar", "+910141", role="Frontend Developer · Frontend Development")
    nc = add_employee("Chitra Das", "+910142", consent=False, role="QA Engineer · QA & Testing")
    sk = add_employee("Dev Patel", "+910143", role="QA Engineer · QA & Testing")
    conn.execute("UPDATE employees SET skip_date = '2026-12-18' WHERE id = ?", (sk,))

    def call(emp, day, status, ex):
        cur = conn.execute("INSERT INTO calls (employee_id, execution_id, status, call_date) VALUES (?, ?, ?, ?)",
                           (emp, ex, status, day))
        return int(cur.lastrowid)

    record_update(conn, be, "2026-12-17", ext("Asha Iyer", blockers=["Waiting for the staging DB."]),
                  call_id=call(be, "2026-12-17", "completed", "h1"))           # yesterday: must not count today
    record_update(conn, be, "2026-12-18", ext("Asha Iyer", today_plan="Ship the export job."),
                  call_id=call(be, "2026-12-18", "completed", "t1"))
    call(fe, "2026-12-18", "no_answer", "t2")
    conn.commit()

    s = reports.build_daily_report(conn, "2026-12-18")["summary"]
    assert s["employees_registered"] == 4
    assert s["eligible_engineers"] == 2          # Chitra has no consent, Dev skips today
    assert s["skipped_today"] == 1
    assert (s["calls_completed"], s["calls_pending"], s["calls_failed"]) == (1, 0, 1)
    assert s["not_called_yet"] == 0
    assert s["blockers_reported_today"] == 0     # yesterday's blocker is history, not today

    backend = reports.build_daily_report(conn, "2026-12-18", team="Backend Development")["summary"]
    assert (backend["employees_registered"], backend["calls_completed"], backend["calls_failed"]) == (1, 1, 0)


# 8 / 9 / 10. API-level: transcripts, unauthorized actions, demo-vs-production labels ---------

@pytest.fixture
def api(tmp_path, monkeypatch):
    monkeypatch.setattr(config, "settings", config.Settings(db_path=tmp_path / "api.db", mode="local", bolna_api_key=None))
    c = connect(config.settings.db_path)
    init_db(c)
    seed_rbac_defaults(c)
    ids = {}
    for name, role in (("Divya Rao", "Frontend Developer · Frontend Development"),
                       ("Sneha Iyer", "Senior React Developer · Frontend Development"),
                       ("Rahul Mehta", "Backend Developer · Backend Development")):
        ids[name] = int(c.execute("INSERT INTO employees (team_id, name, phone, consent, role) VALUES (1, ?, '+91-XXXXX-0001', 1, ?)",
                                  (name, role)).lastrowid)
    c.execute("INSERT INTO calls (employee_id, execution_id, status, transcript, source, call_date) "
              "VALUES (?, 'ex-sneha', 'completed', 'user: private words', 'simulated', '2026-12-18')", (ids["Sneha Iyer"],))
    c.commit()
    c.close()
    return TestClient(create_app()), ids


def login(client, email, passcode):
    assert client.post("/api/auth/login", json={"email": email, "passcode": passcode}).status_code == 200


def test_engineer_cannot_read_a_teammates_transcript_and_views_are_audited(api):
    client, ids = api
    login(client, "divya.rao@technova.example", "team-fe")
    call_id = 1
    assert client.get(f"/api/calls/{call_id}").status_code == 403
    login(client, "em.platform@technova.example", "mgr-eng")
    assert client.get(f"/api/calls/{call_id}").json()["transcript"] == "user: private words"
    c = connect(config.settings.db_path)
    assert c.execute("SELECT actor FROM audit_log WHERE action = 'transcript_viewed'").fetchone()[0] == "Vikramaditya Bose"


def test_contributor_cannot_review_approve_verify_or_reset(api):
    client, _ = api
    login(client, "divya.rao@technova.example", "team-fe")
    assert client.post("/api/insights/x/review", json={"decision": "accepted", "as_of": "2026-12-18"}).status_code == 403
    assert client.post("/api/actions/1/decision", json={"decision": "approved"}).status_code == 403
    assert client.post("/api/commitments/1/verify").status_code == 403
    assert client.post("/api/demo/reset").status_code == 403


def test_demo_endpoints_and_account_listing_do_not_exist_outside_demo_mode(api):
    client, ids = api
    assert client.get("/api/auth/accounts").status_code == 404
    login(client, "em.platform@technova.example", "mgr-eng")
    assert client.post("/api/demo/simulate-call", json={"employee_id": ids["Rahul Mehta"], "scenario_id": "rahul-broker"}).status_code == 404
    assert client.post("/api/demo/reset").status_code == 404
    calls = client.get("/api/calls").json()
    assert calls[0]["source"] == "simulated" and calls[0]["is_simulated"] is True
    status = client.get("/api/voice/status").json()
    assert status["mode"] == "dry_run" and status["app_mode"] == "local"


def test_demo_mode_never_contacts_bolna_even_with_a_key(tmp_path, monkeypatch, conn, add_employee):
    monkeypatch.setattr(config, "settings", config.Settings(db_path=tmp_path / "d.db", mode="demo", bolna_api_key="k-test",
                                                            bolna_agent_id="a"))
    assert config.settings.bolna_live is False
    from datetime import datetime
    emp = add_employee("Rahul Mehta", "+919999999999")
    out = bolna_client.initiate_call(conn, emp, now=datetime(2026, 12, 18, 11, 0, tzinfo=config.IST_TZ))
    assert (out["status"], out["source"]) == ("dry_run", "simulated")
    assert bolna_client.fetch_execution("abc") is None


def test_same_day_time_sets_the_expected_date():
    e = extract_rules("user: I can share the API docs with Priya Nair by 3 PM today.", "Rahul Mehta", NAMES, today="2026-12-18")
    assert e.expected_date == "2026-12-18"
    e = extract_rules("user: I'll send the test data by tomorrow.", "Rahul Mehta", NAMES, today="2026-12-18")
    assert e.expected_date == "2026-12-19"


# 11. Input validation, foreign key checks, and global exception handlers --------------------

@pytest.mark.parametrize("path", [
    "/api/updates?date=not-a-date",
    "/api/updates?date=",
    "/api/commitments?as_of=not-a-date",
    "/api/insights?as_of=2026-02-30",
    "/api/insights/some-id?as_of=not-a-date",
    "/api/promises?as_of=not-a-date",
    "/api/dependencies/graph?as_of=not-a-date",
    "/api/timeline?date=not-a-date",
    "/api/reports/daily?date=not-a-date",
    "/api/reports/daily?date=",
    "/api/reports/daily.md?date=not-a-date",
])
def test_malformed_date_query_params_return_422(api, path):
    client, _ = api
    login(client, "em.platform@technova.example", "mgr-eng")
    res = client.get(path)
    assert res.status_code == 422


def test_valid_and_omitted_date_query_params_succeed(api):
    client, _ = api
    login(client, "em.platform@technova.example", "mgr-eng")
    assert client.get("/api/reports/daily").status_code == 200
    assert client.get("/api/reports/daily?date=2026-12-18").status_code == 200
    assert client.get("/api/reports/daily.md?date=2026-12-18").status_code == 200
    assert client.get("/api/dependencies/graph?as_of=2026-12-18").status_code == 200
    assert client.get("/api/timeline?date=2026-12-18").status_code == 200


def test_voice_query_validates_date_and_normalizes_empty_string(api):
    client, _ = api
    login(client, "em.platform@technova.example", "mgr-eng")
    bad = client.post("/api/voice/query", json={"question": "what changed since yesterday?", "date": "not-a-date"})
    assert bad.status_code == 422
    empty = client.post("/api/voice/query", json={"question": "what changed since yesterday?", "date": ""})
    assert empty.status_code == 200
    ok = client.post("/api/voice/query", json={"question": "what changed since yesterday?", "date": "2026-12-18"})
    assert ok.status_code == 200


def test_employee_patch_enforces_name_and_phone_lengths(api):
    client, ids = api
    login(client, "cto@technova.example", "exec-cto")
    emp_id = ids["Rahul Mehta"]
    assert client.patch(f"/api/employees/{emp_id}", json={"name": ""}).status_code == 422
    assert client.patch(f"/api/employees/{emp_id}", json={"phone": ""}).status_code == 422
    assert client.patch(f"/api/employees/{emp_id}", json={"phone": "123"}).status_code == 422
    assert client.patch(f"/api/employees/{emp_id}", json={"name": "a" * 121}).status_code == 422
    assert client.patch(f"/api/employees/{emp_id}", json={"phone": "1" * 21}).status_code == 422
    # Partial patch omitting name and phone still succeeds
    ok = client.patch(f"/api/employees/{emp_id}", json={"role": "Senior Backend Developer · Backend Development"})
    assert ok.status_code == 200
    assert ok.json()["role"] == "Senior Backend Developer · Backend Development"


def test_foreign_keys_validated_before_insert_for_employees_and_aliases(api):
    client, ids = api
    login(client, "cto@technova.example", "exec-cto")

    bad_team = client.post("/api/employees", json={"name": "New Hire", "phone": "+9199999999", "team_id": 99999})
    assert bad_team.status_code == 422
    assert bad_team.json()["detail"] == "team not found"

    bad_speaker = client.post("/api/aliases", json={
        "alias": "Sneha",
        "employee_id": ids["Sneha Iyer"],
        "speaker_id": 99999,
    })
    assert bad_speaker.status_code == 404
    assert bad_speaker.json()["detail"] == "speaker not found"

    global_alias = client.post("/api/aliases", json={
        "alias": "Sneha",
        "employee_id": ids["Sneha Iyer"],
        "speaker_id": None,
    })
    assert global_alias.status_code == 201
    assert global_alias.json()["speaker_id"] is None

    scoped_alias = client.post("/api/aliases", json={
        "alias": "Sneha",
        "employee_id": ids["Sneha Iyer"],
        "speaker_id": ids["Rahul Mehta"],
    })
    assert scoped_alias.status_code == 201
    assert scoped_alias.json()["speaker_id"] == ids["Rahul Mehta"]


def test_global_exception_handlers_return_json_and_omit_raw_error_details(caplog):
    import logging
    import sqlite3

    app = create_app()

    @app.get("/_test/integrity")
    def _boom_integrity():
        raise sqlite3.IntegrityError("UNIQUE constraint failed: secret transcript text")

    @app.get("/_test/operational")
    def _boom_operational():
        raise sqlite3.OperationalError("database is locked: secret transcript text")

    @app.get("/_test/runtime")
    def _boom_runtime():
        raise RuntimeError("unexpected crash: secret transcript text")

    client = TestClient(app, raise_server_exceptions=False)
    with caplog.at_level(logging.WARNING, logger="standly"):
        r409 = client.get("/_test/integrity")
        r503 = client.get("/_test/operational")
        r500 = client.get("/_test/runtime")

    assert r409.status_code == 409
    assert r409.json() == {"detail": "conflict with existing data"}
    assert r503.status_code == 503
    assert r503.json() == {"detail": "database temporarily unavailable"}
    assert r500.status_code == 500
    assert r500.json() == {"detail": "internal server error"}

    log_text = "\n".join(r.getMessage() for r in caplog.records)
    assert "IntegrityError" in log_text and "/_test/integrity" in log_text
    assert "OperationalError" in log_text and "/_test/operational" in log_text
    assert "RuntimeError" in log_text and "/_test/runtime" in log_text
    assert "secret transcript text" not in log_text

