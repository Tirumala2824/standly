"""Unit & API tests for Standly AI intelligence skills (preserving CLAUDE.md rules)."""
from __future__ import annotations

from fastapi.testclient import TestClient

from app.auth import INTERNAL_TOKEN_HEADER, expected_internal_token
from app.main import create_app

client = TestClient(create_app())


def _headers() -> dict[str, str]:
    return {INTERNAL_TOKEN_HEADER: expected_internal_token()}


def test_commitment_matching_per_clause_never_auto_verifies() -> None:
    resp = client.post(
        "/internal/skills/commitment-matching/execute",
        headers=_headers(),
        json={
            "input": {
                "open_commitments": [
                    {"id": 1, "description": "Finish the login page", "status": "open"},
                    {"id": 2, "description": "Integrate payment API", "status": "open"},
                ],
                "update": {
                    "employee_name": "Rahul Mehta",
                    "yesterday_update": "I finished the login page, but the payment API is still blocked on keys.",
                    "previous_commitment_status": "in_progress",
                    "blockers": ["Payment API is still blocked on keys."],
                },
            }
        },
    )
    assert resp.status_code == 200
    changed = {c["commitment_id"]: c for c in resp.json()["output"]["changed"]}
    assert changed[1]["new_status"] == "reported_done"
    assert changed[1]["reported_done"] is True
    assert changed[2]["new_status"] == "in_progress"
    assert changed[2]["reported_done"] is False


def test_dependency_detection_circular_and_ambiguous() -> None:
    resp = client.post(
        "/internal/skills/dependency-detection/execute",
        headers=_headers(),
        json={
            "input": {
                "names": {"1": "Rahul Mehta", "2": "Priya Nair", "3": "Sneha Rao", "4": "Sneha Iyer", "5": "Arjun Verma"},
                "as_of": "2026-12-18",
                "updates": [
                    {
                        "id": 10,
                        "employee_id": 1,
                        "update_date": "2026-12-18",
                        "blockers": ["Waiting on Priya Nair for frontend API requirements"],
                        "dependencies": [],
                    },
                    {
                        "id": 11,
                        "employee_id": 2,
                        "update_date": "2026-12-18",
                        "blockers": ["Blocked on Rahul Mehta for backend API documentation"],
                        "dependencies": [],
                    },
                    {
                        "id": 12,
                        "employee_id": 5,
                        "update_date": "2026-12-18",
                        "blockers": ["Waiting on Sneha for QA signoff"],
                        "dependencies": [],
                    },
                ],
            }
        },
    )
    assert resp.status_code == 200
    out = resp.json()["output"]
    kinds = {i["kind"] for i in out["insights"]}
    assert "circular_dependency" in kinds
    assert all(i["evidence"] for i in out["insights"])
    assert len(out["graph"]["edges"]) == 2
    assert all(e["mutual"] for e in out["graph"]["edges"])


def test_circular_dependency_ordering_independent_of_update_dates() -> None:
    resp = client.post(
        "/internal/skills/dependency-detection/execute",
        headers=_headers(),
        json={
            "input": {
                "as_of": "2026-12-18",
                "names": {"1": "Rahul Mehta", "2": "Priya Nair"},
                "updates": [
                    {
                        "id": 161,
                        "employee_id": 2,
                        "update_date": "2026-12-17",
                        "blockers": ["Waiting on Rahul Mehta for backend API documentation"],
                        "dependencies": [],
                    },
                    {
                        "id": 193,
                        "employee_id": 1,
                        "update_date": "2026-12-18",
                        "blockers": ["Waiting on Priya Nair for frontend API requirements"],
                        "dependencies": [],
                    },
                ],
            }
        },
    )
    assert resp.status_code == 200
    insights = resp.json()["output"]["insights"]
    circular = [i for i in insights if i["kind"] == "circular_dependency"]
    assert len(circular) == 1
    assert circular[0]["title"] == "Potential dependency conflict: Rahul Mehta and Priya Nair"
    assert circular[0]["employee_ids"] == [1, 2]


