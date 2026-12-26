"""Recurring blocker detection (PRD 5.3, FR-07)."""
from __future__ import annotations

from collections import defaultdict
from datetime import date
from typing import Any

from .text import overlap, tokens

CLUSTER_THRESHOLD = 0.5


def _is_sorted_by_date_id(updates: list[dict[str, Any]]) -> bool:
    for idx in range(len(updates) - 1):
        cur = updates[idx]
        nxt = updates[idx + 1]
        if (cur["update_date"], cur["id"]) > (nxt["update_date"], nxt["id"]):
            return False
    return True


def recurring(
    updates: list[dict[str, Any]],
    names: dict[int, str],
    min_days: int = 2,
    already_sorted: bool = False,
) -> list[dict[str, Any]]:
    if not updates:
        return []
    ordered = (
        updates
        if already_sorted or _is_sorted_by_date_id(updates)
        else sorted(updates, key=lambda r: (r["update_date"], r["id"]))
    )

    latest_by_emp: dict[int, str] = {}
    by_employee: dict[int, list[tuple[str, int, str, frozenset[str], int | None]]] = defaultdict(list)
    for u in ordered:
        eid = int(u["employee_id"])
        udate = u["update_date"]
        latest_by_emp[eid] = udate
        raw_blockers = u.get("blockers")
        if not raw_blockers:
            continue
        uid = int(u["id"])
        call_id = u.get("call_id")
        for text in raw_blockers:
            toks = tokens(text)
            if toks:
                by_employee[eid].append((udate, uid, text, toks, call_id))

    out: list[dict[str, Any]] = []
    for emp_id, items in by_employee.items():
        clusters: list[dict[str, Any]] = []
        for item in items:
            for cluster in clusters:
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
            quotes = [
                (
                    {"update_id": i[1], "call_id": i[4], "quote": i[2]}
                    if i[4] is not None
                    else {"update_id": i[1], "quote": i[2]}
                )
                for i in cluster["items"]
            ]
            out.append(
                {
                    "employee_id": emp_id,
                    "employee": names.get(emp_id, f"Employee {emp_id}"),
                    "blocker": cluster["items"][0][2],
                    "latest_wording": cluster["items"][-1][2],
                    "days_reported": len(dates),
                    "span_days": span,
                    "first_seen": dates[0],
                    "last_seen": dates[-1],
                    "unresolved": dates[-1] == latest_by_emp.get(emp_id),
                    "update_ids": [i[1] for i in cluster["items"]],
                    "first_update_id": cluster["items"][0][1],
                    "quotes": quotes,
                    "severity": "high" if len(dates) >= 3 else "medium",
                }
            )
    return out
