"""Transcript -> structured update (FR-04).

Rules run first and always work offline. An optional LLM callable may be supplied;
its JSON output is validated against ExtractedUpdate and falls back to rules on any failure.
"""
from __future__ import annotations

import json
import re
from collections.abc import Callable

from ..schemas import ExtractedUpdate
from .text import dedupe

COMPLETE = re.compile(r"\b(completed|finished|done|wrapped up|shipped|merged)\b", re.I)
NOT_DONE = re.compile(
    r"\b(not yet|didn'?t|did not|couldn'?t|could not|haven'?t|have not|not completed|not finished|unable to finish)\b",
    re.I,
)
PARTIAL = re.compile(r"\b(in progress|partially|still working|halfway|almost there)\b", re.I)
BLOCKER = re.compile(
    r"\b(blocked|blocker|waiting|wait for|pending|can'?t|cannot|unable|need|needs|needing|missing|stuck|depend\w*)\b",
    re.I,
)
PLAN = re.compile(r"\b(plan|planning|will|going to|next|working on|i'?ll)\b", re.I)
DATE = re.compile(r"\b(\d{4}-\d{2}-\d{2})\b")
SPLIT = re.compile(r"(?<=[.!?])\s+|[\n;]+")
LABEL = re.compile(r"^\s*(user|employee|engineer)\s*:\s*", re.I)
ASSISTANT = re.compile(r"^\s*(assistant|agent|standly|ai)\s*:", re.I)
# Strips the lead-in so the remainder reads as the dependency's subject, e.g. "frontend API requirements".
LEAD = re.compile(
    r"^(i'?m |i am )?(still )?(waiting (on|for)|blocked (on|by)|need(ing|s)?|depend(ing|s)? on)\s+(for\s+|on\s+)?(the\s+)?",
    re.I,
)

LLMFn = Callable[[str, str], str]


def user_text(transcript: str) -> str:
    """Keep only the employee's turns. Unlabelled transcripts are kept minus assistant lines."""
    lines = [line for line in transcript.splitlines() if line.strip()]
    labelled = [LABEL.sub("", line) for line in lines if LABEL.match(line)]
    if labelled:
        return " ".join(labelled)
    return " ".join(line for line in lines if not ASSISTANT.match(line))


def _sentences(text: str) -> list[str]:
    parts = [p.strip(" -•*\t") for p in SPLIT.split(text)]
    # Questions come from the agent; drop them even if the transcript is unlabelled.
    return [p for p in parts if p and not p.endswith("?")]


def extract_rules(transcript: str, employee_name: str, known_names: list[str]) -> ExtractedUpdate:
    text = user_text(transcript)
    sentences = _sentences(text)
    others = [n for n in known_names if n.lower() != employee_name.lower()]

    status = "unknown"
    if any(NOT_DONE.search(s) for s in sentences):
        status = "not_completed"
    elif any(PARTIAL.search(s) for s in sentences):
        status = "in_progress"
    elif any(COMPLETE.search(s) for s in sentences):
        status = "completed"

    yesterday: list[str] = []
    plan: list[str] = []
    blockers: list[str] = []
    deps: list[str] = []
    uncertain: list[str] = []

    for s in sentences:
        # A name only becomes a dependency inside a blocking sentence (PRD 5.2: don't assume mentions).
        mentioned = [n for n in others if re.search(rf"\b{re.escape(n.split()[0])}\b", s, re.I)]
        is_blocker = bool(BLOCKER.search(s))
        past = bool(COMPLETE.search(s) or NOT_DONE.search(s) or PARTIAL.search(s))
        future = bool(PLAN.search(s))

        if is_blocker:
            blockers.append(s)
            for name in mentioned:
                first = name.split()[0]
                core = LEAD.sub("", s)
                core = re.sub(rf"\s*\b(from|by|on|with)?\s*{re.escape(first)}\b", "", core, flags=re.I)
                core = core.strip(" .,'\"")
                deps.append(f"{first} - {core}" if core else first)
        else:
            if mentioned:
                uncertain.append(f"{mentioned[0].split()[0]} mentioned without blocking context: {s[:120]}")
            if past:
                yesterday.append(s)
            if future:
                plan.append(s)

    expected = DATE.findall(text)
    return ExtractedUpdate(
        employee_name=employee_name,
        yesterday_update=" ".join(dedupe(yesterday)) or None,
        previous_commitment_status=status,
        today_plan=" ".join(dedupe(plan)) or None,
        blockers=dedupe(blockers),
        dependencies=dedupe(deps),
        uncertain_dependencies=dedupe(uncertain),
        expected_date=expected[0] if expected else None,
    )


def extract_update(
    transcript: str,
    employee_name: str,
    known_names: list[str],
    llm: LLMFn | None = None,
) -> tuple[ExtractedUpdate, str]:
    """Return (update, method) where method is 'llm' or 'rules'."""
    if llm is not None:
        try:
            raw = llm(transcript, employee_name)
            return ExtractedUpdate.model_validate(json.loads(raw)), "llm"
        except Exception:  # noqa: BLE001 - any LLM/network/parse failure falls back to rules
            pass
    return extract_rules(transcript, employee_name, known_names), "rules"
