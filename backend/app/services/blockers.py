"""Recurring blocker detection (PRD 5.3, FR-07).

Blockers are clustered per employee by topical overlap (not exact text), so
"Waiting for test credentials" and "Credentials still pending" count as one blocker.
"""
from __future__ import annotations

from collections import defaultdict
from typing import Any

from .text import overlap, tokens

CLUSTER_THRESHOLD = 0.5


def recurring(
    updates: list[dict[str, Any]],
    names: dict[int, str],
    min_days: int = 2,
) -> list[dict[str, Any]]:
    """`updates` rows need: id, employee_id, update_date, blockers (list)."""
    if not updates:
        return []
    latest_date = max(u["update_date"] for u in updates)

    by_employee: dict[int, list[tuple[str, int, str, frozenset[str]]]] = defaultdict(list)
    for u in sorted(updates, key=lambda r: (r["update_date"], r["id"])):
        for text in u["blockers"]:
            toks = tokens(text)
            if toks:
                by_employee[u["employee_id"]].append((u["update_date"], u["id"], text, toks))

    out: list[dict[str, Any]] = []
    for emp_id, items in by_employee.items():
        clusters: list[dict[str, Any]] = []
        for item in items:
            for cluster in clusters:
                # Compare against the cluster's seed tokens so clusters do not chain together.
                if overlap(cluster["seed"], item[3]) >= CLUSTER_THRESHOLD:
                    cluster["items"].append(item)
                    break
            else:
                clusters.append({"seed": item[3], "items": [item]})

        for cluster in clusters:
            dates = sorted({i[0] for i in cluster["items"]})
            if len(dates) < min_days:
                continue
            out.append(
                {
                    "employee_id": emp_id,
                    "employee": names[emp_id],
                    "blocker": cluster["items"][0][2],
                    "days_reported": len(dates),
                    "first_seen": dates[0],
                    "last_seen": dates[-1],
                    "unresolved": dates[-1] == latest_date,
                    "update_ids": [i[1] for i in cluster["items"]],
                    "severity": "high" if len(dates) >= 3 else "medium",
                }
            )
    return out
