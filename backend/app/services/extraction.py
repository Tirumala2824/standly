"""Transcript -> structured update (FR-04).

Pipeline, in order (each step validated against ExtractedUpdate; any failure falls through):
  1. Deterministic preprocessing: keep the engineer's turns, drop agent questions, redact PII.
  2. Bolna post-call `extracted_data`, when the agent has the `standup` extraction category.
  3. An optional LLM callable (JSON out).
  4. Rules. Always available offline; also the fallback for 2 and 3.
Model output is held to rule 2: a dependency on a teammate must be backed by a blocker naming them.
"""
from __future__ import annotations

import json
import logging
import re
from collections.abc import Callable
from datetime import date, timedelta
from typing import Literal

from ..schemas import ExtractedUpdate
from . import people, privacy
from .text import dedupe

COMPLETE = re.compile(r"\b(completed|finished|done|wrapped up|shipped|merged)\b", re.IGNORECASE)
NOT_DONE = re.compile(
    r"\b(not yet|didn'?t|did not|couldn'?t|could not|haven'?t|have not|not completed|not finished|unable to finish)\b",
    re.IGNORECASE,
)
PARTIAL = re.compile(r"\b(in progress|partially|still working|halfway|almost there)\b", re.IGNORECASE)
# "need <thing>" blocks; "need to <verb>" is a plan ("I need to finish the docs" is not a blocker).
BLOCKER = re.compile(
    r"\b(blocked|blocker|waiting|wait for|pending|can'?t|cannot|unable|need(?:s|ing)?(?!\s+to\b)|missing|stuck|depend\w*)\b",
    re.IGNORECASE,
)
# Spans that *deny* a blocker. They are removed before BLOCKER is tested, so "I'm not blocked on
# anything" or "nothing is pending from my side" is not stored as a blocker. Commas end a span,
# so "not ready, waiting for credentials" still counts.
NEGATED = re.compile(
    r"\b(?:no|not|nothing|none|never|zero|without any|don'?t have any|do not have any|isn'?t|aren'?t)\s+"
    r"(?:\w+\s+){0,2}?(?:blocked|blockers?|blocking|pending|stuck|waiting|dependenc(?:y|ies)|issues?)\b"
    r"|\bcan'?t wait to\b",
    re.IGNORECASE,
)
PLAN = re.compile(
    r"\b(plan|planning|will|going to|next|working on|i'?ll|needs? to|ha(?:ve|s) to|must|i can(?!'?t|not))\b"
    r"|\bby\s+(?:\d{1,2}(?::\d{2})?\s*(?:am|pm)|noon|today|tomorrow|eod|end of (?:the )?day)\b",
    re.IGNORECASE,
)
# Handing something to a teammate: a promise, not a dependency of the speaker on them.
HANDOFF = re.compile(r"\b(share|send|give|deliver|provide|hand over|publish|walk \w+ through)\b", re.IGNORECASE)
DATE = re.compile(r"\b(\d{4}-\d{2}-\d{2})\b")
RELATIVE_DUE = re.compile(r"\bby\s+(today|tonight|eod|end of (?:the )?day|tomorrow|noon|\d{1,2}(?::\d{2})?\s*(?:am|pm))\b", re.IGNORECASE)
SPLIT = re.compile(r"(?<=[.!?])\s+|[\n;]+")
LABEL = re.compile(r"^\s*(user|employee|engineer)\s*:\s*", re.IGNORECASE)
ASSISTANT = re.compile(r"^\s*(assistant|agent|standly|ai)\s*:", re.IGNORECASE)
# Strips the lead-in so the remainder reads as the dependency's subject, e.g. "frontend API requirements".
LEAD = re.compile(
    r"^(i'?m |i am |i |we'?re |we are |we )?(still )?(waiting (on|for)|blocked (on|by)|need(ing|s)?|depend(ing|s)? on)\s+(for\s+|on\s+)?(the\s+)?",
    re.IGNORECASE,
)
SUBJECT_PREFIX = re.compile(r"^(?:for|on|from|about|of)\s+(?:the\s+)?", re.IGNORECASE)
SUBJECT_TAIL = re.compile(
    r"\s+(?:before|so that|so i|so we|because|since|until|which|to (?:finish|complete|start|continue|unblock))\b.*$",
    re.IGNORECASE,
)

