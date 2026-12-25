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
# "need <thing>" blocks; "need to <verb>" is a plan ("I need to finish the docs" is not a blocker).
BLOCKER = re.compile(
    r"\b(blocked|blocker|waiting|wait for|pending|can'?t|cannot|unable|need(?:s|ing)?(?!\s+to\b)|missing|stuck|depend\w*)\b",
    re.I,
)
PLAN = re.compile(r"\b(plan|planning|will|going to|next|working on|i'?ll|needs? to|ha(?:ve|s) to|must)\b", re.I)
DATE = re.compile(r"\b(\d{4}-\d{2}-\d{2})\b")
SPLIT = re.compile(r"(?<=[.!?])\s+|[\n;]+")
LABEL = re.compile(r"^\s*(user|employee|engineer)\s*:\s*", re.I)
ASSISTANT = re.compile(r"^\s*(assistant|agent|standly|ai)\s*:", re.I)
# Strips the lead-in so the remainder reads as the dependency's subject, e.g. "frontend API requirements".
LEAD = re.compile(
    r"^(i'?m |i am |i |we'?re |we are |we )?(still )?(waiting (on|for)|blocked (on|by)|need(ing|s)?|depend(ing|s)? on)\s+(for\s+|on\s+)?(the\s+)?",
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


FIELDS = (
    "yesterday_update", "previous_commitment_status", "today_plan", "blockers",
    "dependencies", "uncertain_dependencies", "expected_date", "notes",
)
LIST_FIELDS = frozenset({"blockers", "dependencies", "uncertain_dependencies"})
EMPTY = frozenset({"", "none", "n/a", "na", "null", "nil", "no", "nothing", "-"})
STATUS_ALIASES = {
    "done": "completed", "complete": "completed", "finished": "completed", "yes": "completed",
    "not_done": "not_completed", "incomplete": "not_completed", "no": "not_completed", "not_yet": "not_completed",
    "partial": "in_progress", "partially_done": "in_progress", "ongoing": "in_progress",
}


def _value(item: object) -> object:
    """Bolna wraps each extraction as {objective, subjective, confidence, ...}; prefer `objective`."""
    if isinstance(item, dict):
        obj = item.get("objective")
        return obj if obj not in (None, "", [], {}) else item.get("subjective")
    return item


def _as_list(value: object) -> list[str]:
    if value is None:
        return []
    items = value if isinstance(value, list) else re.split(r"[;\n]+", str(value))
    return dedupe(s for s in (str(i).strip() for i in items) if s.lower() not in EMPTY)


def _as_status(value: object) -> str:
    key = re.sub(r"[\s-]+", "_", str(value or "").strip().lower())
    key = STATUS_ALIASES.get(key, key)
    return key if key in ("completed", "in_progress", "not_completed") else "unknown"


def _as_iso_date(value: object) -> str | None:
    text = str(value or "").strip()
    return text if DATE.fullmatch(text) else None


def from_bolna(extracted_data: object, category: str = "standup") -> dict | None:
    """Flatten Bolna's post-call `extracted_data` (category -> extraction -> value) into our fields.

    Configure the Bolna agent with an extraction category (default "standup") whose extraction
    names match FIELDS. Returns None when nothing usable is present, so callers fall back to rules.
    Values are coerced leniently (an odd date or status is dropped, not fatal); the final shape is
    still validated against ExtractedUpdate by extract_update().
    """
    if not isinstance(extracted_data, dict):
        return None
    source = extracted_data.get(category)
    if not isinstance(source, dict):
        source = extracted_data  # tolerate a flat {field: value} payload
    out: dict = {}
    for name in FIELDS:
        if name not in source:
            continue
        raw = _value(source[name])
        if name in LIST_FIELDS:
            out[name] = _as_list(raw)
        elif name == "previous_commitment_status":
            out[name] = _as_status(raw)
        elif name == "expected_date":
            out[name] = _as_iso_date(raw)
        else:
            text = str(raw).strip() if raw is not None else ""
            out[name] = None if text.lower() in EMPTY else text
    return out or None


def _enforce_dependency_rule(ext: ExtractedUpdate, known_names: list[str]) -> ExtractedUpdate:
    """Rule 2 for model output: a dependency on a teammate needs a blocker that names them.

    Rules extraction already works this way; LLM output is held to the same standard. Anything
    else is kept, but only as an uncertain link for human review.
    """
    firsts = [n.split()[0] for n in known_names if n.lower() != ext.employee_name.lower()]
    kept: list[str] = []
    uncertain = list(ext.uncertain_dependencies)
    for dep in ext.dependencies:
        named = [f for f in firsts if re.search(rf"\b{re.escape(f)}\b", dep, re.I)]
        backed = all(any(re.search(rf"\b{re.escape(f)}\b", b, re.I) for b in ext.blockers) for f in named)
        if backed:
            kept.append(dep)
        else:
            uncertain.append(f"{dep} (named without a blocking statement)")
    return ext.model_copy(update={"dependencies": kept, "uncertain_dependencies": dedupe(uncertain)})


def extract_update(
    transcript: str,
    employee_name: str,
    known_names: list[str],
    llm: LLMFn | None = None,
    structured: dict | None = None,
) -> tuple[ExtractedUpdate, str]:
    """Return (update, method), method in {'bolna', 'llm', 'rules'}.

    Order: Bolna's post-call extraction (already paid for), then an optional LLM callable, then rules.
    Model output must validate against ExtractedUpdate and passes the rule-2 dependency check.
    """
    if structured:
        try:
            ext = ExtractedUpdate.model_validate({**structured, "employee_name": employee_name})
            return _enforce_dependency_rule(ext, known_names), "bolna"
        except ValueError:  # pydantic ValidationError subclasses ValueError
            pass
    if llm is not None:
        try:
            raw = llm(transcript, employee_name)
            ext = ExtractedUpdate.model_validate(json.loads(raw))
            return _enforce_dependency_rule(ext, known_names), "llm"
        except Exception:  # noqa: BLE001 - any LLM/network/parse failure falls back to rules
            pass
    return extract_rules(transcript, employee_name, known_names), "rules"
