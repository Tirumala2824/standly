"""RBAC scope guards and role-graph validation tests across data, employees, and rbac routes."""
from __future__ import annotations

import json

import pytest
from fastapi.testclient import TestClient

from app import config
from app.db import connect, init_db
from app.main import create_app
from app.schemas import ExtractedUpdate
from app.services import actions as action_svc
from app.services import bolna_client, broker, rbac, reports, reviews
from app.services.updates import record_update


@pytest.fixture
def rbac_env(tmp_path, monkeypatch):
    """Multi-team environment with Backend and Frontend employees, promises, reviews, and corrections."""
    db_path = tmp_path / "rbac_scope.db"
    monkeypatch.setattr(config, "settings", config.Settings(db_path=db_path, mode="local", bolna_api_key=None))
    conn = connect(db_path)
    init_db(conn)
    rbac.seed_rbac_defaults(conn)

    # Employee 1: Backend Tech Lead (matches DEFAULT_ACCOUNTS org-lead-01)
    be_lead = int(
        conn.execute(
            "INSERT INTO employees (team_id, name, phone, consent, role) "
            "VALUES (1, 'Rahul Sharma', '+91-90000-0001', 1, 'Tech Lead · Backend Development')"
        ).lastrowid
    )
    # Employee 2: Frontend Developer (matches DEFAULT_ACCOUNTS org-team-01)
    fe_dev = int(
        conn.execute(
            "INSERT INTO employees (team_id, name, phone, consent, role) "
            "VALUES (1, 'Divya Rao', '+91-90000-0002', 1, 'Frontend Developer · Frontend Development')"
        ).lastrowid
    )
    # Employee 3: Backend Engineer
    be_dev = int(
        conn.execute(
            "INSERT INTO employees (team_id, name, phone, consent, role) "
            "VALUES (1, 'Kiran Patel', '+91-90000-0003', 1, 'Backend Engineer · Backend Development')"
        ).lastrowid
    )
    # Employee 4: Frontend Engineer
    fe_dev_2 = int(
        conn.execute(
            "INSERT INTO employees (team_id, name, phone, consent, role) "
            "VALUES (1, 'Sneha Iyer', '+91-90000-0004', 1, 'Senior React Developer · Frontend Development')"
        ).lastrowid
    )

    # Updates for both teams
    be_upd = record_update(
        conn,
        be_dev,
        "2026-12-18",
        ExtractedUpdate(employee_name="Kiran Patel", today_plan="Finish payments API.", blockers=["Waiting on DB index"]),
    )
    fe_upd = record_update(
        conn,
        fe_dev,
        "2026-12-18",
        ExtractedUpdate(employee_name="Divya Rao", today_plan="Finish checkout UI.", blockers=["Waiting on design tokens"]),
    )

    # Promise 1: Frontend-only promise (Divya -> Sneha)
    fe_promise_id = int(
        conn.execute(
            """INSERT INTO promises (owner_id, beneficiary_id, subject, due_date, due_time, source_update_id, quote, state, created_date)
               VALUES (?, ?, 'design tokens', '2026-12-18', '17:00', ?, 'I will send design tokens by 5 PM', 'open', '2026-12-18')""",
            (fe_dev, fe_dev_2, fe_upd),
        ).lastrowid
    )
    # Promise 2: Backend-only promise (Kiran -> Rahul)
    be_promise_id = int(
        conn.execute(
            """INSERT INTO promises (owner_id, beneficiary_id, subject, due_date, due_time, source_update_id, quote, state, created_date)
               VALUES (?, ?, 'payments schema', '2026-12-18', '16:00', ?, 'I will share payments schema by 4 PM', 'open', '2026-12-18')""",
            (be_dev, be_lead, be_upd),
        ).lastrowid
    )

    # Insight reviews: one Frontend-only, one Backend-only
    reviews.record_review(
        conn,
        {
            "id": "ins-fe-1",
            "kind": "recurring_blocker",
            "title": "FE blocker",
            "body": "Divya blocked on design tokens",
            "status": "open",
            "severity": "high",
            "employees": ["Divya Rao"],
            "evidence": [{"update_id": fe_upd, "employee": "Divya Rao", "update_date": "2026-12-18", "quote": "Waiting on design tokens"}],
        },
        "accepted",
        reviewer_id="org-mgr-01",
        reviewer_name="Vikramaditya Bose",
    )
    reviews.record_review(
        conn,
        {
            "id": "ins-be-1",
            "kind": "delayed_commitment",
            "title": "BE delay",
            "body": "Kiran delayed on payments API",
            "status": "open",
            "severity": "medium",
            "employees": ["Kiran Patel"],
            "evidence": [{"update_id": be_upd, "employee": "Kiran Patel", "update_date": "2026-12-18", "quote": "Waiting on DB index"}],
        },
        "dismissed",
        reviewer_id="org-lead-01",
        reviewer_name="Rahul Sharma",
        reason="already_resolved",
    )

    # Corrections: one on Frontend update (field='blockers'), one on Backend update (field='today_plan')
    conn.execute(
        "INSERT INTO corrections (update_id, field, old_value, new_value, corrected_by) VALUES (?, 'blockers', '[\"x\"]', '[]', 'Divya Rao')",
        (fe_upd,),
    )
    conn.execute(
        "INSERT INTO corrections (update_id, field, old_value, new_value, corrected_by) VALUES (?, 'today_plan', 'old', 'new', 'Rahul Sharma')",
        (be_upd,),
    )

    # Custom team-scoped role with team:manage + account in Backend Development
    conn.execute(
        """INSERT INTO roles (id, label, role_group, tier, inherits, scope, visible_role_ids, tone, permissions)
           VALUES ('be_team_mgr', 'Backend Team Manager', 'custom', 50, '["team_lead"]', 'team',
                   '["be_team_mgr", "team_lead", "team"]', '#c8ff3e', '["team:manage"]')"""
    )
    conn.execute(
        """INSERT INTO auth_accounts (id, name, email, title, team, role_id, passcode_hash, source)
           VALUES ('org-be-mgr', 'Ananya Verma', 'be.mgr@technova.example', 'Backend Team Manager',
                   'Backend Development', 'be_team_mgr', ?, 'policy_directory')""",
        (rbac.hash_secret("be-mgr-pass"),),
    )

    conn.commit()
    conn.close()

    client = TestClient(create_app())
    return {
        "client": client,
        "db_path": db_path,
        "be_lead": be_lead,
        "fe_dev": fe_dev,
        "be_dev": be_dev,
        "fe_dev_2": fe_dev_2,
        "fe_promise_id": fe_promise_id,
        "be_promise_id": be_promise_id,
    }