LLMFn = Callable[[str, str], str]


def user_text(transcript: str) -> str:
    """Keep only the employee's turns. Unlabelled transcripts are kept minus assistant lines."""
    lines = [line for line in transcript.splitlines() if line.strip()]
    labelled = [LABEL.sub("", line) for line in lines if LABEL.match(line)]
    if labelled:
        return " ".join(labelled)
    return " ".join(line for line in lines if not ASSISTANT.match(line))


def sentences(text: str) -> list[str]:
    parts = [p.strip(" -•*\t") for p in SPLIT.split(text)]
    # Questions come from the agent; drop them even if the transcript is unlabelled.
    return [p for p in parts if p and not p.endswith("?")]


_sentences = sentences  # backwards-compatible name


def is_blocker(sentence: str) -> bool:
    return bool(BLOCKER.search(NEGATED.sub(" ", sentence)))


def _subject(sentence: str, mentions: list[people.Mention]) -> str:
    core = LEAD.sub("", sentence.strip())
    core = people.strip_mentions(core, mentions)
    core = SUBJECT_PREFIX.sub("", core.strip())
    core = SUBJECT_TAIL.sub("", core)
    return core.strip(" .,'\"")


def _relative_due(text: str, today: str | None) -> str | None:
    if not today:
        return None
    m = RELATIVE_DUE.search(text)
    if not m:
        return None
    base = date.fromisoformat(today)
    return (base + timedelta(days=1 if m.group(1).lower() == "tomorrow" else 0)).isoformat()


def _people(known_names: list[str], employee_name: str, roster: dict[int, str] | None) -> tuple[dict[int, str], int | None]:
    if roster:
        speaker = next((i for i, n in roster.items() if n.lower() == employee_name.lower()), None)
        return roster, speaker
    names = {i: n for i, n in enumerate(dedupe([employee_name, *known_names]))}
    return names, 0


def extract_rules(
    transcript: str,
    employee_name: str,
    known_names: list[str],
    *,
    roster: dict[int, str] | None = None,
    aliases: list[tuple[str, int, int | None]] | None = None,
    today: str | None = None,
) -> ExtractedUpdate:
    text = user_text(transcript)
    parts = sentences(text)
    names, speaker = _people(known_names, employee_name, roster)
    matcher = people.PersonMatcher(names, aliases)

    status: Literal["completed", "in_progress", "not_completed", "unknown"] = "unknown"
    if any(NOT_DONE.search(s) for s in parts):
        status = "not_completed"
    elif any(PARTIAL.search(s) for s in parts):
        status = "in_progress"
    elif any(COMPLETE.search(s) for s in parts):
        status = "completed"

    yesterday: list[str] = []
    plan: list[str] = []
    blockers: list[str] = []
    deps: list[str] = []
    uncertain: list[str] = []

    for s in parts:
        mentions = matcher.resolve(s, speaker)
        blocking = is_blocker(s)
        past = bool(COMPLETE.search(s) or NOT_DONE.search(s) or PARTIAL.search(s))
        future = bool(PLAN.search(s))

        if blocking:
            blockers.append(s)
            subject = _subject(s, mentions)
            # A name only becomes a dependency inside a blocking sentence (PRD 5.2: don't assume mentions).
            for m in mentions:
                if m.ambiguous:
                    options = " or ".join(names[c] for c in m.candidates)
                    uncertain.append(f"{m.text} (ambiguous: {options}) - {subject or s[:80]}")
                elif m.employee_id is not None:
                    who = names[m.employee_id]
                    deps.append(f"{who} - {subject}" if subject else who)
        else:
            handoff = bool(HANDOFF.search(s))
            for m in mentions:
                if handoff:
                    continue  # "I'll share X with Priya" is a promise to her, not a dependency on her
                who = names[m.employee_id] if m.employee_id is not None else m.text
                uncertain.append(f"{who} mentioned without blocking context: {s[:120]}")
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
        expected_date=expected[0] if expected else _relative_due(" ".join(plan), today),
    )


