"""Pure per-clause commitment matching (PRD 5.1, FR-05).

Reported completion is stored as `reported_done` and never auto-verified (CLAUDE.md rule 4).
"""
from __future__ import annotations

import re
from dataclasses import dataclass, field
from typing import Any

from ..schemas import ExtractedUpdate
from .extraction import COMPLETE, NOT_DONE, PARTIAL, is_blocker, sentences
from .text import overlap, tokens

MATCH_THRESHOLD = 0.5
MATCH_NOISE = frozenset(
    ["finish", "finished", "finishing", "complete", "completed", "completing", "done", "build", "built", "building", "write", "wrote", "writing", "written", "fix", "fixed", "fixing", "ship", "shipped", "make", "made", "start", "started", "continue", "continued", "continuing", "progress", "implement", "implemented", "implementing", "work", "worked", "also", "then", "still", "able"]
)
CLAUSE_SPLIT = re.compile(
    r"\s*(?:,\s*(?:but|and|while|whereas|however)?\s*|\s+but\s+|\s+and\s+|\s+while\s+|\s+whereas\s+|\s+however,?\s+)",
    re.IGNORECASE,
)
PRECEDENCE = {"blocked": 0, "not_completed": 1, "in_progress": 2, "completed": 3}


def match_tokens(text: str) -> frozenset[str]:
    return frozenset(t for t in tokens(text) if t not in MATCH_NOISE)


def _cue(clause: str) -> str | None:
    if NOT_DONE.search(clause):
        return "not_completed"
    if is_blocker(clause):
        return "blocked"
    if PARTIAL.search(clause):
        return "in_progress"
    if COMPLETE.search(clause):
        return "completed"
    return None


@dataclass
class Clause:
    text: str
    cue: str | None
    toks: frozenset[str]
    blocker: str | None = None


@dataclass
class FollowupResult:
    changed: list[dict[str, Any]] = field(default_factory=list)
    ambiguous: bool = False
    notes: list[str] = field(default_factory=list)


def _clauses(ext: ExtractedUpdate) -> list[Clause]:
    out: list[Clause] = []
    default = ext.previous_commitment_status if ext.previous_commitment_status != "unknown" else None

    def add(text: str, default_cue: str | None, blocker: str | None = None) -> None:
        for sentence in sentences(text):
            inherited = default_cue
            for part in CLAUSE_SPLIT.split(sentence):
                part = part.strip(" .")
                if not part:
                    continue
                cue = _cue(part) or inherited
                inherited = cue
                if blocker:
                    out.append(Clause(part, "blocked", match_tokens(part), blocker))
                else:
                    out.append(Clause(part, cue, match_tokens(part), part if cue == "blocked" else None))

    if ext.yesterday_update:
        add(ext.yesterday_update, default)
    for b in ext.blockers:
        add(b, "blocked", blocker=b)
    if ext.today_plan:
        for sentence in sentences(ext.today_plan):
            if PARTIAL.search(sentence) or re.search(r"\b(continue|continuing|keep working)\b", sentence, re.IGNORECASE):
                out.append(Clause(sentence, "in_progress", match_tokens(sentence)))
    return out


def transition(cue: str, blocker: str | None, current: str) -> tuple[str, bool, str | None]:
    if cue == "completed":
        return "reported_done", True, None
    if cue == "blocked":
        return "in_progress", False, blocker
    if cue == "in_progress":
        return "in_progress", False, blocker
    if cue == "not_completed":
        return ("in_progress" if blocker else "open"), False, blocker
    return current, False, blocker


def plan_followup(open_commitments: list[dict[str, Any]], ext: ExtractedUpdate) -> FollowupResult:
    """Pure matching step: which open commitment moves to what, and why."""
    result = FollowupResult()
    if not open_commitments:
        return result
    clauses = [c for c in _clauses(ext) if c.cue]
    commit_toks = {int(r["id"]): match_tokens(str(r["description"])) for r in open_commitments}
    best: dict[int, tuple[float, Clause]] = {}

    for clause in clauses:
        if not clause.toks:
            continue
        scores = {cid: overlap(clause.toks, ct) for cid, ct in commit_toks.items()}
        top = max(scores.values())
        if top < MATCH_THRESHOLD:
            continue
        winners = [cid for cid, s in scores.items() if s >= top - 1e-9]
        if len(winners) > 1:
            result.ambiguous = True
            result.notes.append(f"“{clause.text}” matches {len(winners)} open commitments equally; none changed.")
            continue
        cid = winners[0]
        prev = best.get(cid)
        if prev is None or PRECEDENCE[clause.cue] < PRECEDENCE[prev[1].cue]:  # type: ignore[index]
            best[cid] = (top, clause)

    if best:
        for row in open_commitments:
            cid = int(row["id"])
            hit = best.get(cid)
            if hit:
                new_status, reported_done, new_blocker = transition(
                    hit[1].cue or "", hit[1].blocker, str(row.get("status", "open"))
                )
                result.changed.append(
                    {
                        "commitment_id": cid,
                        "description": row["description"],
                        "cue": hit[1].cue,
                        "clause": hit[1].text,
                        "new_status": new_status,
                        "reported_done": reported_done,
                        "blocker": new_blocker,
                    }
                )
        return result

    status = ext.previous_commitment_status
    topical = any(c.toks for c in clauses if c.cue == "completed")
    first_blocker = ext.blockers[0] if ext.blockers else None
    if len(open_commitments) == 1 and status != "unknown" and not (status == "completed" and topical):
        row = open_commitments[0]
        new_status, reported_done, new_blocker = transition(status, first_blocker, str(row.get("status", "open")))
        result.changed.append(
            {
                "commitment_id": int(row["id"]),
                "description": row["description"],
                "cue": status,
                "clause": "answer to the direct follow-up question",
                "new_status": new_status,
                "reported_done": reported_done,
                "blocker": new_blocker,
            }
        )
    elif len(open_commitments) == 1 and status == "unknown" and first_blocker:
        row = open_commitments[0]
        new_status, reported_done, new_blocker = transition("blocked", first_blocker, str(row.get("status", "open")))
        result.changed.append(
            {
                "commitment_id": int(row["id"]),
                "description": row["description"],
                "cue": "blocked",
                "clause": first_blocker,
                "new_status": new_status,
                "reported_done": reported_done,
                "blocker": new_blocker,
            }
        )
    elif status != "unknown" or ext.blockers:
        result.ambiguous = True
        result.notes.append(
            f"Follow-up reported '{status}' but did not name a specific open commitment; "
            "commitments left unchanged for review."
        )
    return result
