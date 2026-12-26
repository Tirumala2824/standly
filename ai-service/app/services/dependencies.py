"""Cross-employee dependency detection (PRD 5.2, FR-06)."""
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
    for u in updates:
        udate = u["update_date"]
        if cutoff <= udate <= as_of:
            eid = int(u["employee_id"])
            cur = latest.get(eid)
            if cur is None or (udate, u["id"]) >= (cur["update_date"], cur["id"]):
                latest[eid] = u
    if len(latest) <= 1:
        return latest
    # Sort only the small per-employee map (<= number of employees) by employee_id
    # so circular dependency ordering stays deterministic and invariant to which
    # employee submitted the more recent update in the window.
    return dict(sorted(latest.items(), key=lambda kv: kv[0]))


def _subject_for(item: str, mention: people.Mention, names: dict[int, str]) -> str:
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
    latest_by_emp: dict[int, dict[str, Any]] | None = None,
) -> tuple[dict[tuple[int, int], list[dict[str, Any]]], dict[tuple[int, str], dict[str, Any]]]:
    if latest_by_emp is not None:
        latest = latest_by_emp
    else:
        if not updates:
            return {}, {}
        as_of = as_of or max(u["update_date"] for u in updates)
        latest = _latest_in_window(updates, as_of, window_days)
    if not latest:
        return {}, {}
    resolved: dict[tuple[int, int], list[dict[str, Any]]] = defaultdict(list)
    ambiguous: dict[tuple[int, str], dict[str, Any]] = {}
    for emp_id, u in latest.items():
        for item in list(u.get("blockers", [])) + list(u.get("dependencies", [])):
            for m in people.resolve(item, names, emp_id, aliases):
                ev: dict[str, Any] = {
                    "update_id": u["id"],
                    "employee": names[emp_id],
                    "update_date": u["update_date"],
                    "quote": item,
                    "subject": _subject_for(item, m, names),
                }
                if u.get("call_id") is not None:
                    ev["call_id"] = u["call_id"]
                if m.ambiguous:
                    entry = ambiguous.setdefault((emp_id, m.text.lower()), {"candidates": m.candidates, "evidence": []})
                    entry["evidence"].append(ev)
                else:
                    resolved[(emp_id, m.employee_id)].append(ev)  # type: ignore[index]
    return dict(resolved), ambiguous


def _unique(items: list[dict[str, Any]]) -> list[dict[str, Any]]:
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
    latest_by_emp: dict[int, dict[str, Any]] | None = None,
) -> list[dict[str, Any]]:
    resolved, ambiguous = edges(
        updates, names, as_of, window_days, aliases, latest_by_emp=latest_by_emp
    )
    results: list[dict[str, Any]] = []
    seen: set[tuple[int, int]] = set()
    for (a, b), forward in resolved.items():
        pair = (min(a, b), max(a, b))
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
    latest_by_emp: dict[int, dict[str, Any]] | None = None,
) -> dict[str, Any]:
    resolved, _ = edges(
        updates, names, as_of, window_days, aliases, latest_by_emp=latest_by_emp
    )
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
