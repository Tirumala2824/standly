"""Cross-employee dependency detection (PRD 5.2, FR-06).

Only blocker/dependency items are considered. A mention in ordinary text is never an edge.
People are resolved with `people.resolve`: a full name, a glossary alias, or a first name held by
exactly one teammate. A first name shared by several teammates produces an *ambiguous* item for
review and no edge, so "waiting on Sneha" never links to every Sneha in the org.

A circular dependency needs a mutual reference inside the window; one-way references are
returned as `uncertain` for human review.
"""
from __future__ import annotations

from collections import defaultdict
from datetime import date, timedelta
from typing import Any

from . import people
from .extraction import _subject

WINDOW_DAYS = 3


def _latest_in_window(updates: list[dict[str, Any]], as_of: str, window_days: int) -> dict[int, dict[str, Any]]:
    cutoff = (date.fromisoformat(as_of) - timedelta(days=window_days)).isoformat()
    latest: dict[int, dict[str, Any]] = {}
    for u in sorted(updates, key=lambda r: (r["update_date"], r["id"])):
        if cutoff <= u["update_date"] <= as_of:
            latest[u["employee_id"]] = u
    return latest


def _subject_for(item: str, mention: people.Mention, names: dict[int, str]) -> str:
    """'Priya Nair - frontend API requirements' -> 'frontend API requirements'; else strip the blocker."""
    head, sep, tail = item.partition(" - ")
    if sep and mention.employee_id is not None and head.strip().lower() == names[mention.employee_id].lower():
        return tail.strip()
    return _subject(item, [mention])


def edges(
    updates: list[dict[str, Any]],
    names: dict[int, str],
    as_of: str | None = None,
    window_days: int = WINDOW_DAYS,
    aliases: list[tuple[str, int, int | None]] | None = None,
) -> tuple[dict[tuple[int, int], list[dict[str, Any]]], dict[tuple[int, str], dict[str, Any]]]:
    """(resolved edges keyed (waiting, waited_on), ambiguous mentions keyed (waiting, mention))."""
    if not updates:
        return {}, {}
    as_of = as_of or max(u["update_date"] for u in updates)
    latest = _latest_in_window(updates, as_of, window_days)
    resolved: dict[tuple[int, int], list[dict[str, Any]]] = defaultdict(list)
    ambiguous: dict[tuple[int, str], dict[str, Any]] = {}
    matcher = people.PersonMatcher(names, aliases)
    for emp_id, u in latest.items():
        for item in list(u["blockers"]) + list(u["dependencies"]):
            for m in matcher.resolve(item, emp_id):
                ev = {
                    "update_id": u["id"],
                    "call_id": u.get("call_id"),
                    "employee": names[emp_id],
                    "update_date": u["update_date"],
                    "quote": item,
                    "subject": _subject_for(item, m, names),
                }
                if m.ambiguous:
                    entry = ambiguous.setdefault((emp_id, m.text.lower()), {"candidates": m.candidates, "evidence": []})
                    entry["evidence"].append(ev)
                elif m.employee_id is not None:
                    resolved[(emp_id, m.employee_id)].append(ev)
    return dict(resolved), ambiguous


def _unique(items: list[dict[str, Any]]) -> list[dict[str, Any]]:
    """Cite each source update once, keeping the first quote, even if it names the other person twice."""
    keys: set[int] = set()
    out: list[dict[str, Any]] = []
    for it in items:
        if it["update_id"] not in keys:
            keys.add(it["update_id"])
            out.append(it)
    return out


def detect(
    updates: list[dict[str, Any]],
    names: dict[int, str],
    as_of: str | None = None,
    window_days: int = WINDOW_DAYS,
    aliases: list[tuple[str, int, int | None]] | None = None,
) -> list[dict[str, Any]]:
    """`updates` rows need: id, employee_id, update_date, blockers (list), dependencies (list)."""
    resolved, ambiguous = edges(updates, names, as_of, window_days, aliases)
    results: list[dict[str, Any]] = []
    seen: set[tuple[int, int]] = set()
    for (a, b), forward in resolved.items():
        pair: tuple[int, int] = (a, b) if a <= b else (b, a)
        if pair in seen:
            continue
        seen.add(pair)
        backward = resolved.get((b, a))
        fwd_subject = forward[0]["subject"] or "their input"
        if backward:
            back_subject = backward[0]["subject"] or "their input"
            results.append(
                {
                    "kind": "circular_dependency",
                    "subject_key": f"circular:{pair[0]}:{pair[1]}",
                    "status": "potential",
                    "severity": "high",
                    "employees": [names[a], names[b]],
                    "employee_ids": [a, b],
                    "title": f"Potential dependency conflict: {names[a]} and {names[b]}",
                    "body": (
                        f"{names[a]} is waiting on {names[b]} for {fwd_subject}, and {names[b]} is waiting on "
                        f"{names[a]} for {back_subject}. Each is waiting on the other, which may delay the work they share."
                    ),
                    "evidence": _unique(forward + backward),
                    "recommended_action": (
                        f"Tech Lead should coordinate a short sync between {names[a]} and {names[b]} "
                        "to agree the interface they both need."
                    ),
                }
            )
        else:
            results.append(
                {
                    "kind": "one_way_dependency",
                    "subject_key": f"oneway:{a}:{b}",
                    "status": "uncertain",
                    "severity": "low",
                    "employees": [names[a], names[b]],
                    "employee_ids": [a, b],
                    "title": f"Possible dependency: {names[a]} on {names[b]}",
                    "body": (
                        f"{names[a]} reported waiting on {names[b]} for {fwd_subject}. One direction only, "
                        "so this is flagged for review, not confirmed."
                    ),
                    "evidence": _unique(forward),
                    "recommended_action": f"Confirm with {names[a]} whether they are blocked by {names[b]}.",
                }
            )
    for (a, mention), entry in ambiguous.items():
        options = [names[c] for c in entry["candidates"]]
        results.append(
            {
                "kind": "ambiguous_dependency",
                "subject_key": f"ambiguous:{a}:{mention}",
                "status": "uncertain",
                "severity": "low",
                "employees": [names[a]],
                "employee_ids": [a],
                "candidates": options,
                "title": f"Unclear who {names[a]} is waiting on",
                "body": (
                    f"{names[a]} mentioned “{entry['evidence'][0]['quote']}”, but "
                    f"{' and '.join(options)} share that name. No dependency was recorded."
                ),
                "evidence": _unique(entry["evidence"]),
                "recommended_action": f"Confirm with {names[a]} which person they meant, then record it as an alias.",
            }
        )
    return results


def graph(
    updates: list[dict[str, Any]],
    names: dict[int, str],
    as_of: str,
    window_days: int = WINDOW_DAYS,
    aliases: list[tuple[str, int, int | None]] | None = None,
) -> dict[str, Any]:
    """Stored dependency relationships as nodes and edges. Never invents an edge: every edge has evidence."""
    resolved, _ = edges(updates, names, as_of, window_days, aliases)
    node_ids = sorted({i for pair in resolved for i in pair})
    out_edges = []
    for (a, b), evidence in sorted(resolved.items()):
        out_edges.append(
            {
                "from_id": a,
                "to_id": b,
                "from": names[a],
                "to": names[b],
                "subject": evidence[0]["subject"],
                "mutual": (b, a) in resolved,
                "evidence": _unique(evidence),
            }
        )
    return {"as_of": as_of, "nodes": [{"id": i, "name": names[i]} for i in node_ids], "edges": out_edges}
