"""Voice agent gateway endpoints served by FastAPI.

Keeps Bolna agent credentials strictly server-side, reports live provider readiness,
and answers RBAC-scoped voice/text queries straight from SQLite with cited sources.
"""
from __future__ import annotations

import json
import re
import sqlite3
from typing import Any

from fastapi import APIRouter, Depends

from .. import config
from ..config import today_ist
from ..db import get_conn
from ..schemas import VoiceQueryIn
from ..services import commitments as commit_svc
from ..services import rbac, reports

router = APIRouter(prefix="/api/voice", tags=["voice"])

STOP_WORDS = {
    "the", "what", "whats", "show", "tell", "about", "with", "from",
    "said", "for", "and", "are", "who", "has", "have", "any",
    "work", "status", "today", "still", "been",
}


@router.get("/status")
def voice_status(user: dict = Depends(rbac.require_session)) -> dict:
    """Reports voice agent connection mode without exposing any secret values."""
    configured = bool(config.settings.bolna_api_key and config.settings.bolna_agent_id)
    return {
        "provider": "bolna",
        "mode": "live" if configured else "dry_run",
        "configured": configured,
        "baseUrl": config.settings.bolna_base_url,
        "callingWindowDefault": config.settings.calling_window,
        "canInitiateCalls": rbac.has_permission(user, "calls:initiate"),
        "canUseVoice": rbac.has_permission(user, "voice:use"),
    }


def _tokens(text: str) -> list[str]:
    words = re.sub(r"[^a-z0-9\s-]", " ", text.lower()).split()
    return [w for w in words if len(w) >= 3 and w not in STOP_WORDS]


def _load_allowed_updates(conn: sqlite3.Connection, allowed_ids: set[int]) -> list[dict[str, Any]]:
    if not allowed_ids:
        return []
    placeholders = ",".join("?" for _ in allowed_ids)
    sql = f"""SELECT u.*, e.name AS employee_name
              FROM updates u JOIN employees e ON e.id = u.employee_id
              WHERE u.employee_id IN ({placeholders})
              ORDER BY u.update_date DESC, u.id DESC"""
    out = []
    for r in conn.execute(sql, list(allowed_ids)).fetchall():
        d = dict(r)
        for key in ("blockers", "dependencies", "uncertain_dependencies"):
            d[key] = json.loads(d[key])
        out.append(d)
    return out


def _unique_insights(insights: list[dict[str, Any]]) -> list[dict[str, Any]]:
    rank_kind = {"circular_dependency": 0, "delayed_commitment": 1, "recurring_blocker": 2, "one_way_dependency": 3}
    rank_sev = {"high": 0, "medium": 1, "low": 2}
    ordered = sorted(
        insights,
        key=lambda i: (rank_kind.get(i["kind"], 9), rank_sev.get(i["severity"], 9), i["title"]),
    )
    seen: set[str] = set()
    out: list[dict[str, Any]] = []
    for i in ordered:
        if i["id"] in seen:
            continue
        seen.add(i["id"])
        out.append(i)
    return out


