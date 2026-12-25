"""Persisted insights, review lifecycle, approval queue, promises and the live-broker context."""
import json

import pytest

from app.schemas import ExtractedUpdate
from app.services import actions, bolna_client, broker, insights, reports, reviews
from app.services.updates import record_update


def ext(name, **kw):
    return ExtractedUpdate(employee_name=name, **kw)


@pytest.fixture
def pair(conn, add_employee):
    rahul = add_employee("Rahul Mehta", "+910200")
    priya = add_employee("Priya Nair", "+910201")
    record_update(conn, rahul, "2026-12-17", ext("Rahul Mehta", today_plan="Complete the authentication API.",
                                                 blockers=["I need the frontend API requirements from Priya Nair."]))
    record_update(conn, priya, "2026-12-17", ext("Priya Nair", blockers=["Waiting for the backend API documentation from Rahul Mehta."]))
    conn.commit()
    return rahul, priya


def circular(conn, day):
    return next(i for i in reports.build_insights(conn, day) if i["kind"] == "circular_dependency")


def test_insight_id_is_stable_when_new_evidence_arrives(conn, pair):
    rahul, _ = pair
    first = circular(conn, "2026-12-17")
    record_update(conn, rahul, "2026-12-18", ext("Rahul Mehta", blockers=["Still need the frontend API requirements from Priya Nair."]))
    later = circular(conn, "2026-12-18")
    assert later["id"] == first["id"]
    assert later["first_seen_date"] == "2026-12-17" and later["is_new"] is False
    row = insights.get(conn, first["id"])
    assert len(json.loads(row["evidence_ids"])) == 3  # union of every update ever cited


def test_review_history_persists_and_dismissal_reopens_on_new_evidence(conn, pair):
    rahul, _ = pair
    ins = circular(conn, "2026-12-17")
    reviews.record_review(conn, ins, "deferred", "acc", "Lead")
    reviews.record_review(conn, ins, "dismissed", "acc", "Lead", reason="already_resolved")
    again = circular(conn, "2026-12-17")
    assert again["state"] == "dismissed" and [r["decision"] for r in again["review_history"]] == ["deferred", "dismissed"]
    record_update(conn, rahul, "2026-12-18", ext("Rahul Mehta", blockers=["Still need the frontend API requirements from Priya Nair."]))
    reopened = circular(conn, "2026-12-18")
    assert reopened["state"] == "open" and reopened["new_evidence_since_review"] is True


def test_edit_keeps_state_and_stores_the_leads_interpretation(conn, pair):
    ins = circular(conn, "2026-12-17")
    reviews.record_review(conn, ins, "accepted", "acc", "Lead")
    reviews.record_review(conn, ins, "edited", "acc", "Lead", edited_summary="API contract not agreed between FE and BE.")
    again = circular(conn, "2026-12-17")
    assert again["state"] == "accepted" and again["edited_summary"].startswith("API contract")
    with pytest.raises(ValueError):
        reviews.record_review(conn, ins, "edited", "acc", "Lead")


def test_circular_dependency_proposes_a_sync_that_needs_approval(conn, pair):
    ins = circular(conn, "2026-12-17")
    [sync] = [a for a in actions.list_actions(conn) if a["insight_id"] == ins["id"]]
    assert sync["kind"] == "coordinate_sync" and sync["state"] == "proposed"
    assert "No calendar is connected" in sync["executes"]
    reports.build_insights(conn, "2026-12-17")  # idempotent: no second proposal
    assert len([a for a in actions.list_actions(conn) if a["insight_id"] == ins["id"]]) == 1
    decided = actions.decide(conn, sync["id"], "approved", "Lead")
    assert decided["state"] == "approved"
    with pytest.raises(ValueError):
        actions.decide(conn, sync["id"], "rejected", "Lead")


def test_open_ask_reaches_the_awaited_engineers_call_context_as_a_paraphrase(conn, pair):
    rahul, _ = pair
    ctx = bolna_client.build_context(conn, rahul, "2026-12-18")
    assert ctx["teammates_waiting_on_you"] == [
        {"name": "Priya Nair", "waiting_for": "backend API documentation", "since": "2026-12-17"}]
    assert "Waiting for" not in json.dumps(ctx["teammates_waiting_on_you"])  # subject only, never the quote


def test_eta_becomes_a_promise_and_a_relay_that_waits_for_approval(conn, pair):
    rahul, priya = pair
    uid = record_update(conn, rahul, "2026-12-18", ext(
        "Rahul Mehta", today_plan="I can share the backend API documentation with Priya Nair by 3 PM today."))
    [p] = broker.list_promises(conn, "2026-12-18", __import__("datetime").datetime(2026, 12, 18, 10, 30))
    assert (p["owner_name"], p["beneficiary_name"], p["subject"]) == ("Rahul Mehta", "Priya Nair", "backend API documentation")
    assert (p["due_date"], p["due_time"], p["source_update_id"], p["effective_state"]) == ("2026-12-18", "15:00", uid, "open")
    [relay] = [a for a in actions.list_actions(conn) if a["kind"] == "relay_eta"]
    assert relay["state"] == "proposed" and relay["target_employee_id"] == priya
    assert bolna_client.build_context(conn, priya, "2026-12-18")["updates_for_you"] == []   # not before approval
    actions.decide(conn, relay["id"], "approved", "Lead")
    ctx = bolna_client.build_context(conn, priya, "2026-12-18")
    assert ctx["updates_for_you"] == ["Rahul Mehta expects to share the backend API documentation with you by 15:00 on 2026-12-18."]


def test_promise_past_its_time_is_past_due_not_a_score(conn, pair):
    from datetime import datetime
    rahul, _ = pair
    record_update(conn, rahul, "2026-12-18", ext("Rahul Mehta", today_plan="I'll send the backend API documentation to Priya Nair by noon."))
    [p] = broker.list_promises(conn, "2026-12-18", datetime(2026, 12, 18, 13, 0))
    assert p["effective_state"] == "past_due"
    assert not any(k in p for k in ("score", "rating", "reliability"))


def test_approved_question_is_delivered_once_on_the_next_call(conn, add_employee, monkeypatch):
    from datetime import datetime

    from app import config
    emp = add_employee("Arjun Rao", "+910210")
    aid = actions.propose(conn, "follow_up_question", "Ask about credentials", target_employee_id=emp,
                          payload={"question": "Who has the test credentials request?"})
    actions.decide(conn, aid, "approved", "Lead")
    out = bolna_client.initiate_call(conn, emp, now=datetime(2026, 12, 18, 11, 0, tzinfo=config.IST_TZ))
    assert out["context"]["approved_follow_up_questions"] == ["Who has the test credentials request?"]
    assert actions.get(conn, aid)["state"] == "delivered"
    again = bolna_client.initiate_call(conn, emp, now=datetime(2026, 12, 18, 12, 0, tzinfo=config.IST_TZ))
    assert again["context"]["approved_follow_up_questions"] == []


def test_quality_reports_acceptance_from_labels_only(conn, pair):
    ins = circular(conn, "2026-12-17")
    assert reviews.quality(conn) == []
    reviews.record_review(conn, ins, "accepted", "acc", "Lead")
    [row] = reviews.quality(conn)
    assert row["kind"] == "circular_dependency" and row["reviewed"] == 1 and row["acceptance"] == 1.0
