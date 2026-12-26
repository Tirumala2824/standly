"""Read and review endpoints for the Tech Lead dashboard. Thin: validate, scope by RBAC, call services."""
from __future__ import annotations

import json
import sqlite3
from datetime import date as Date
from datetime import timedelta
from typing import Any

from fastapi import APIRouter, Depends, HTTPException
from fastapi.responses import PlainTextResponse

from ..config import now_ist, today_ist
from ..db import get_conn
from ..schemas import (
    ActionDecisionIn,
    AliasIn,
    CommitmentStatusIn,
    InsightReviewIn,
    PromiseStateIn,
    UpdateCorrectionIn,
)
from ..services import actions as action_svc
from ..services import broker, people, privacy, rbac, reports, reviews
from ..services import commitments as commit_svc
from ..services import dependencies as dep_svc

router = APIRouter(prefix="/api", tags=["data"])
LEAD = "commitments:verify"  # the "lead decisions" permission: review, approve, verify, correct
_SQLITE_IN_CHUNK_SIZE = 500


def _load_insight_employees(conn: sqlite3.Connection, insight_ids: list[str]) -> dict[str, list[str]]:
    unique_ids = list(dict.fromkeys(insight_ids))
    if not unique_ids:
        return {}
    out: dict[str, list[str]] = {}
    for start in range(0, len(unique_ids), _SQLITE_IN_CHUNK_SIZE):
        chunk = unique_ids[start : start + _SQLITE_IN_CHUNK_SIZE]
        placeholders = ",".join("?" for _ in chunk)
        rows = conn.execute(
            f"SELECT id, employees FROM insights WHERE id IN ({placeholders})",
            chunk,
        ).fetchall()
        for r in rows:
            out[str(r["id"])] = json.loads(r["employees"])
    return out


def _decode(row: sqlite3.Row) -> dict[str, Any]:
    d = dict(row)
    for key in ("blockers", "dependencies", "uncertain_dependencies"):
        if key in d:
            d[key] = json.loads(d[key])
    return d


def _sync_insight_days(conn: sqlite3.Connection, *dates: str | None) -> None:
    days = {d for d in dates if d}
    latest = conn.execute("SELECT MAX(update_date) FROM updates").fetchone()[0]
    if latest:
        days.add(latest)
    for day in sorted(days):
        reports.sync_insights(conn, day)


def _action_visible(conn: sqlite3.Connection, action: dict[str, Any], scope: dict[str, Any]) -> bool:
    """Enforce target employee scope and, when linked to an insight, insight existence and visibility."""
    target_id = action.get("target_employee_id")
    insight_id = action.get("insight_id")
    if target_id is None and not insight_id:
        return False
    if target_id is not None and int(target_id) not in scope["allowedBackendIds"]:
        return False
    if insight_id:
        row = conn.execute("SELECT employees FROM insights WHERE id = ?", (insight_id,)).fetchone()
        return row is not None and rbac.is_insight_visible(json.loads(row["employees"]), scope["allowedNames"])
    return True


@router.get("/meta/summary")
def meta_summary(
    user: dict = Depends(rbac.require_session),
    conn: sqlite3.Connection = Depends(get_conn),
) -> dict:
    directory = rbac.build_directory(conn, user)
    return reports.meta_summary(
        conn,
        allowed_employee_ids=directory["allowedBackendIds"],
        visible_people_count=len(directory["visibleUsers"]),
        can_read_all_calls=rbac.has_permission(user, "calls:read_all"),
        can_read_own_calls=rbac.has_permission(user, "calls:read_own"),
    )


@router.get("/updates")
def updates(
    employee_id: int | None = None,
    date: Date | None = None,
    user: dict = Depends(rbac.require_permission("dashboard:view")),
    scope: dict = Depends(rbac.require_scope),
    conn: sqlite3.Connection = Depends(get_conn),
) -> list[dict]:
    allowed_ids = scope["allowedBackendIds"]
    sql = (
        "SELECT u.*, e.name AS employee_name, c.source AS call_source FROM updates u "
        "JOIN employees e ON e.id = u.employee_id LEFT JOIN calls c ON c.id = u.call_id WHERE 1=1"
    )
    params: list = []
    if employee_id is not None:
        if employee_id not in allowed_ids:
            raise HTTPException(403, f'Forbidden: role "{user["role"]["label"]}" cannot read updates for employee {employee_id}')
        sql += " AND u.employee_id = ?"
        params.append(employee_id)
    if date is not None:
        sql += " AND u.update_date = ?"
        params.append(date.isoformat())
    sql += " ORDER BY u.update_date DESC, u.id DESC"
    return [_decode(r) for r in conn.execute(sql, params).fetchall() if int(r["employee_id"]) in allowed_ids]


