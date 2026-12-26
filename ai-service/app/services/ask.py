"""Ask Standly & Daily Brief synthesis: cited, deterministic, advisory-only (CLAUDE.md rules 1, 3, 4, 5)."""
from __future__ import annotations

import re
from typing import Any

STOP_WORDS = {
    "the", "what", "whats", "show", "tell", "about", "with", "from", "said", "for", "and", "are", "who", "has",
    "have", "any", "work", "status", "today", "still", "been", "which", "is", "blocking", "blocked", "this",
}


def _tokens(text: str) -> list[str]:
    words = re.sub(r"[^a-z0-9\s-]", " ", text.lower()).split()
    return [w for w in words if len(w) >= 3 and w not in STOP_WORDS]


def answer_question(
    question: str,
    day: str,
    updates: list[dict[str, Any]],
    insights: list[dict[str, Any]],
    commitments: list[dict[str, Any]],
) -> dict[str, Any]:
    q = question.strip()
    ql = q.lower()
    toks = _tokens(q)
    update_by_id = {int(u["id"]): u for u in updates if "id" in u}
    day_updates = [u for u in updates if u.get("update_date") == day]

    def src(update_id: int | None, employee: str, d: str | None, quote: str) -> dict[str, Any]:
        u = update_by_id.get(update_id) if update_id else None
        return {
            "update_id": update_id,
            "call_id": u.get("call_id") if u else None,
            "employee": employee,
            "date": d,
            "quote": quote,
        }

    def ins_sources(items: list[dict[str, Any]]) -> list[dict[str, Any]]:
        out, seen = [], set()
        for i in items:
            for e in i.get("evidence", []):
                key = (e.get("update_id"), e.get("quote"))
                if key not in seen:
                    seen.add(key)
                    out.append(src(e.get("update_id"), e.get("employee", ""), e.get("update_date"), e.get("quote", "")))
        return out

    def reply(
        lead: str,
        spoken: str,
        items: list[str],
        sources: list[dict[str, Any]],
        matched: str | None = None,
        intent: str = "search",
    ) -> dict[str, Any]:
        return {
            "question": q,
            "lead": lead,
            "spoken": spoken,
            "items": items,
            "sources": sources[:10],
            "matchedInsightId": matched,
            "handledBy": "ai-service",
            "intent": intent,
            "date": day,
            "grounded": bool(sources),
        }

    if re.search(r"\b(review first|look at first|first|priorit\w*|attention|focus|most urgent|urgent)\b", ql):
        top = [i for i in insights if i.get("needs_review", True)][:4]
        if not top:
            return reply("Nothing waiting for review", "Every insight for this day has been reviewed.", [], [], intent="review_first")
        items = [f"{i['title']} ({i['severity']}): {i['recommended_action']}" for i in top]
        return reply(
            f"Review {len(top)} item{'s' if len(top) != 1 else ''} first",
            items[0],
            items,
            ins_sources(top),
            top[0].get("id"),
            "review_first",
        )

    m = re.search(r"\b(\d+|two|three|four|five)\s+(?:consecutive\s+)?days?\b", ql)
    if re.search(r"\b(continued|recurring|repeated|for days|how long|days running|still open)\b", ql) or m:
        words = {"two": 2, "three": 3, "four": 4, "five": 5}
        n = (int(m.group(1)) if m.group(1).isdigit() else words[m.group(1)]) if m else 2
        hits = [i for i in insights if i.get("kind") == "recurring_blocker" and i.get("days_reported", 0) >= n]
        if not hits:
            return reply(f"No blocker has lasted {n}+ days", f"No stored blocker has been reported on {n}+ days as of {day}.", [], [], intent="recurring")
        items = [
            f"{i['employees'][0]}: “{i['evidence'][-1]['quote']}” · {i['days_reported']} days since {i.get('first_seen', '')}"
            for i in hits
        ]
        return reply(
            f"{len(hits)} blocker{'s' if len(hits) != 1 else ''} reported on {n}+ days",
            items[0],
            items,
            ins_sources(hits),
            hits[0].get("id"),
            "recurring",
        )

    if re.search(r"\b(overdue|delay\w*|slip\w*|late|past due|commit\w*|due|open)\b", ql):
        delayed = [c for c in commitments if c.get("effective_status") == "delayed"]
        chosen = delayed if (delayed or re.search(r"overdue|delay|late|past due|slip", ql)) else [
            c for c in commitments if c.get("effective_status") in ("open", "in_progress")
        ]
        if not chosen:
            return reply("No overdue commitments", f"No stored commitment is past its expected date on {day}.", [], [], intent="commitments")
        items = [
            f"{c['employee_name']}: {c['description']} (expected {c.get('expected_date') or 'no date'}, {c.get('effective_status', '').replace('_', ' ')})"
            for c in chosen[:8]
        ]
        sources = [
            src(c.get("source_update_id"), c["employee_name"], c.get("source_date"), c.get("blocker") or c["description"])
            for c in chosen[:8]
            if c.get("source_update_id")
        ]
        label = "overdue" if delayed else "open"
        return reply(f"{len(chosen)} {label} commitment{'s' if len(chosen) != 1 else ''}", items[0], items, sources, intent="commitments")

    if re.search(r"\b(evidence|prove|proof|source|why)\b", ql) and re.search(r"\b(dependenc\w*|alert|circular|waiting)\b", ql):
        deps = [i for i in insights if i.get("kind") == "circular_dependency"] or [i for i in insights if "dependency" in str(i.get("kind", ""))]
        if not deps:
            return reply("No dependency alerts", f"No dependency alert is stored for {day}.", [], [], intent="evidence")
        d = deps[0]
        items = [f"#{e['update_id']} · {e['employee']} · {e['update_date']}: “{e['quote']}”" for e in d.get("evidence", [])]
        return reply(d["title"], d["body"], items, ins_sources([d]), d.get("id"), "evidence")

    matched_emps: list[str] = []
    for u in updates:
        name = str(u.get("employee_name", ""))
        if not name or name in matched_emps:
            continue
        if name.lower() in ql or any(len(p) >= 3 and re.search(rf"\b{re.escape(p)}\b", ql) for p in name.lower().split()[:1]):
            matched_emps.append(name)
    if matched_emps and re.search(r"\b(said|update|show|what|doing|working)\b", ql):
        emp_set = set(matched_emps)
        relevant = [u for u in updates if u.get("employee_name") in emp_set][:6]
        items = [
            f"{u['employee_name']} ({u['update_date']}): {u.get('yesterday_update') or u.get('today_plan') or ''}"
            + (f" · {'; '.join(u.get('blockers', []))}" if u.get("blockers") else "")
            for u in relevant
        ]
        sources = [
            src(
                u.get("id"),
                u["employee_name"],
                u.get("update_date"),
                u["blockers"][0] if u.get("blockers") else (u.get("yesterday_update") or u.get("today_plan") or ""),
            )
            for u in relevant
        ]
        hit = next((i for i in insights if any(e in emp_set for e in i.get("employees", []))), None)
        return reply(
            f"{' & '.join(matched_emps)} · {len(relevant)} update{'s' if len(relevant) != 1 else ''}",
            items[0] if items else "No updates stored.",
            items,
            sources,
            hit.get("id") if hit else None,
            "person",
        )

    if re.search(r"\b(block\w*|stuck|wait\w*|depend\w*)\b", ql):
        topic = [t for t in toks if t not in {"blockers", "blocker", "stuck", "waiting", "dependency", "dependencies"}]
        matches = [
            i
            for i in insights
            if not topic
            or any(
                t in f"{i.get('title', '')} {i.get('body', '')} {' '.join(e.get('quote', '') for e in i.get('evidence', []))}".lower()
                for t in topic
            )
        ]
        if not matches:
            return reply("Nothing stored matches", f"No stored blocker mentions {' '.join(topic)} as of {day}.", [], [], intent="blockers")
        items = [f"{i['title']}: “{i['evidence'][0]['quote']}”" for i in matches[:6] if i.get("evidence")]
        return reply(
            f"{len(matches)} matching item{'s' if len(matches) != 1 else ''}",
            items[0] if items else matches[0]["title"],
            items,
            ins_sources(matches[:6]),
            matches[0].get("id"),
            "blockers",
        )

    scored: list[tuple[int, dict[str, Any]]] = []
    for u in day_updates:
        hay = f"{u.get('employee_name', '')} {u.get('yesterday_update') or ''} {u.get('today_plan') or ''} {' '.join(u.get('blockers', []))}".lower()
        match_count = sum(1 for t in toks if t in hay)
        if match_count:
            scored.append((match_count, u))
    scored.sort(key=lambda x: -x[0])
    if scored:
        picked = [u for _, u in scored[:6]]
        items = [
            f"{u['employee_name']}: {u['blockers'][0] if u.get('blockers') else (u.get('yesterday_update') or u.get('today_plan') or '')}"
            for u in picked
        ]
        sources = [src(u.get("id"), u["employee_name"], u.get("update_date"), items[k].split(": ", 1)[1]) for k, u in enumerate(picked)]
        return reply(f"{len(picked)} matching update{'s' if len(picked) != 1 else ''}", items[0], items, sources)

    return reply(
        "No stored record answers that",
        "I couldn't find a stored update that answers this, so I won't guess. Try asking about blockers, commitments, a teammate, or what to review first.",
        [],
        [],
        intent="none",
    )