def _login(client: TestClient, email: str, passcode: str) -> None:
    res = client.post("/api/auth/login", json={"email": email, "passcode": passcode})
    assert res.status_code == 200, res.text


def test_promise_state_enforces_scope_and_masks_out_of_scope_with_404(rbac_env):
    client = rbac_env["client"]
    fe_pid = rbac_env["fe_promise_id"]
    be_pid = rbac_env["be_promise_id"]

    # Backend team_lead cannot cancel a Frontend promise
    _login(client, "rahul.sharma@technova.example", "lead-be")
    res = client.post(f"/api/promises/{fe_pid}/state", json={"state": "cancelled"})
    assert res.status_code == 404

    conn = connect(rbac_env["db_path"])
    assert conn.execute("SELECT state FROM promises WHERE id = ?", (fe_pid,)).fetchone()["state"] == "open"

    # Service-level guard also enforces allowed_employee_ids
    assert broker.set_promise_state(conn, fe_pid, "cancelled", "Rahul Sharma", allowed_employee_ids={rbac_env["be_lead"], rbac_env["be_dev"]}) is False
    assert conn.execute("SELECT state FROM promises WHERE id = ?", (fe_pid,)).fetchone()["state"] == "open"
    conn.close()

    # In-scope Backend promise succeeds for Backend team_lead
    ok = client.post(f"/api/promises/{be_pid}/state", json={"state": "delivered"})
    assert ok.status_code == 200
    assert ok.json() == {"id": be_pid, "state": "delivered"}

    # Manager (scope=all) can update Frontend promise
    _login(client, "em.platform@technova.example", "mgr-eng")
    mgr_ok = client.post(f"/api/promises/{fe_pid}/state", json={"state": "delivered"})
    assert mgr_ok.status_code == 200
    assert mgr_ok.json() == {"id": fe_pid, "state": "delivered"}