@router.patch("/updates/{update_id}")
def correct_update(
    update_id: int,
    body: UpdateCorrectionIn,
    user: dict = Depends(rbac.require_session),
    scope: dict = Depends(rbac.require_scope),
    conn: sqlite3.Connection = Depends(get_conn),
) -> dict:
    """Human correction of extracted fields. Leads may correct anyone in scope; engineers their own."""
    row = conn.execute("SELECT u.*, e.name AS employee_name FROM updates u JOIN employees e ON e.id = u.employee_id "
                       "WHERE u.id = ?", (update_id,)).fetchone()
    if row is None:
        raise HTTPException(404, "update not found")
    own = row["employee_name"].lower() == user["name"].lower()
    if not own and not (rbac.has_permission(user, LEAD) and int(row["employee_id"]) in scope["allowedBackendIds"]):
        raise HTTPException(403, "Only the engineer or a Tech Lead in scope can correct this update")
    changes = body.model_dump(exclude_none=True, exclude={"note"})
    if not changes:
        raise HTTPException(422, "nothing to correct")
    for field, value in changes.items():
        stored = json.dumps(value) if isinstance(value, list) else value
        conn.execute(
            "INSERT INTO corrections (update_id, field, old_value, new_value, corrected_by) VALUES (?, ?, ?, ?, ?)",
            (update_id, field, row[field], stored, user["name"]),
        )
        conn.execute(f"UPDATE updates SET {field} = ?, corrected = 1 WHERE id = ?", (stored, update_id))
    _sync_insight_days(conn, row["update_date"])
    privacy.audit(conn, user["name"], "update_corrected", "update", update_id, body.note)
    conn.commit()
    return _decode(conn.execute("SELECT * FROM updates WHERE id = ?", (update_id,)).fetchone())


@router.get("/updates/{update_id}/corrections")
def update_corrections(
    update_id: int,
    user: dict = Depends(rbac.require_permission("dashboard:view")),
    scope: dict = Depends(rbac.require_scope),
    conn: sqlite3.Connection = Depends(get_conn),
) -> list[dict]:
    row = conn.execute("SELECT employee_id FROM updates WHERE id = ?", (update_id,)).fetchone()
    if row is None or int(row["employee_id"]) not in scope["allowedBackendIds"]:
        raise HTTPException(404, "update not found")
    return [dict(r) for r in conn.execute("SELECT * FROM corrections WHERE update_id = ? ORDER BY id", (update_id,))]


@router.get("/commitments")
def commitments(
    as_of: Date | None = None,
    employee_id: int | None = None,
    include_events: bool = False,
    user: dict = Depends(rbac.require_permission("dashboard:view")),
    scope: dict = Depends(rbac.require_scope),
    conn: sqlite3.Connection = Depends(get_conn),
) -> list[dict]:
    allowed_ids = scope["allowedBackendIds"]
    if employee_id is not None and employee_id not in allowed_ids:
        raise HTTPException(403, f'Forbidden: role "{user["role"]["label"]}" cannot view commitments for employee {employee_id}')
    day = as_of.isoformat() if as_of is not None else today_ist()
    rows = [c for c in commit_svc.list_commitments(conn, day, employee_id)
            if int(c["employee_id"]) in allowed_ids]
    if include_events:
        events_by_id = commit_svc.events_for_commitments(conn, [int(c["id"]) for c in rows])
        for c in rows:
            c["events"] = events_by_id.get(int(c["id"]), [])
    return rows