def test_blocker_clustering_across_days() -> None:
    resp = client.post(
        "/internal/skills/blocker-clustering/execute",
        headers=_headers(),
        json={
            "input": {
                "names": {"1": "Arjun Verma"},
                "updates": [
                    {"id": 1, "employee_id": 1, "update_date": "2026-12-16", "blockers": ["Waiting for test credentials"]},
                    {"id": 2, "employee_id": 1, "update_date": "2026-12-17", "blockers": ["Test credentials still pending"]},
                    {"id": 3, "employee_id": 1, "update_date": "2026-12-18", "blockers": ["Cannot start testing without test credentials"]},
                ],
            }
        },
    )
    assert resp.status_code == 200
    clusters = resp.json()["output"]["clusters"]
    assert len(clusters) == 1
    assert clusters[0]["days_reported"] == 3
    assert clusters[0]["severity"] == "high"
    assert clusters[0]["unresolved"] is True


def test_eta_broker_proposes_human_approved_relay() -> None:
    resp = client.post(
        "/internal/skills/eta-broker/execute",
        headers=_headers(),
        json={
            "input": {
                "employee_id": 1,
                "update_date": "2026-12-18",
                "roster": {"1": "Rahul Mehta", "2": "Priya Nair"},
                "updates": [
                    {
                        "id": 5,
                        "employee_id": 2,
                        "update_date": "2026-12-18",
                        "blockers": ["Waiting on Rahul Mehta for backend API documentation"],
                        "dependencies": [],
                    }
                ],
                "update": {
                    "employee_name": "Rahul Mehta",
                    "today_plan": "I will share the backend API documentation with Priya Nair by 3 PM.",
                },
            }
        },
    )
    assert resp.status_code == 200
    promises = resp.json()["output"]["promises"]
    assert len(promises) == 1
    assert promises[0]["due_time"] == "15:00"
    assert promises[0]["proposed_relay"]["requires_approval"] is True


def test_daily_brief_synthesis_and_ask_standly() -> None:
    brief = client.post(
        "/internal/skills/daily-brief-synthesis/execute",
        headers=_headers(),
        json={
            "input": {
                "date": "2026-12-18",
                "summary": {
                    "calls_completed": 5,
                    "eligible_engineers": 6,
                    "calls_pending": 1,
                    "calls_failed": 0,
                    "skipped_today": 0,
                    "commitments_incomplete": 3,
                    "awaiting_verification": 1,
                    "active_blockers": 2,
                    "new_insights": 1,
                },
                "insights": [
                    {
                        "id": "ins-1",
                        "title": "Potential dependency conflict: Rahul Mehta and Priya Nair",
                        "severity": "high",
                        "state": "open",
                        "body": "Each is waiting on the other.",
                        "recommended_action": "Coordinate a 15-minute sync.",
                        "evidence": [
                            {"update_id": 10, "employee": "Rahul Mehta", "update_date": "2026-12-18", "quote": "Waiting on Priya"}
                        ],
                    }
                ],
            }
        },
    )
    assert brief.status_code == 200
    assert "Advisory only" in brief.json()["output"]["markdown"]
    assert "update #10" in brief.json()["output"]["markdown"]

    ask = client.post(
        "/internal/skills/ask-standly/execute",
        headers=_headers(),
        json={
            "input": {
                "question": "What should I review first?",
                "date": "2026-12-18",
                "updates": [{"id": 10, "employee_name": "Rahul Mehta", "update_date": "2026-12-18"}],
                "insights": [
                    {
                        "id": "ins-1",
                        "title": "Potential dependency conflict: Rahul Mehta and Priya Nair",
                        "severity": "high",
                        "needs_review": True,
                        "recommended_action": "Coordinate a sync.",
                        "evidence": [
                            {"update_id": 10, "employee": "Rahul Mehta", "update_date": "2026-12-18", "quote": "Waiting on Priya"}
                        ],
                    }
                ],
                "commitments": [],
            }
        },
    )
    assert ask.status_code == 200
    assert ask.json()["output"]["grounded"] is True
    assert ask.json()["output"]["sources"][0]["update_id"] == 10