def test_quality_endpoint_scopes_reviews_and_corrections_to_visible_employees(rbac_env):
    client = rbac_env["client"]

    # Backend team_lead sees only Backend review kinds and Backend corrections (zero Frontend counts)
    _login(client, "rahul.sharma@technova.example", "lead-be")
    res = client.get("/api/quality")
    assert res.status_code == 200
    body = res.json()
    assert [row["kind"] for row in body["by_kind"]] == ["delayed_commitment"]
    assert body["by_kind"][0]["reviewed"] == 1
    assert body["by_kind"][0]["dismissed"] == 1
    assert body["corrections"] == [{"field": "today_plan", "n": 1}]

    # Manager (scope=all) sees both Backend and Frontend review kinds and corrections
    _login(client, "em.platform@technova.example", "mgr-eng")
    mgr_res = client.get("/api/quality")
    assert mgr_res.status_code == 200
    mgr_body = mgr_res.json()
    assert sorted(row["kind"] for row in mgr_body["by_kind"]) == ["delayed_commitment", "recurring_blocker"]
    assert {row["field"]: row["n"] for row in mgr_body["corrections"]} == {"blockers": 1, "today_plan": 1}

    # Unit check: empty allowed_names returns empty list
    conn = connect(rbac_env["db_path"])
    assert reviews.quality(conn, allowed_names=set()) == []
    conn.close()


def test_add_alias_validates_speaker_id_scope_and_existence(rbac_env):
    client = rbac_env["client"]

    # Manager (scope=all) can create a speaker-specific alias for a Frontend speaker
    _login(client, "em.platform@technova.example", "mgr-eng")
    mgr_fe_alias = client.post(
        "/api/aliases",
        json={"alias": "SnehaFE", "employee_id": rbac_env["fe_dev_2"], "speaker_id": rbac_env["fe_dev"]},
    )
    assert mgr_fe_alias.status_code == 201
    assert mgr_fe_alias.json() == {
        "alias": "SnehaFE",
        "employee_id": rbac_env["fe_dev_2"],
        "speaker_id": rbac_env["fe_dev"],
    }

    # Manager (scope=all) can also create a global alias (speaker_id=None)
    mgr_global = client.post(
        "/api/aliases",
        json={"alias": "KiranGlobal", "employee_id": rbac_env["be_dev"], "speaker_id": None},
    )
    assert mgr_global.status_code == 201
    assert mgr_global.json() == {"alias": "KiranGlobal", "employee_id": rbac_env["be_dev"], "speaker_id": None}

    _login(client, "rahul.sharma@technova.example", "lead-be")

    # Out-of-scope speaker_id (Frontend employee) -> 404
    out_of_scope_speaker = client.post(
        "/api/aliases",
        json={"alias": "KP", "employee_id": rbac_env["be_dev"], "speaker_id": rbac_env["fe_dev"]},
    )
    assert out_of_scope_speaker.status_code == 404

    # Cannot overwrite manager's existing alias for an out-of-scope speaker -> 404 and DB unchanged
    overwrite_attempt = client.post(
        "/api/aliases",
        json={"alias": "SnehaFE", "employee_id": rbac_env["be_dev"], "speaker_id": rbac_env["fe_dev"]},
    )
    assert overwrite_attempt.status_code == 404

    # Nonexistent speaker_id -> 404 (not unhandled 500 IntegrityError)
    missing_speaker = client.post(
        "/api/aliases",
        json={"alias": "KP", "employee_id": rbac_env["be_dev"], "speaker_id": 999999},
    )
    assert missing_speaker.status_code == 404

    # Out-of-scope target employee_id -> 404
    out_of_scope_emp = client.post(
        "/api/aliases",
        json={"alias": "DR", "employee_id": rbac_env["fe_dev"], "speaker_id": rbac_env["be_lead"]},
    )
    assert out_of_scope_emp.status_code == 404

    # Global alias (speaker_id=None) is forbidden for team-scoped roles -> 403
    global_alias = client.post(
        "/api/aliases",
        json={"alias": "Kiran", "employee_id": rbac_env["be_dev"], "speaker_id": None},
    )
    assert global_alias.status_code == 403

    # Whitespace-only alias is rejected -> 422
    blank_alias = client.post(
        "/api/aliases",
        json={"alias": "   ", "employee_id": rbac_env["be_dev"], "speaker_id": rbac_env["be_lead"]},
    )
    assert blank_alias.status_code == 422

    # In-scope employee_id and in-scope speaker_id -> 201
    in_scope = client.post(
        "/api/aliases",
        json={"alias": "KP", "employee_id": rbac_env["be_dev"], "speaker_id": rbac_env["be_lead"]},
    )
    assert in_scope.status_code == 201
    assert in_scope.json() == {"alias": "KP", "employee_id": rbac_env["be_dev"], "speaker_id": rbac_env["be_lead"]}

    # Verify DB state: manager's out-of-scope alias intact, rejected team_lead aliases absent
    conn = connect(rbac_env["db_path"])
    try:
        fe_row = conn.execute(
            "SELECT employee_id FROM person_aliases WHERE alias = 'SnehaFE' AND speaker_id = ?",
            (rbac_env["fe_dev"],),
        ).fetchone()
        assert fe_row is not None and int(fe_row["employee_id"]) == rbac_env["fe_dev_2"]
        assert conn.execute("SELECT 1 FROM person_aliases WHERE alias = 'Kiran'").fetchone() is None
    finally:
        conn.close()


