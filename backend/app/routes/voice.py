"""Ask Standly: cited questions over authorized team memory, plus voice provider status.

Answers are assembled from stored records only (updates, insights, commitments, promises) and every
answer lists the update ids it used. Deterministic intent routing, no generative model: when nothing
stored answers the question, the reply says so instead of guessing. Scope is the caller's RBAC scope.
"""
from __future__ import annotations

import json
import re
import sqlite3
from datetime import date as Date
from datetime import timedelta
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
    "the", "what", "whats", "show", "tell", "about", "with", "from", "said", "for", "and", "are", "who", "has",
    "have", "any", "work", "status", "today", "still", "been", "which", "is", "blocking", "blocked", "this",
}


@router.get("/status")
def voice_status(user: dict = Depends(rbac.require_session)) -> dict:
    """Reports voice agent connection mode without exposing any secret values."""
    s = config.settings
    configured = bool(s.bolna_api_key and s.bolna_agent_id)
    return {
        "provider": "bolna",
        "mode": "live" if s.bolna_live and configured else ("simulated" if s.is_demo else "dry_run"),
        "app_mode": s.mode,
        "configured": configured,
        "baseUrl": s.bolna_base_url,
        "callingWindowDefault": s.calling_window,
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


def _answer(q: str, lead: str, spoken: str, items: list[str], sources: list[dict[str, Any]], day: str,
            matched: str | None = None, intent: str = "search") -> dict[str, Any]:
    return {"question": q, "lead": lead, "spoken": spoken, "items": items, "sources": sources[:10],
            "matchedInsightId": matched, "handledBy": "fastapi", "intent": intent, "date": day,
            "grounded": bool(sources)}


@router.post("/query")
def voice_query(
    body: VoiceQueryIn,
    user: dict = Depends(rbac.require_permission("voice:use")),
    conn: sqlite3.Connection = Depends(get_conn),
) -> dict:
    q = body.question.strip()
    ql = q.lower()
    toks = _tokens(q)

    directory = rbac.build_directory(conn, user)
    allowed_names = directory["allowedNames"]
    allowed_ids = directory["allowedBackendIds"]

    all_updates = _load_allowed_updates(conn, allowed_ids)
    day = body.date or today_ist()
    day_updates = [u for u in all_updates if u["update_date"] == day]
    update_by_id = {u["id"]: u for u in all_updates}
    insights = [i for i in reports.build_insights(conn, day) if any(e.lower() in allowed_names for e in i["employees"])]
    commitments = [c for c in commit_svc.list_commitments(conn, day) if c["employee_id"] in allowed_ids]

    def src(update_id: int | None, employee: str, d: str | None, quote: str) -> dict[str, Any]:
        u = update_by_id.get(update_id) if update_id else None
        return {"update_id": update_id, "call_id": u.get("call_id") if u else None, "employee": employee,
                "date": d, "quote": quote}

    def ins_sources(items: list[dict[str, Any]]) -> list[dict[str, Any]]:
        out, seen = [], set()
        for i in items:
            for e in i["evidence"]:
                key = (e["update_id"], e["quote"])
                if key not in seen:
                    seen.add(key)
                    out.append(src(e["update_id"], e["employee"], e["update_date"], e["quote"]))
        return out

    # What should the lead review first?
    if re.search(r"\b(review first|look at first|first|priorit\w*|attention|focus|most urgent|urgent)\b", ql):
        top = [i for i in insights if i["needs_review"]][:4]
        if not top:
            return _answer(q, "Nothing waiting for review", "Every insight for this day has been reviewed.", [], [], day,
                           intent="review_first")
        items = [f"{i['title']} ({i['severity']}): {i['recommended_action']}" for i in top]
        return _answer(q, f"Review {len(top)} item{'s' if len(top) != 1 else ''} first", items[0], items,
                       ins_sources(top), day, top[0]["id"], "review_first")

    # What changed since yesterday?
    if re.search(r"\b(changed|change|new since|since yesterday|what'?s new|difference)\b", ql):
        prev = (Date.fromisoformat(day) - timedelta(days=1)).isoformat()
        new = [i for i in insights if i["is_new"]]
        moved = conn.execute(
            "SELECT ce.status, ce.note, ce.source_update_id, c.description, e.name, c.employee_id FROM commitment_events ce "
            "JOIN commitments c ON c.id = ce.commitment_id JOIN employees e ON e.id = c.employee_id "
            "WHERE ce.event_date = ? AND ce.status != 'open' ORDER BY ce.id", (day,)
        ).fetchall()
        moved = [m for m in moved if m["employee_id"] in allowed_ids]
        items = [f"New: {i['title']}" for i in new] + [f"{m['name']}: {m['description']} → {m['status'].replace('_', ' ')}"
                                                         for m in moved[:8]]
        sources = ins_sources(new) + [src(m["source_update_id"], m["name"], day, m["description"]) for m in moved[:8]]
        if not items:
            return _answer(q, f"No changes recorded since {prev}", f"No new insights or commitment changes were stored for {day}.",
                           [], [], day, intent="changes")
        return _answer(q, f"{len(new)} new insight{'s' if len(new) != 1 else ''}, {len(moved)} commitment change{'s' if len(moved) != 1 else ''}",
                       f"Since {prev}: " + "; ".join(items[:3]), items, sources, day, new[0]["id"] if new else None, "changes")

    # How long have blockers lasted?
    m = re.search(r"\b(\d+|two|three|four|five)\s+(?:consecutive\s+)?days?\b", ql)
    if re.search(r"\b(continued|recurring|repeated|for days|how long|days running|still open)\b", ql) or m:
        words = {"two": 2, "three": 3, "four": 4, "five": 5}
        n = (int(m.group(1)) if m.group(1).isdigit() else words[m.group(1)]) if m else 2
        hits = [i for i in insights if i["kind"] == "recurring_blocker" and i.get("days_reported", 0) >= n]
        if not hits:
            return _answer(q, f"No blocker has lasted {n}+ days", f"No stored blocker has been reported on {n} or more days as of {day}.",
                           [], [], day, intent="recurring")
        items = [f"{i['employees'][0]}: “{i['evidence'][-1]['quote']}” · {i['days_reported']} days since {i['first_seen']}" for i in hits]
        return _answer(q, f"{len(hits)} blocker{'s' if len(hits) != 1 else ''} reported on {n}+ days", items[0], items,
                       ins_sources(hits), day, hits[0]["id"], "recurring")

    # Overdue / delayed commitments
    if re.search(r"\b(overdue|delay\w*|slip\w*|late|past due|commit\w*|due|open)\b", ql):
        delayed = [c for c in commitments if c["effective_status"] == "delayed"]
        chosen = delayed if (delayed or re.search(r"overdue|delay|late|past due|slip", ql)) else [
            c for c in commitments if c["effective_status"] in ("open", "in_progress")]
        if not chosen:
            return _answer(q, "No overdue commitments", f"No stored commitment is past its expected date on {day}.", [], [], day,
                           intent="commitments")
        items = [f"{c['employee_name']}: {c['description']} (expected {c['expected_date'] or 'no date'}, {c['effective_status'].replace('_', ' ')})"
                 for c in chosen[:8]]
        sources = [src(c["source_update_id"], c["employee_name"], c.get("source_date"), c.get("blocker") or c["description"])
                   for c in chosen[:8] if c.get("source_update_id")]
        label = "overdue" if delayed else "open"
        return _answer(q, f"{len(chosen)} {label} commitment{'s' if len(chosen) != 1 else ''}", items[0], items, sources, day,
                       intent="commitments")

    # Evidence for a dependency alert
    if re.search(r"\b(evidence|prove|proof|source|why)\b", ql) and re.search(r"\b(dependenc\w*|alert|circular|waiting)\b", ql):
        deps = [i for i in insights if i["kind"] == "circular_dependency"] or [i for i in insights if "dependency" in i["kind"]]
        if not deps:
            return _answer(q, "No dependency alerts", f"No dependency alert is stored for {day}.", [], [], day, intent="evidence")
        d = deps[0]
        items = [f"#{e['update_id']} · {e['employee']} · {e['update_date']}: “{e['quote']}”" for e in d["evidence"]]
        return _answer(q, d["title"], d["body"], items, ins_sources([d]), day, d["id"], "evidence")

    # Named person lookup ("show me what Priya said")
    matched_emps: list[str] = []
    for u in all_updates:
        name = u["employee_name"]
        if name in matched_emps:
            continue
        if name.lower() in ql or any(len(p) >= 3 and re.search(rf"\b{re.escape(p)}\b", ql) for p in name.lower().split()[:1]):
            matched_emps.append(name)
    if matched_emps and re.search(r"\b(said|update|show|what|doing|working)\b", ql):
        emp_set = set(matched_emps)
        relevant = [u for u in all_updates if u["employee_name"] in emp_set][:6]
        items = [f"{u['employee_name']} ({u['update_date']}): {u['yesterday_update'] or u['today_plan'] or ''}"
                 + (f" · {'; '.join(u['blockers'])}" if u["blockers"] else "") for u in relevant]
        sources = [src(u["id"], u["employee_name"], u["update_date"],
                       u["blockers"][0] if u["blockers"] else (u["yesterday_update"] or u["today_plan"] or "")) for u in relevant]
        hit = next((i for i in insights if any(e in emp_set for e in i["employees"])), None)
        return _answer(q, f"{' & '.join(matched_emps)} · {len(relevant)} update{'s' if len(relevant) != 1 else ''}",
                       items[0] if items else "No updates stored.", items, sources, day, hit["id"] if hit else None, "person")

    # Topic: what is blocking <topic>?
    if re.search(r"\b(block\w*|stuck|wait\w*|depend\w*)\b", ql):
        topic = [t for t in toks if t not in {"blockers", "blocker", "stuck", "waiting", "dependency", "dependencies"}]
        matches = [i for i in insights if not topic or any(
            t in f"{i['title']} {i['body']} {' '.join(e['quote'] for e in i['evidence'])}".lower() for t in topic)]
        if not matches:
            return _answer(q, "Nothing stored matches", f"No stored blocker mentions {' '.join(topic)} as of {day}.", [], [], day,
                           intent="blockers")
        items = [f"{i['title']}: “{i['evidence'][0]['quote']}”" for i in matches[:6]]
        return _answer(q, f"{len(matches)} matching item{'s' if len(matches) != 1 else ''}", items[0], items,
                       ins_sources(matches[:6]), day, matches[0]["id"], "blockers")

    # Keyword search over the day's updates
    scored: list[tuple[int, dict[str, Any]]] = []
    for u in day_updates:
        hay = f"{u['employee_name']} {u['yesterday_update'] or ''} {u['today_plan'] or ''} {' '.join(u['blockers'])}".lower()
        match_count = sum(1 for t in toks if t in hay)
        if match_count:
            scored.append((match_count, u))
    scored.sort(key=lambda x: -x[0])
    if scored:
        picked = [u for _, u in scored[:6]]
        items = [f"{u['employee_name']}: {u['blockers'][0] if u['blockers'] else (u['yesterday_update'] or u['today_plan'] or '')}" for u in picked]
        sources = [src(u["id"], u["employee_name"], u["update_date"], items[k].split(': ', 1)[1]) for k, u in enumerate(picked)]
        return _answer(q, f"{len(picked)} matching update{'s' if len(picked) != 1 else ''}", items[0], items, sources, day)

    return _answer(q, "No stored record answers that",
                   "I couldn't find a stored update that answers this, so I won't guess. Try asking about blockers, "
                   "commitments, a teammate, or what changed since yesterday.", [], [], day, intent="none")