@router.get("/commitments/{commitment_id}/events")
def commitment_events(
    commitment_id: int,
    user: dict = Depends(rbac.require_permission("dashboard:view")),
    scope: dict = Depends(rbac.require_scope),
    conn: sqlite3.Connection = Depends(get_conn),
) -> list[dict]:
    rbac.require_commitment_in_scope(conn, user, commitment_id, scope=scope)
    return commit_svc.events(conn, commitment_id)


@router.post("/commitments/{commitment_id}/verify")
def verify_commitment(
    commitment_id: int,
    user: dict = Depends(rbac.require_permission(LEAD)),
    scope: dict = Depends(rbac.require_scope),
    conn: sqlite3.Connection = Depends(get_conn),
) -> dict:
    """Lead verification. Reported completion is never verified by a voice model or by itself."""
    rbac.require_commitment_in_scope(conn, user, commitment_id, scope=scope)
    try:
        commit_svc.verify(conn, commitment_id, note=f"verified by {user['name']}", verified_by=user["name"],
                          event_date=today_ist(), commit=False)
    except ValueError as exc:
        raise HTTPException(409, str(exc)) from exc
    privacy.audit(conn, user["name"], "commitment_verified", "commitment", commitment_id)
    conn.commit()
    return {"id": commitment_id, "verified": True, "verification_method": "lead", "verified_by": user["name"]}


@router.post("/commitments/{commitment_id}/status")
def correct_commitment(
    commitment_id: int,
    body: CommitmentStatusIn,
    user: dict = Depends(rbac.require_permission(LEAD)),
    scope: dict = Depends(rbac.require_scope),
    conn: sqlite3.Connection = Depends(get_conn),
) -> dict:
    """Fix a wrong commitment match. Stored as a labelled correction."""
    rbac.require_commitment_in_scope(conn, user, commitment_id, scope=scope)
    commit_svc.correct_status(conn, commitment_id, body.status, user["name"], body.note, today_ist(), commit=False)
    _sync_insight_days(conn, today_ist())
    conn.commit()
    return {"id": commitment_id, "status": body.status}


@router.get("/insights")
def insights(
    as_of: Date | None = None,
    user: dict = Depends(rbac.require_permission("insights:read")),
    scope: dict = Depends(rbac.require_scope),
    conn: sqlite3.Connection = Depends(get_conn),
) -> list[dict]:
    day = as_of.isoformat() if as_of is not None else today_ist()
    return [
        i for i in reports.build_insights(conn, day)
        if rbac.is_insight_visible(i["employees"], scope["allowedNames"])
    ]


@router.get("/insights/{insight_id}")
def insight_detail(
    insight_id: str,
    as_of: Date | None = None,
    user: dict = Depends(rbac.require_permission("insights:read")),
    scope: dict = Depends(rbac.require_scope),
    conn: sqlite3.Connection = Depends(get_conn),
) -> dict:
    day = as_of.isoformat() if as_of is not None else today_ist()
    found = next((i for i in reports.build_insights(conn, day) if i["id"] == insight_id), None)
    if found is None or not rbac.is_insight_visible(found["employees"], scope["allowedNames"]):
        raise HTTPException(404, "insight not found for that date")
    found["actions"] = [
        a for a in action_svc.list_actions(conn)
        if a["insight_id"] == insight_id and _action_visible(conn, a, scope)
    ]
    return found