def test_patch_employee_enforces_scope_for_team_scoped_managers(rbac_env):
    client = rbac_env["client"]
    fe_id = rbac_env["fe_dev"]
    be_id = rbac_env["be_dev"]

    _login(client, "be.mgr@technova.example", "be-mgr-pass")

    # Sanity check: GET calls for Frontend employee is 404
    assert client.get(f"/api/employees/{fe_id}/calls").status_code == 404

    # PATCH on Frontend employee must also return 404 and leave row unchanged
    res = client.patch(f"/api/employees/{fe_id}", json={"phone": "+91-99999-9999", "consent": False})
    assert res.status_code == 404

    conn = connect(rbac_env["db_path"])
    fe_row = conn.execute("SELECT phone, consent FROM employees WHERE id = ?", (fe_id,)).fetchone()
    assert fe_row["phone"] == "+91-90000-0002"
    assert bool(fe_row["consent"]) is True
    conn.close()

    # PATCH on in-scope Backend employee succeeds
    ok = client.patch(f"/api/employees/{be_id}", json={"phone": "+91-90000-7777", "consent": False})
    assert ok.status_code == 200
    assert ok.json()["phone"] == "+91-90000-7777"
    assert ok.json()["consent"] is False


def test_role_creation_and_deletion_validate_role_graph(rbac_env):
    client = rbac_env["client"]
    _login(client, "cto@technova.example", "exec-cto")

    # Unknown permission -> 400
    bad_perm = client.post(
        "/api/rbac/roles",
        json={"id": "bad_perm_role", "label": "Bad Perm", "permissions": ["fake:perm"]},
    )
    assert bad_perm.status_code == 400

    # Unknown inherits -> 400
    bad_inherits = client.post(
        "/api/rbac/roles",
        json={"id": "bad_parent_role", "label": "Bad Parent", "inherits": ["nonexistent_parent"]},
    )
    assert bad_inherits.status_code == 400

    # Unknown visibleRoleIds -> 400
    bad_vis = client.post(
        "/api/rbac/roles",
        json={"id": "bad_vis_role", "label": "Bad Vis", "visibleRoleIds": ["ghost_role"]},
    )
    assert bad_vis.status_code == 400

    # Self-inheritance cycle -> 400
    self_cycle = client.post(
        "/api/rbac/roles",
        json={"id": "self_cycle", "label": "Self Cycle", "inherits": ["self_cycle"]},
    )
    assert self_cycle.status_code == 400

    # Valid wildcard and self-reference visibleRoleIds -> 201
    wildcard_role = client.post(
        "/api/rbac/roles",
        json={"id": "parent_custom", "label": "Parent Custom", "visibleRoleIds": ["*", "parent_custom"], "permissions": ["dashboard:view"]},
    )
    assert wildcard_role.status_code == 201

    child_role = client.post(
        "/api/rbac/roles",
        json={"id": "child_custom", "label": "Child Custom", "inherits": ["parent_custom"], "visibleRoleIds": ["child_custom", "team"]},
    )
    assert child_role.status_code == 201

    # Deleting parent_custom while child_custom inherits it -> 409
    assert client.delete("/api/rbac/roles/parent_custom").status_code == 409

    # Deleting fallback "team" role -> 409
    assert client.delete("/api/rbac/roles/team").status_code == 409

    # Role referenced only by visibleRoleIds of another role -> 409
    vis_target = client.post("/api/rbac/roles", json={"id": "vis_target", "label": "Vis Target"})
    assert vis_target.status_code == 201
    vis_holder = client.post(
        "/api/rbac/roles",
        json={"id": "vis_holder", "label": "Vis Holder", "visibleRoleIds": ["vis_target"]},
    )
    assert vis_holder.status_code == 201
    assert client.delete("/api/rbac/roles/vis_target").status_code == 409

    # Role referenced by role_rules -> 409
    rule_role = client.post("/api/rbac/roles", json={"id": "rule_role", "label": "Rule Role"})
    assert rule_role.status_code == 201
    conn = connect(rbac_env["db_path"])
    conn.execute("INSERT INTO role_rules (role_id, match_terms, priority) VALUES ('rule_role', '[\"staff\"]', 99)")
    conn.commit()
    conn.close()
    assert client.delete("/api/rbac/roles/rule_role").status_code == 409

    # Unreferenced roles can be deleted in dependency order (even when self-referenced in visibleRoleIds)
    assert client.delete("/api/rbac/roles/vis_holder").status_code == 200
    assert client.delete("/api/rbac/roles/vis_target").status_code == 200
    assert client.delete("/api/rbac/roles/child_custom").status_code == 200
    assert client.delete("/api/rbac/roles/parent_custom").status_code == 200


