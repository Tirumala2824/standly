"""Recurring blocker detection (PRD 5.3, FR-07).

Blockers are clustered per employee by topical overlap (not exact text), so
"Waiting for test credentials" and "Credentials still pending" count as one blocker.

A cluster is *unresolved* when it appears in that employee's own latest update. Judging it
against the newest update from anyone would hide a blocker every morning until that person
has been called again.
"""
from __future__ import annotations

from collections import defaultdict
from datetime import date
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
    latest_by_emp: dict[int, str] = {}
    for u in updates:
        latest_by_emp[u["employee_id"]] = max(latest_by_emp.get(u["employee_id"], ""), u["update_date"])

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
            span = (date.fromisoformat(dates[-1]) - date.fromisoformat(dates[0])).days + 1
            out.append(
                {
                    "employee_id": emp_id,
                    "employee": names[emp_id],
                    "blocker": cluster["items"][0][2],
                    "latest_wording": cluster["items"][-1][2],
                    "days_reported": len(dates),
                    "span_days": span,
                    "first_seen": dates[0],
                    "last_seen": dates[-1],
                    "unresolved": dates[-1] == latest_by_emp.get(emp_id),
                    "update_ids": [i[1] for i in cluster["items"]],
                    "first_update_id": cluster["items"][0][1],
                    "quotes": [(i[1], i[2]) for i in cluster["items"]],
                    "severity": "high" if len(dates) >= 3 else "medium",
                }
            )
    return out
