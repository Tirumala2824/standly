"""Tech Lead reviews of insights: the labelled data behind the precision flywheel (MVP plan M4)."""
import json

import pytest

from app.schemas import ExtractedUpdate
from app.services import reports, reviews
from app.services.updates import record_update


@pytest.fixture
def circular(conn, add_employee):
    rahul = add_employee("Rahul Mehta", "+910050")
    priya = add_employee("Priya Nair", "+910051")
    record_update(conn, rahul, "2026-12-15", ExtractedUpdate(
        employee_name="Rahul Mehta", blockers=["Waiting for the frontend API requirements from Priya."]))
    record_update(conn, priya, "2026-12-15", ExtractedUpdate(
        employee_name="Priya Nair", blockers=["Waiting for the backend API documentation from Rahul."]))
    conn.commit()
    [insight] = [i for i in reports.build_insights(conn, "2026-12-15") if i["kind"] == "circular_dependency"]
    return insight


def test_review_is_stored_with_an_evidence_snapshot(conn, circular):
    saved = reviews.record_review(conn, circular, "dismissed", reviewer_id="acc-1", reviewer_name="Lead",
                                  reason="not_a_dependency", note="They sorted it out in standup.")
    assert saved["decision"] == "dismissed" and saved["reason"] == "not_a_dependency"
    row = conn.execute("SELECT * FROM insight_reviews").fetchone()
    snapshot = json.loads(row["insight_snapshot"])
    assert row["insight_id"] == circular["id"] and row["kind"] == "circular_dependency"
    assert {e["update_id"] for e in snapshot["evidence"]} == {e["update_id"] for e in circular["evidence"]}


def test_latest_review_is_attached_to_insights(conn, circular):
    reviews.record_review(conn, circular, "deferred", reviewer_id="acc-1", reviewer_name="Lead")
    reviews.record_review(conn, circular, "accepted", reviewer_id="acc-2", reviewer_name="Manager")
    [again] = [i for i in reports.build_insights(conn, "2026-12-15") if i["id"] == circular["id"]]
    assert again["review"]["decision"] == "accepted"
    assert again["review"]["reviewer_name"] == "Manager"


def test_unreviewed_insight_has_no_review(conn, circular):
    assert circular["review"] is None


def test_unknown_decision_is_rejected(conn, circular):
    with pytest.raises(ValueError):
        reviews.record_review(conn, circular, "escalate_to_hr", reviewer_id="acc-1", reviewer_name="Lead")