def test_validate_role_creation_rejects_multi_hop_inheritance_cycle(conn):
    rbac.seed_rbac_defaults(conn)
    # Seed a corrupted two-node cycle target in existing roles to verify cycle traversal
    conn.execute(
        """INSERT INTO roles (id, label, role_group, tier, inherits, scope, visible_role_ids, tone, permissions)
           VALUES ('cycle_a', 'Cycle A', 'custom', 50, '["cycle_b"]', 'team', '["cycle_a"]', '#c8ff3e', '["dashboard:view"]')"""
    )
    conn.execute(
        """INSERT INTO roles (id, label, role_group, tier, inherits, scope, visible_role_ids, tone, permissions)
           VALUES ('cycle_b', 'Cycle B', 'custom', 50, '["cycle_a"]', 'team', '["cycle_b"]', '#c8ff3e', '["dashboard:view"]')"""
    )
    conn.commit()
    with pytest.raises(Exception) as exc_info:
        rbac.validate_role_creation(conn, "cycle_c", ["cycle_a"], ["cycle_c"], ["dashboard:view"])
    assert getattr(exc_info.value, "status_code", None) == 400


def test_cross_team_insight_clarification_targets_only_in_scope_employee(rbac_env):
    client = rbac_env["client"]
    fe_dev = rbac_env["fe_dev"]
    be_dev = rbac_env["be_dev"]

    conn = connect(rbac_env["db_path"])
    # Cross-team one-way dependency: Frontend Divya waits on Backend Kiran -> employee_ids = [fe_dev, be_dev]
    record_update(
        conn,
        fe_dev,
        "2026-12-19",
        ExtractedUpdate(
            employee_name="Divya Rao",
            today_plan="Wire checkout flow.",
            blockers=["Waiting on Kiran Patel for payments API contract"],
        ),
    )
    # Single-team recurring blocker for Backend Kiran across two days -> employee_ids = [be_dev]
    record_update(
        conn,
        be_dev,
        "2026-12-19",
        ExtractedUpdate(
            employee_name="Kiran Patel",
            today_plan="Finish payments API.",
            blockers=["Waiting on DB index"],
        ),
    )
    conn.commit()
    conn.close()

    _login(client, "rahul.sharma@technova.example", "lead-be")
    insights_res = client.get("/api/insights", params={"as_of": "2026-12-19"})
    assert insights_res.status_code == 200
    cross_team = next(i for i in insights_res.json() if i["kind"] == "one_way_dependency")
    assert cross_team["employee_ids"] == [fe_dev, be_dev]

    marker = "MARKER_CROSS_TEAM_FOLLOWUP_863"
    review_res = client.post(
        f"/api/insights/{cross_team['id']}/review",
        json={"decision": "clarification_requested", "note": marker, "as_of": "2026-12-19"},
    )
    assert review_res.status_code == 201

    conn = connect(rbac_env["db_path"])
    fe_ctx = bolna_client.build_context(conn, fe_dev, "2026-12-19")
    be_ctx = bolna_client.build_context(conn, be_dev, "2026-12-19")
    assert marker not in fe_ctx["approved_follow_up_questions"]
    assert marker in be_ctx["approved_follow_up_questions"]
    conn.close()

    # Single-team Backend insight still auto-approves follow-up for employee_ids[0]
    single_team = next(i for i in insights_res.json() if i["kind"] == "recurring_blocker")
    assert single_team["employee_ids"] == [be_dev]
    single_marker = "SINGLE_TEAM_FOLLOWUP_OK"
    single_res = client.post(
        f"/api/insights/{single_team['id']}/review",
        json={"decision": "clarification_requested", "note": single_marker, "as_of": "2026-12-19"},
    )
    assert single_res.status_code == 201

    conn = connect(rbac_env["db_path"])
    assert single_marker in bolna_client.build_context(conn, be_dev, "2026-12-19")["approved_follow_up_questions"]
    conn.close()


