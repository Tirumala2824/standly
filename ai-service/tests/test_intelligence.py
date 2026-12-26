"""Unit & API tests for Standly AI intelligence skills (preserving CLAUDE.md rules)."""
from __future__ import annotations

import pytest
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


def test_dependency_detection_computes_edges_once(monkeypatch: pytest.MonkeyPatch) -> None:
    from app.services import dependencies
    from app.skills.builtins.dependency_detection import DependencyDetectionSkill

    orig_edges = dependencies.edges
    edge_calls = 0

    def spy_edges(*args, **kwargs):
        nonlocal edge_calls
        edge_calls += 1
        return orig_edges(*args, **kwargs)

    monkeypatch.setattr(dependencies, "edges", spy_edges)

    names = {1: "Rahul Mehta", 2: "Priya Nair", 3: "Sneha Rao", 4: "Sneha Iyer", 5: "Arjun Verma"}
    updates = [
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
    ]

    out = DependencyDetectionSkill().execute(
        {
            "names": {str(k): v for k, v in names.items()},
            "as_of": "2026-12-18",
            "updates": updates,
        }
    )
    assert edge_calls == 1

    # Direct calls without precomputed_edges still compute their own edges and match skill output
    edge_calls = 0
    direct_insights = dependencies.detect(updates, names, as_of="2026-12-18")
    direct_graph = dependencies.graph(updates, names, as_of="2026-12-18")
    assert edge_calls == 2
    assert out == {"insights": direct_insights, "graph": direct_graph}


def test_eta_broker_computes_open_asks_and_edges_once(monkeypatch: pytest.MonkeyPatch) -> None:
    from app.schemas import ExtractedUpdate
    from app.services import broker, dependencies
    from app.skills.builtins.eta_broker import EtaBrokerSkill

    orig_edges = dependencies.edges
    orig_open_asks = broker.open_asks
    edge_calls = 0
    ask_calls = 0

    def spy_edges(*args, **kwargs):
        nonlocal edge_calls
        edge_calls += 1
        return orig_edges(*args, **kwargs)

    def spy_open_asks(*args, **kwargs):
        nonlocal ask_calls
        ask_calls += 1
        return orig_open_asks(*args, **kwargs)

    monkeypatch.setattr(dependencies, "edges", spy_edges)
    monkeypatch.setattr(broker, "open_asks", spy_open_asks)

    roster = {1: "Rahul Mehta", 2: "Priya Nair"}
    updates = [
        {
            "id": 5,
            "employee_id": 2,
            "update_date": "2026-12-18",
            "blockers": ["Waiting on Rahul Mehta for backend API documentation"],
            "dependencies": [],
        }
    ]
    skill = EtaBrokerSkill()

    # Case 1: With promise candidates and matching open asks
    out_with_promise = skill.execute(
        {
            "employee_id": 1,
            "update_date": "2026-12-18",
            "roster": {str(k): v for k, v in roster.items()},
            "updates": updates,
            "update": {
                "employee_name": "Rahul Mehta",
                "today_plan": "I will share the backend API documentation with Priya Nair by 3 PM.",
            },
        }
    )
    assert ask_calls == 1
    assert edge_calls == 1
    assert len(out_with_promise["promises"]) == 1
    assert len(out_with_promise["open_asks"]) == 1

    # Case 2: With promise candidates and zero open asks (precomputed_asks=[])
    edge_calls = 0
    ask_calls = 0
    out_empty_asks = skill.execute(
        {
            "employee_id": 1,
            "update_date": "2026-12-18",
            "roster": {str(k): v for k, v in roster.items()},
            "updates": [],
            "update": {
                "employee_name": "Rahul Mehta",
                "today_plan": "I will share the backend API documentation with Priya Nair by 3 PM.",
            },
        }
    )
    assert ask_calls == 1
    assert edge_calls == 1
    assert out_empty_asks["open_asks"] == []
    assert len(out_empty_asks["promises"]) == 1

    # Case 3: Without promise candidates
    edge_calls = 0
    ask_calls = 0
    out_no_promise = skill.execute(
        {
            "employee_id": 1,
            "update_date": "2026-12-18",
            "roster": {str(k): v for k, v in roster.items()},
            "updates": updates,
            "update": {
                "employee_name": "Rahul Mehta",
                "today_plan": "Working on unit tests today.",
            },
        }
    )
    assert ask_calls == 1
    assert edge_calls == 1
    assert out_no_promise["promises"] == []
    assert len(out_no_promise["open_asks"]) == 1

    # Direct call to extract_promises without precomputed_asks still computes open_asks and matches
    edge_calls = 0
    ask_calls = 0
    ext = ExtractedUpdate(
        employee_name="Rahul Mehta",
        today_plan="I will share the backend API documentation with Priya Nair by 3 PM.",
    )
    direct_promises = broker.extract_promises(1, ext, "2026-12-18", roster, updates=updates)
    assert ask_calls == 1
    assert edge_calls == 1
    assert direct_promises == out_with_promise["promises"]