@router.post("/insights/{insight_id}/review", status_code=201)
def review_insight(
    insight_id: str,
    body: InsightReviewIn,
    user: dict = Depends(rbac.require_permission(LEAD)),
    scope: dict = Depends(rbac.require_scope),
    conn: sqlite3.Connection = Depends(get_conn),
) -> dict:
    """Record a lead's decision. Advisory only: nothing is sent to anyone (rule 5).

    `clarification_requested` also queues an *approved* follow-up question for the engineer's next
    call, because the lead's request is itself the approval.
    """
    insight = next((i for i in reports.sync_insights(conn, body.as_of) if i["id"] == insight_id), None)
    if insight is None or not rbac.is_insight_visible(insight["employees"], scope["allowedNames"]):
        raise HTTPException(404, "insight not found for that date")
    in_scope_targets: list[int] = []
    if body.decision == "clarification_requested":
        in_scope_targets = [
            int(emp_id)
            for emp_id in insight.get("employee_ids", [])
            if int(emp_id) in scope["allowedBackendIds"]
        ]
        if not in_scope_targets:
            raise HTTPException(403, "No eligible in-scope employee to target for clarification")
    try:
        saved = reviews.record_review(
            conn, insight, body.decision, reviewer_id=user["accountId"], reviewer_name=user["name"],
            reason=body.reason, note=body.note, edited_summary=body.edited_summary, commit=False,
        )
    except ValueError as exc:
        raise HTTPException(422, str(exc)) from exc
    if body.decision == "clarification_requested":
        for emp_id in in_scope_targets[:1]:
            question = body.note or f"Standly noted: {insight['title']}. Can you tell us more about where this stands?"
            aid = action_svc.propose(conn, "follow_up_question", f"Ask on the next call: {question}",
                                     insight_id=insight_id, target_employee_id=emp_id,
                                     payload={"question": question}, created_date=body.as_of)
            if aid is not None and action_svc.get(conn, aid)["state"] == "proposed":
                action_svc.decide(conn, aid, "approved", user["name"], "requested by the reviewing lead", commit=False)
    conn.commit()
    return saved


@router.get("/actions")
def list_actions(
    state: str | None = None,
    user: dict = Depends(rbac.require_permission("dashboard:view")),
    scope: dict = Depends(rbac.require_scope),
    conn: sqlite3.Connection = Depends(get_conn),
) -> list[dict]:
    names = broker.names(conn)
    actions = action_svc.list_actions(conn, state)
    insight_employees = _load_insight_employees(
        conn,
        [str(a["insight_id"]) for a in actions if a["insight_id"]],
    )
    out = []
    for a in actions:
        target_id = a["target_employee_id"]
        insight_id = a["insight_id"]
        if (target_id is None and not insight_id) or (
            target_id is not None and int(target_id) not in scope["allowedBackendIds"]
        ):
            visible = False
        elif insight_id:
            emps = insight_employees.get(str(insight_id))
            visible = emps is not None and rbac.is_insight_visible(emps, scope["allowedNames"])
        else:
            visible = True
        if visible:
            a["target_name"] = names.get(a["target_employee_id"]) if a["target_employee_id"] else None
            out.append(a)
    return out


@router.post("/actions/{action_id}/decision")
def decide_action(
    action_id: int,
    body: ActionDecisionIn,
    user: dict = Depends(rbac.require_permission(LEAD)),
    scope: dict = Depends(rbac.require_scope),
    conn: sqlite3.Connection = Depends(get_conn),
) -> dict:
    try:
        action = action_svc.get(conn, action_id)
    except LookupError as exc:
        raise HTTPException(404, "action not found") from exc
    if not _action_visible(conn, action, scope):
        raise HTTPException(404, "action not found")
    try:
        return action_svc.decide(conn, action_id, body.decision, user["name"], body.note)
    except ValueError as exc:
        raise HTTPException(409, str(exc)) from exc


@router.get("/promises")
def promises(
    as_of: Date | None = None,
    user: dict = Depends(rbac.require_permission("dashboard:view")),
    scope: dict = Depends(rbac.require_scope),
    conn: sqlite3.Connection = Depends(get_conn),
) -> list[dict]:
    ids = scope["allowedBackendIds"]
    day = as_of.isoformat() if as_of is not None else today_ist()
    rows = broker.list_promises(conn, day, now_ist())
    return [p for p in rows if int(p["owner_id"]) in ids or int(p["beneficiary_id"]) in ids]


@router.post("/promises/{promise_id}/state")
def promise_state(
    promise_id: int,
    body: PromiseStateIn,
    user: dict = Depends(rbac.require_permission(LEAD)),
    scope: dict = Depends(rbac.require_scope),
    conn: sqlite3.Connection = Depends(get_conn),
) -> dict:
    rbac.require_promise_in_scope(conn, user, promise_id, scope=scope)
    if not broker.set_promise_state(
        conn,
        promise_id,
        body.state,
        user["name"],
        allowed_employee_ids=scope["allowedBackendIds"],
    ):
        raise HTTPException(404, "promise not found")
    return {"id": promise_id, "state": body.state}