def test_clarification_requested_returns_403_when_no_in_scope_target_exists(rbac_env, monkeypatch):
    client = rbac_env["client"]
    fe_dev = rbac_env["fe_dev"]

    fake_insight = {
        "id": "ins-no-target",
        "subject_key": "fake:no-target",
        "kind": "one_way_dependency",
        "title": "Synthetic cross-team insight without in-scope ID",
        "body": "Body",
        "status": "uncertain",
        "severity": "low",
        "employees": ["Divya Rao", "Kiran Patel"],
        "employee_ids": [fe_dev],
        "evidence": [{"update_id": 1, "employee": "Divya Rao", "update_date": "2026-12-18", "quote": "Blocked"}],
        "recommended_action": "Check",
    }
    monkeypatch.setattr(reports, "sync_insights", lambda conn, as_of: [fake_insight])

    _login(client, "rahul.sharma@technova.example", "lead-be")
    res = client.post(
        "/api/insights/ins-no-target/review",
        json={"decision": "clarification_requested", "note": "SHOULD_NOT_BE_INJECTED", "as_of": "2026-12-18"},
    )
    assert res.status_code == 403

    conn = connect(rbac_env["db_path"])
    fe_ctx = bolna_client.build_context(conn, fe_dev, "2026-12-18")
    assert "SHOULD_NOT_BE_INJECTED" not in fe_ctx["approved_follow_up_questions"]
    assert conn.execute("SELECT COUNT(*) FROM insight_reviews WHERE insight_id = 'ins-no-target'").fetchone()[0] == 0
    conn.close()


def test_actions_and_insight_detail_enforce_target_employee_scope(rbac_env):
    client = rbac_env["client"]
    fe_dev = rbac_env["fe_dev"]
    be_dev = rbac_env["be_dev"]

    conn = connect(rbac_env["db_path"])
    # Cross-team circular dependency between Frontend Divya and Backend Kiran
    record_update(
        conn,
        fe_dev,
        "2026-12-19",
        ExtractedUpdate(
            employee_name="Divya Rao",
            today_plan="Checkout UI.",
            blockers=["Waiting on Kiran Patel for payments API"],
        ),
    )
    record_update(
        conn,
        be_dev,
        "2026-12-19",
        ExtractedUpdate(
            employee_name="Kiran Patel",
            today_plan="Payments API.",
            blockers=["Waiting on Divya Rao for checkout payload"],
        ),
    )
    synced = reports.sync_insights(conn, "2026-12-19")
    circular = next(i for i in synced if i["kind"] == "circular_dependency")
    insight_id = circular["id"]

    # Sync created a coordinate_sync action (target_employee_id=None) for this insight
    sync_action = next(
        a for a in action_svc.list_actions(conn)
        if a["insight_id"] == insight_id and a["kind"] == "coordinate_sync"
    )
    assert sync_action["target_employee_id"] is None

    # Propose one follow_up_question targeting out-of-scope Frontend engineer and one targeting in-scope Backend engineer
    fe_action_id = action_svc.propose(
        conn,
        "follow_up_question",
        "Ask Divya about checkout payload",
        insight_id=insight_id,
        target_employee_id=fe_dev,
        payload={"question": "What is the checkout payload?"},
        created_date="2026-12-19",
    )
    be_action_id = action_svc.propose(
        conn,
        "follow_up_question",
        "Ask Kiran about payments API",
        insight_id=insight_id,
        target_employee_id=be_dev,
        payload={"question": "When is payments API ready?"},
        created_date="2026-12-19",
    )
    conn.commit()
    conn.close()

    # Backend team_lead sees coordinate_sync and Backend-targeted action, never Frontend-targeted action
    _login(client, "rahul.sharma@technova.example", "lead-be")
    actions_res = client.get("/api/actions")
    assert actions_res.status_code == 200
    lead_action_ids = {a["id"] for a in actions_res.json()}
    assert sync_action["id"] in lead_action_ids
    assert be_action_id in lead_action_ids
    assert fe_action_id not in lead_action_ids

    detail_res = client.get(f"/api/insights/{insight_id}", params={"as_of": "2026-12-19"})
    assert detail_res.status_code == 200
    detail_action_ids = {a["id"] for a in detail_res.json()["actions"]}
    assert sync_action["id"] in detail_action_ids
    assert be_action_id in detail_action_ids
    assert fe_action_id not in detail_action_ids

    # Deciding out-of-scope Frontend-targeted action returns 404 and leaves it proposed
    deny_res = client.post(f"/api/actions/{fe_action_id}/decision", json={"decision": "approved"})
    assert deny_res.status_code == 404
    conn = connect(rbac_env["db_path"])
    assert action_svc.get(conn, fe_action_id)["state"] == "proposed"
    conn.close()

    # Deciding untargeted coordinate_sync and in-scope Backend-targeted action succeeds for Backend team_lead
    sync_ok = client.post(f"/api/actions/{sync_action['id']}/decision", json={"decision": "approved"})
    assert sync_ok.status_code == 200
    assert sync_ok.json()["state"] == "approved"

    be_ok = client.post(f"/api/actions/{be_action_id}/decision", json={"decision": "approved"})
    assert be_ok.status_code == 200
    assert be_ok.json()["state"] == "approved"

    # Manager (scope=all) can see and approve the Frontend-targeted action
    _login(client, "em.platform@technova.example", "mgr-eng")
    mgr_detail = client.get(f"/api/insights/{insight_id}", params={"as_of": "2026-12-19"})
    assert mgr_detail.status_code == 200
    assert fe_action_id in {a["id"] for a in mgr_detail.json()["actions"]}

    mgr_ok = client.post(f"/api/actions/{fe_action_id}/decision", json={"decision": "approved"})
    assert mgr_ok.status_code == 200
    assert mgr_ok.json()["state"] == "approved"


