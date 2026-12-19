"""Cross-employee dependency detection (PRD 5.2, FR-06).

Only blocker/dependency items are considered. A mention in ordinary text is never an edge.
A circular dependency needs a mutual reference inside the window; one-way references are
returned as `uncertain` for human review.
"""
from __future__ import annotations

import re
from collections import defaultdict
from datetime import date, timedelta
from typing import Any

WINDOW_DAYS = 3


def detect(
    updates: list[dict[str, Any]],
    names: dict[int, str],
    as_of: str | None = None,
    window_days: int = WINDOW_DAYS,
) -> list[dict[str, Any]]:
    """`updates` rows need: id, employee_id, update_date, blockers (list), dependencies (list)."""
    if not updates:
        return []
    as_of = as_of or max(u["update_date"] for u in updates)
    cutoff = (date.fromisoformat(as_of) - timedelta(days=window_days)).isoformat()

    # Latest update per employee inside the window represents their current state.
    latest: dict[int, dict[str, Any]] = {}
    for u in sorted(updates, key=lambda r: (r["update_date"], r["id"])):
        if cutoff <= u["update_date"] <= as_of:
            latest[u["employee_id"]] = u

    edges: dict[tuple[int, int], list[dict[str, Any]]] = defaultdict(list)
    for emp_id, u in latest.items():
        for item in list(u["blockers"]) + list(u["dependencies"]):
            for tgt_id, tgt_name in names.items():
                if tgt_id == emp_id:
                    continue
                first = tgt_name.split()[0]
                if re.search(rf"\b{re.escape(first)}\b", item, re.I):
                    edges[(emp_id, tgt_id)].append(
                        {"update_id": u["id"], "employee": names[emp_id], "update_date": u["update_date"], "quote": item}
                    )

    def unique(items: list[dict[str, Any]]) -> list[dict[str, Any]]:
        # Cite each source update once, keeping the first quote, even if it names the other person twice.
        keys: set[int] = set()
        out: list[dict[str, Any]] = []
        for it in items:
            k = it["update_id"]
            if k not in keys:
                keys.add(k)
                out.append(it)
        return out

    results: list[dict[str, Any]] = []
    seen: set[tuple[int, int]] = set()
    for (a, b), forward in edges.items():
        pair = tuple(sorted((a, b)))
        if pair in seen:
            continue
        seen.add(pair)
        backward = edges.get((b, a))
        if backward:
            results.append(
                {
                    "kind": "circular_dependency",
                    "status": "potential",
                    "severity": "high",
                    "employees": [names[a], names[b]],
                    "title": f"Potential dependency conflict: {names[a]} and {names[b]}",
                    "body": (
                        f"{names[a]} and {names[b]} are each waiting on the other. "
                        "This may delay the work they share."
                    ),
                    "evidence": unique(forward + backward),
                    "recommended_action": f"Tech Lead should coordinate the shared work between {names[a]} and {names[b]}.",
                }
            )
        else:
            results.append(
                {
                    "kind": "one_way_dependency",
                    "status": "uncertain",
                    "severity": "low",
                    "employees": [names[a], names[b]],
                    "title": f"Possible dependency: {names[a]} on {names[b]}",
                    "body": "One direction only. Flagged for review, not confirmed as a dependency.",
                    "evidence": unique(forward),
                    "recommended_action": f"Confirm with {names[a]} whether they depend on {names[b]}.",
                }
            )
    return results