@router.get("/dependencies/graph")
def dependency_graph(
    as_of: Date | None = None,
    user: dict = Depends(rbac.require_permission("dashboard:view")),
    scope: dict = Depends(rbac.require_scope),
    conn: sqlite3.Connection = Depends(get_conn),
) -> dict:
    """Stored dependency edges only: each edge cites the update that states it."""
    day_date = as_of or Date.fromisoformat(today_ist())
    day = day_date.isoformat()
    cutoff = (day_date - timedelta(days=dep_svc.WINDOW_DAYS)).isoformat()
    allowed_ids = scope["allowedBackendIds"]
    g = dep_svc.graph(
        reports.load_updates(conn, day, since=cutoff),
        broker.names(conn),
        day,
        aliases=people.load_aliases(conn),
    )
    g["edges"] = [e for e in g["edges"] if e["from_id"] in allowed_ids or e["to_id"] in allowed_ids]
    keep = {e["from_id"] for e in g["edges"]} | {e["to_id"] for e in g["edges"]}
    g["nodes"] = [n for n in g["nodes"] if n["id"] in keep]
    team_of = {int(r["id"]): reports.team_of(r["role"]) for r in conn.execute("SELECT id, role FROM employees")}
    for n in g["nodes"]:
        n["team"] = team_of.get(n["id"], "")
    g["promises"] = [p for p in promises(day_date, user, scope, conn) if p["state"] == "open"]
    return g


@router.post("/aliases", status_code=201)
def add_alias(
    body: AliasIn,
    user: dict = Depends(rbac.require_permission(LEAD)),
    scope: dict = Depends(rbac.require_scope),
    conn: sqlite3.Connection = Depends(get_conn),
) -> dict:
    """Glossary entry from a lead correction ("by 'Sneha' Naveen means Sneha Rao")."""
    rbac.require_alias_in_scope(conn, user, body.employee_id, body.speaker_id, scope=scope)
    alias = body.alias.strip()
    conn.execute(
        "INSERT INTO person_aliases (alias, employee_id, speaker_id, source) VALUES (?, ?, ?, 'lead') "
        "ON CONFLICT (alias, COALESCE(speaker_id, -1)) DO UPDATE SET employee_id = excluded.employee_id",
        (alias, body.employee_id, body.speaker_id),
    )
    _sync_insight_days(conn, today_ist())
    privacy.audit(conn, user["name"], "alias_added", "employee", body.employee_id, alias)
    conn.commit()
    return {"alias": alias, "employee_id": body.employee_id, "speaker_id": body.speaker_id}


@router.get("/quality")
def quality(
    user: dict = Depends(rbac.require_permission(LEAD)),
    scope: dict = Depends(rbac.require_scope),
    conn: sqlite3.Connection = Depends(get_conn),
) -> dict:
    """Review outcomes per insight kind. A measurement of labelled decisions, not a benchmark."""
    allowed_ids = sorted(scope["allowedBackendIds"])
    if allowed_ids:
        placeholders = ",".join("?" for _ in allowed_ids)
        corrections = conn.execute(
            f"SELECT c.field, COUNT(*) AS n FROM corrections c "
            f"JOIN updates u ON u.id = c.update_id "
            f"WHERE u.employee_id IN ({placeholders}) "
            f"GROUP BY c.field ORDER BY n DESC",
            allowed_ids,
        ).fetchall()
    else:
        corrections = []
    return {
        "by_kind": reviews.quality(conn, allowed_names=scope["allowedNames"]),
        "corrections": [dict(r) for r in corrections],
    }