@router.post("/query")
def voice_query(
    body: VoiceQueryIn,
    user: dict = Depends(rbac.require_permission("voice:use")),
    conn: sqlite3.Connection = Depends(get_conn),
) -> dict:
    q = body.question.strip()
    ql = q.lower()
    tokens = _tokens(q)

    directory = rbac.build_directory(conn, user)
    allowed_names = directory["allowedNames"]
    allowed_ids = directory["allowedBackendIds"]

    all_updates = _load_allowed_updates(conn, allowed_ids)
    report_date = body.date or (all_updates[0]["update_date"] if all_updates else today_ist())
    day_updates = [u for u in all_updates if u["update_date"] == report_date]
    update_by_id = {u["id"]: u for u in all_updates}

    raw_insights = reports.build_insights(conn, report_date)
    scoped_insights = _unique_insights(
        [i for i in raw_insights if any(emp.lower() in allowed_names for emp in i["employees"])]
    )
    all_commitments = [
        c for c in commit_svc.list_commitments(conn, report_date) if c["employee_id"] in allowed_ids
    ]

    def src_from_update(u: dict[str, Any], quote: str) -> dict[str, Any]:
        return {
            "update_id": u["id"],
            "call_id": u.get("call_id"),
            "employee": u["employee_name"],
            "date": u["update_date"],
            "quote": quote,
        }

    # 1. Direct employee lookup ("show me what <Name> said")
    matched_emps: list[str] = []
    seen_emps: set[str] = set()
    for u in all_updates:
        name = u["employee_name"]
        if name in seen_emps:
            continue
        parts = name.lower().split()
        if any(len(p) >= 3 and p in ql for p in parts):
            seen_emps.add(name)
            matched_emps.append(name)

    if matched_emps and any(k in ql for k in ("said", "update", "show", "what")):
        emp_set = set(matched_emps)
        relevant = [u for u in all_updates if u["employee_name"] in emp_set][:6]
        items = [
            f"{u['employee_name']} ({u['update_date']}): {u['yesterday_update'] or u['today_plan'] or ''}"
            + (f" · {'; '.join(u['blockers'])}" if u["blockers"] else "")
            for u in relevant
        ]
        sources = [
            src_from_update(u, (u["blockers"][0] if u["blockers"] else (u["yesterday_update"] or u["today_plan"] or "")))
            for u in relevant
        ]
        matched_insight = next((i for i in scoped_insights if any(e in emp_set for e in i["employees"])), None)
        spoken = (
            " ".join(items)
            if len(items) <= 2
            else f"{' and '.join(matched_emps)} have {len(relevant)} updates on {report_date}. Latest quotes are on screen."
        )
        return {
            "question": q,
            "lead": f"{' & '.join(matched_emps)} · {len(relevant)} update{'s' if len(relevant) != 1 else ''}",
            "spoken": spoken,
            "items": items,
            "sources": sources,
            "matchedInsightId": matched_insight["id"] if matched_insight else None,
            "handledBy": "fastapi",
            "date": report_date,
        }

    # 2. Blocker / dependency / topic lookup
    if any(k in ql for k in ("block", "stuck", "wait", "depend")):
        topic_tokens = [
            t for t in tokens if t not in {"blocking", "blocked", "blocker", "blockers", "stuck", "waiting", "dependency", "dependencies"}
        ]
        matches = [
            i
            for i in scoped_insights
            if not topic_tokens
            or any(
                t in f"{i['title']} {i['body']} {' '.join(i['employees'])} {' '.join(e['quote'] for e in i['evidence'])}".lower()
                for t in topic_tokens
            )
        ]
        if not matches:
            matches = scoped_insights[:4]

        sources: list[dict[str, Any]] = []
        seen_keys: set[str] = set()
        for m in matches:
            for e in m["evidence"]:
                k = f"{e['update_id']}:{e['quote']}"
                if k in seen_keys or len(sources) >= 8:
                    continue
                seen_keys.add(k)
                u = update_by_id.get(e["update_id"])
                sources.append(
                    {
                        "update_id": e["update_id"],
                        "call_id": u.get("call_id") if u else None,
                        "employee": e["employee"],
                        "date": e["update_date"],
                        "quote": e["quote"],
                    }
                )
        items = [f"{m['title']} — {m['evidence'][0]['quote'] if m['evidence'] else m['body']}" for m in matches[:6]]
        spoken = (
            " ".join(f"{m['title']}: {m['evidence'][0]['quote'] if m['evidence'] else ''}" for m in matches)
            if len(matches) <= 2
            else f"{len(matches)} matching items found. Top {len(items)} listed below with source quotes."
        )
        return {
            "question": q,
            "lead": f"{len(matches)} matching item{'s' if len(matches) != 1 else ''}",
            "spoken": spoken,
            "items": items,
            "sources": sources,
            "matchedInsightId": matches[0]["id"] if matches else None,
            "handledBy": "fastapi",
            "date": report_date,
        }

    # 3. Commitments
    if any(k in ql for k in ("commit", "delay", "slip", "due", "open")):
        delayed = [c for c in all_commitments if c["effective_status"] == "delayed"]
        open_items = [c for c in all_commitments if c["effective_status"] != "reported_done"]
        chosen = delayed or open_items
        items = [
            f"{c['employee_name']}: {c['description']} ({c['effective_status'].replace('_', ' ')})"
            for c in chosen[:6]
        ]
        sources = []
        for c in chosen[:6]:
            if c.get("source_update_id") is not None:
                u = update_by_id.get(c["source_update_id"])
                sources.append(
                    {
                        "update_id": c["source_update_id"],
                        "call_id": u.get("call_id") if u else None,
                        "employee": c["employee_name"],
                        "date": u["update_date"] if u else c.get("expected_date"),
                        "quote": c.get("blocker") or c["description"],
                    }
                )
        lead_word = "delayed" if delayed else "open"
        spoken = (
            f"{len(chosen)} {lead_word} commitment{'s' if len(chosen) != 1 else ''} on {report_date}. "
            + (" ".join(items) if len(chosen) <= 2 else "Listed on screen with source updates.")
        )
        return {
            "question": q,
            "lead": f"{len(chosen)} {lead_word} commitment{'s' if len(chosen) != 1 else ''}",
            "spoken": spoken,
            "items": items,
            "sources": sources,
            "matchedInsightId": None,
            "handledBy": "fastapi",
            "date": report_date,
        }

    # 4. General keyword search over scoped updates on report_date
    scored = []
    for u in day_updates:
        hay = f"{u['employee_name']} {u['yesterday_update'] or ''} {u['today_plan'] or ''} {' '.join(u['blockers'])} {' '.join(u['dependencies'])}".lower()
        hits = sum(1 for t in tokens if t in hay)
        if hits > 0:
            scored.append((hits, u))
    scored.sort(key=lambda x: -x[0])

    if scored:
        picked = [u for _, u in scored[:6]]
        items = [f"{u['employee_name']}: {u['blockers'][0] if u['blockers'] else (u['yesterday_update'] or u['today_plan'] or '')}" for u in picked]
        sources = [
            src_from_update(u, u["blockers"][0] if u["blockers"] else (u["yesterday_update"] or u["today_plan"] or ""))
            for u in picked
        ]
        spoken = " ".join(items) if len(picked) <= 2 else f"{len(picked)} updates on {report_date} match. Listed on screen."
        return {
            "question": q,
            "lead": f"{len(picked)} matching update{'s' if len(picked) != 1 else ''}",
            "spoken": spoken,
            "items": items,
            "sources": sources,
            "matchedInsightId": None,
            "handledBy": "fastapi",
            "date": report_date,
        }

    top = scoped_insights[:4]
    sources = []
    for t in top:
        if t["evidence"]:
            e = t["evidence"][0]
            u = update_by_id.get(e["update_id"])
            sources.append(
                {
                    "update_id": e["update_id"],
                    "call_id": u.get("call_id") if u else None,
                    "employee": e["employee"],
                    "date": e["update_date"],
                    "quote": e["quote"],
                }
            )
    return {
        "question": q,
        "lead": f"Top {len(top)} open item{'s' if len(top) != 1 else ''} on {report_date}",
        "spoken": f"No exact match found. Showing the top {len(top)} permitted items on screen.",
        "items": [f"{t['title']} — {t['evidence'][0]['quote'] if t['evidence'] else t['body']}" for t in top],
        "sources": sources,
        "matchedInsightId": top[0]["id"] if top else None,
        "handledBy": "fastapi",
        "date": report_date,
    }