def synthesize_daily_brief(
    day: str,
    summary: dict[str, Any],
    insights: list[dict[str, Any]],
    team_filter: str | None = None,
) -> dict[str, Any]:
    """Generate a cited, advisory-only Markdown brief and structured highlights."""
    cited_insights = [i for i in insights if i.get("evidence")]
    lines = [
        f"# Standly daily brief · {day}" + (f" · {team_filter}" if team_filter else ""),
        "",
        (
            f"- Participation: {summary.get('calls_completed', 0)} of {summary.get('eligible_engineers', 0)} eligible engineers gave an update "
            f"({summary.get('calls_pending', 0)} pending, {summary.get('calls_failed', 0)} missed, {summary.get('skipped_today', 0)} skipped)"
        ),
        f"- Open commitments: {summary.get('commitments_incomplete', 0)} · awaiting verification: {summary.get('awaiting_verification', 0)}",
        f"- Active blockers: {summary.get('active_blockers', 0)} · new insights today: {summary.get('new_insights', 0)}",
        "",
        "## Needs attention",
    ]
    if not cited_insights:
        lines.append("- No cited insights require attention for this date.")
    for i in cited_insights[:12]:
        lines.append(f"- **{i['title']}** ({i.get('severity', 'medium')}, {i.get('state', 'open')}). {i.get('edited_summary') or i.get('body', '')}")
        lines.append(f"  - Next step: {i.get('recommended_action', 'Review with team.')}")
        for e in i.get("evidence", [])[:3]:
            lines.append(f"  - Evidence: update #{e.get('update_id')}, {e.get('employee')}, {e.get('update_date')}: “{e.get('quote')}”")
    lines += ["", "_Advisory only. Reported completion is not verified completion. Generated by Standly._"]
    return {
        "date": day,
        "team_filter": team_filter,
        "markdown": "\n".join(lines) + "\n",
        "cited_insight_count": len(cited_insights),
        "advisory_only": True,
    }