def test_require_any_permission_rejects_empty_permissions():
    with pytest.raises(ValueError, match="at least one permission"):
        rbac.require_any_permission()


def test_restricted_custom_role_denied_on_all_14_read_routes(rbac_env):
    client = rbac_env["client"]
    be_dev = rbac_env["be_dev"]
    as_of_date = "2026-12-18"

    # Fetch an existing update and commitment created by record_update so parameterized routes target real in-scope records
    conn = connect(rbac_env["db_path"])
    update_id = int(conn.execute("SELECT id FROM updates WHERE employee_id = ? LIMIT 1", (be_dev,)).fetchone()["id"])
    commitment_id = int(conn.execute("SELECT id FROM commitments WHERE employee_id = ? LIMIT 1", (be_dev,)).fetchone()["id"])
    conn.close()

    # Create restricted custom role with only audit:read via the RBAC API
    _login(client, "cto@technova.example", "exec-cto")
    role_payload = {
        "id": "restricted_auditor",
        "label": "Restricted Auditor",
        "group": "custom",
        "tier": 30,
        "inherits": [],
        "scope": "team",
        "visibleRoleIds": ["team"],
        "tone": "#cccccc",
        "permissions": ["audit:read"],
    }
    create_res = client.post("/api/rbac/roles", json=role_payload)
    assert create_res.status_code == 201, create_res.text

    # Seed an account assigned to restricted_auditor in Backend Development (so be_dev is in directory scope)
    conn = connect(rbac_env["db_path"])
    conn.execute(
        """INSERT INTO auth_accounts (id, name, email, title, team, role_id, passcode_hash, source)
           VALUES ('org-auditor-1', 'Rohan Auditor', 'auditor@technova.example', 'Compliance Auditor',
                   'Backend Development', 'restricted_auditor', ?, 'policy_directory')""",
        (rbac.hash_secret("audit-pass"),),
    )
    conn.commit()
    conn.close()

    _login(client, "auditor@technova.example", "audit-pass")

    # Sanity check: the one granted permission (audit:read) still works
    assert client.get("/api/rbac/audit").status_code == 200

    # All 14 read endpoints across employees.py and data.py must return 403 Forbidden
    guarded_paths = [
        "/api/employees",
        f"/api/employees/{be_dev}/calls",
        "/api/updates",
        f"/api/updates/{update_id}/corrections",
        f"/api/commitments?as_of={as_of_date}",
        f"/api/commitments/{commitment_id}/events",
        f"/api/insights?as_of={as_of_date}",
        f"/api/insights/ins-be-1?as_of={as_of_date}",
        "/api/actions",
        f"/api/promises?as_of={as_of_date}",
        f"/api/dependencies/graph?as_of={as_of_date}",
        f"/api/timeline?date={as_of_date}",
        f"/api/reports/daily?date={as_of_date}",
        f"/api/reports/daily.md?date={as_of_date}",
    ]
    for path in guarded_paths:
        res = client.get(path)
        assert res.status_code == 403, f"Expected 403 for {path}, got {res.status_code}: {res.text}"