@router.get("/timeline")
def timeline(
    date: Date | None = None,
    user: dict = Depends(rbac.require_permission("dashboard:view")),
    scope: dict = Depends(rbac.require_scope),
    conn: sqlite3.Connection = Depends(get_conn),
) -> list[dict]:
    """Important events of one day: updates with blockers, commitment changes, promises, decisions."""
    day_date = date or Date.fromisoformat(today_ist())
    day = day_date.isoformat()
    ids = scope["allowedBackendIds"]
    events: list[dict] = []
    for u in conn.execute(
        "SELECT u.id, u.employee_id, e.name, u.blockers, u.call_id, c.source, u.created_at FROM updates u "
        "JOIN employees e ON e.id = u.employee_id LEFT JOIN calls c ON c.id = u.call_id WHERE u.update_date = ?", (day,)
    ):
        if int(u["employee_id"]) not in ids:
            continue
        blockers = json.loads(u["blockers"])
        if u["source"] == "seed" and not blockers:
            continue  # seeded history without a blocker is not news
        events.append({"type": "update", "at": u["created_at"], "employee": u["name"], "update_id": u["id"],
                       "call_id": u["call_id"], "source": u["source"],
                       "text": f"{len(blockers)} blocker{'s' if len(blockers) != 1 else ''} reported" if blockers else "Update recorded"})
    for ev in conn.execute(
        "SELECT ce.*, c.description, c.employee_id, e.name FROM commitment_events ce JOIN commitments c ON c.id = ce.commitment_id "
        "JOIN employees e ON e.id = c.employee_id WHERE ce.event_date = ? AND ce.status != 'open'", (day,)
    ):
        if int(ev["employee_id"]) in ids:
            events.append({"type": "commitment", "at": ev["created_at"], "employee": ev["name"],
                           "update_id": ev["source_update_id"], "commitment_id": ev["commitment_id"],
                           "text": f"{ev['description']} → {ev['status'].replace('_', ' ')}"})
    for p in promises(day_date, user, scope, conn):
        if p["created_date"] == day:
            events.append({"type": "promise", "at": p["created_at"], "employee": p["owner_name"], "update_id": p["source_update_id"],
                           "text": f"Promised {p['beneficiary_name']}: {p['subject']} by {p['due_time'] or p['due_date']}"})
    return sorted(events, key=lambda e: (e["at"] or ""), reverse=True)[:60]


@router.get("/reports/daily")
def daily_report(
    date: Date | None = None,
    team: str | None = None,
    user: dict = Depends(rbac.require_any_permission("brief:read", "dashboard:view")),
    scope: dict = Depends(rbac.require_scope),
    conn: sqlite3.Connection = Depends(get_conn),
) -> dict:
    report_date = date.isoformat() if date is not None else today_ist()
    full = reports.build_daily_report(conn, report_date, employee_ids=scope["allowedBackendIds"], team=team)
    full["insights"] = [i for i in full["insights"] if rbac.is_insight_visible(i["employees"], scope["allowedNames"])]
    full["summary"]["insight_count"] = len(full["insights"])
    return full


@router.get("/reports/daily.md", response_class=PlainTextResponse)
def daily_brief_markdown(
    date: Date | None = None,
    team: str | None = None,
    user: dict = Depends(rbac.require_permission("brief:read")),
    scope: dict = Depends(rbac.require_scope),
    conn: sqlite3.Connection = Depends(get_conn),
) -> str:
    """Shareable brief. Cites update ids and quotes work content only; no phone numbers or transcripts."""
    r = daily_report(date, team, user, scope, conn)
    s = r["summary"]
    lines = [
        f"# Standly daily brief · {r['date']}" + (f" · {r['team_filter']}" if r.get("team_filter") else ""),
        "",
        (
            f"- Participation: {s['calls_completed']} of {s['eligible_engineers']} eligible engineers gave an update "
            f"({s['calls_pending']} pending, {s['calls_failed']} missed, {s['skipped_today']} skipped)"
        ),
        f"- Open commitments: {s['commitments_incomplete']} · awaiting verification: {s['awaiting_verification']}",
        f"- Active blockers: {s['active_blockers']} · new insights today: {s['new_insights']}",
        "",
        "## Needs attention",
    ]
    for i in r["insights"][:12]:
        lines.append(f"- **{i['title']}** ({i['severity']}, {i['state']}). {i.get('edited_summary') or i['body']}")
        lines.append(f"  - Next step: {i['recommended_action']}")
        for e in i["evidence"][:3]:
            lines.append(f"  - Evidence: update #{e['update_id']}, {e['employee']}, {e['update_date']}: “{e['quote']}”")
    lines += ["", "_Advisory only. Reported completion is not verified completion. Generated by Standly._"]
    return "\n".join(lines) + "\n"