FIELDS = (
    "yesterday_update", "previous_commitment_status", "today_plan", "blockers",
    "dependencies", "uncertain_dependencies", "expected_date", "notes",
)
LIST_FIELDS = frozenset({"blockers", "dependencies", "uncertain_dependencies"})
EMPTY = frozenset({"", "none", "n/a", "na", "null", "nil", "no", "nothing", "-", "no blockers"})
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
            out[name] = dedupe(privacy.redact(item) or "" for item in _as_list(raw))
        elif name == "previous_commitment_status":
            out[name] = _as_status(raw)
        elif name == "expected_date":
            out[name] = _as_iso_date(raw)
        else:
            text = str(raw).strip() if raw is not None else ""
            out[name] = None if text.lower() in EMPTY else privacy.redact(text)
    return out or None


def redact_update(ext: ExtractedUpdate) -> ExtractedUpdate:
    """Apply privacy.redact to free-text fields while preserving canonical names, status, and ISO dates."""
    return ext.model_copy(
        update={
            "yesterday_update": privacy.redact(ext.yesterday_update),
            "today_plan": privacy.redact(ext.today_plan),
            "notes": privacy.redact(ext.notes),
            "blockers": [privacy.redact(item) or "" for item in ext.blockers],
            "dependencies": [privacy.redact(item) or "" for item in ext.dependencies],
            "uncertain_dependencies": [privacy.redact(item) or "" for item in ext.uncertain_dependencies],
        }
    )


def _enforce_dependency_rule(
    ext: ExtractedUpdate,
    known_names: list[str],
    roster: dict[int, str] | None = None,
    aliases: list[tuple[str, int, int | None]] | None = None,
) -> ExtractedUpdate:
    """Rule 2 for model output: a dependency on a teammate needs a blocker that names the same person.

    Rules extraction already works this way; Bolna/LLM output is held to the same standard and
    names are normalised to the canonical full name. Anything else is kept only as an uncertain link.
    """
    names, speaker = _people(known_names, ext.employee_name, roster)
    matcher = people.PersonMatcher(names, aliases)
    blocked_ids = {
        m.employee_id for b in ext.blockers for m in matcher.resolve(b, speaker) if not m.ambiguous
    }
    kept: list[str] = []
    uncertain = list(ext.uncertain_dependencies)
    for dep in ext.dependencies:
        mentions = matcher.resolve(dep, speaker)
        resolved = [m for m in mentions if not m.ambiguous]
        if any(m.ambiguous for m in mentions):
            uncertain.append(f"{dep} (person is ambiguous)")
        elif resolved and all(m.employee_id in blocked_ids for m in resolved):
            subject = people.strip_mentions(dep, resolved).strip(" -:.,")
            for m in resolved:
                if m.employee_id is not None:
                    kept.append(f"{names[m.employee_id]} - {subject}" if subject else names[m.employee_id])
        elif not mentions:
            kept.append(dep)  # an external dependency ("vendor sandbox keys"), not a teammate
        else:
            uncertain.append(f"{dep} (named without a blocking statement)")
    return ext.model_copy(update={"dependencies": dedupe(kept), "uncertain_dependencies": dedupe(uncertain)})


def extract_update(
    transcript: str,
    employee_name: str,
    known_names: list[str],
    llm: LLMFn | None = None,
    structured: dict | None = None,
    *,
    roster: dict[int, str] | None = None,
    aliases: list[tuple[str, int, int | None]] | None = None,
    today: str | None = None,
) -> tuple[ExtractedUpdate, str]:
    """Return (update, method), method in {'bolna', 'llm', 'rules'}.

    Order: Bolna's post-call extraction (already paid for), then an optional LLM callable, then rules.
    Model output must validate against ExtractedUpdate and passes the rule-2 dependency check.
    """
    if structured:
        try:
            ext = ExtractedUpdate.model_validate({**structured, "employee_name": employee_name})
            ext = redact_update(ext)
            return _enforce_dependency_rule(ext, known_names, roster, aliases), "bolna"
        except ValueError:  # pydantic ValidationError subclasses ValueError
            pass
    if llm is not None:
        try:
            raw = llm(transcript, employee_name)
            ext = ExtractedUpdate.model_validate(json.loads(raw))
            ext = redact_update(ext)
            return _enforce_dependency_rule(ext, known_names, roster, aliases), "llm"
        except Exception:
            logging.getLogger(__name__).debug("LLM extraction failed; falling back to rules", exc_info=True)
    ext = extract_rules(transcript, employee_name, known_names, roster=roster, aliases=aliases, today=today)
    return redact_update(ext), "rules"