def test_granular_read_permissions_and_default_team_role(rbac_env):
    client = rbac_env["client"]
    be_dev = rbac_env["be_dev"]
    fe_dev = rbac_env["fe_dev"]
    as_of_date = "2026-12-18"

    _login(client, "cto@technova.example", "exec-cto")

    # Role with only dashboard:view
    assert client.post(
        "/api/rbac/roles",
        json={
            "id": "dash_only",
            "label": "Dashboard Only",
            "group": "custom",
            "tier": 30,
            "inherits": [],
            "scope": "team",
            "visibleRoleIds": ["team"],
            "tone": "#cccccc",
            "permissions": ["dashboard:view"],
        },
    ).status_code == 201

    # Role with only brief:read
    assert client.post(
        "/api/rbac/roles",
        json={
            "id": "brief_only",
            "label": "Brief Only",
            "group": "custom",
            "tier": 30,
            "inherits": [],
            "scope": "team",
            "visibleRoleIds": ["team"],
            "tone": "#cccccc",
            "permissions": ["brief:read"],
        },
    ).status_code == 201

    conn = connect(rbac_env["db_path"])
    conn.execute(
        """INSERT INTO auth_accounts (id, name, email, title, team, role_id, passcode_hash, source)
           VALUES ('org-dash-1', 'Dash Viewer', 'dash@technova.example', 'Observer',
                   'Backend Development', 'dash_only', ?, 'policy_directory')""",
        (rbac.hash_secret("dash-pass"),),
    )
    conn.execute(
        """INSERT INTO auth_accounts (id, name, email, title, team, role_id, passcode_hash, source)
           VALUES ('org-brief-1', 'Brief Reader', 'brief@technova.example', 'Reader',
                   'Backend Development', 'brief_only', ?, 'policy_directory')""",
        (rbac.hash_secret("brief-pass"),),
    )
    conn.commit()
    conn.close()

    # Dashboard-only role can read dashboard endpoints and /api/reports/daily, but not brief.md, insights, or employees
    _login(client, "dash@technova.example", "dash-pass")
    for allowed_path in [
        "/api/updates",
        f"/api/commitments?as_of={as_of_date}",
        "/api/actions",
        f"/api/promises?as_of={as_of_date}",
        f"/api/dependencies/graph?as_of={as_of_date}",
        f"/api/timeline?date={as_of_date}",
        f"/api/reports/daily?date={as_of_date}",
    ]:
        assert client.get(allowed_path).status_code == 200, f"Expected 200 for {allowed_path}"
    for denied_path in [
        f"/api/reports/daily.md?date={as_of_date}",
        f"/api/insights?as_of={as_of_date}",
        f"/api/insights/ins-be-1?as_of={as_of_date}",
        "/api/employees",
        f"/api/employees/{be_dev}/calls",
    ]:
        assert client.get(denied_path).status_code == 403, f"Expected 403 for {denied_path}"

    # Brief-only role can read /api/reports/daily and /api/reports/daily.md, but not /api/updates or /api/insights
    _login(client, "brief@technova.example", "brief-pass")
    assert client.get(f"/api/reports/daily?date={as_of_date}").status_code == 200
    assert client.get(f"/api/reports/daily.md?date={as_of_date}").status_code == 200
    assert client.get("/api/updates").status_code == 403
    assert client.get(f"/api/insights?as_of={as_of_date}").status_code == 403

    # Default team role remains self-only: denied /api/employees, allowed /api/me, /api/me/export, and own calls/dashboard/insights/brief
    _login(client, "divya.rao@technova.example", "team-fe")
    assert client.get("/api/employees").status_code == 403
    assert client.get("/api/me").status_code == 200
    assert client.get("/api/me/export").status_code == 200
    assert client.get(f"/api/employees/{fe_dev}/calls").status_code == 200
    assert client.get("/api/updates").status_code == 200
    assert client.get(f"/api/insights?as_of={as_of_date}").status_code == 200
    assert client.get(f"/api/reports/daily?date={as_of_date}").status_code == 200
    assert client.get(f"/api/reports/daily.md?date={as_of_date}").status_code == 200

    # Default team_lead (has team:read_own) can read /api/employees (scoped to own team)
    _login(client, "rahul.sharma@technova.example", "lead-be")
    emp_res = client.get("/api/employees")
    assert emp_res.status_code == 200
    assert {e["name"] for e in emp_res.json()} == {"Rahul Sharma", "Kiran Patel"}
