"""Transcript -> structured update (FR-04).

Pipeline: PII redaction -> Bolna post-call extracted_data -> optional LLM -> deterministic rules fallback.
Enforces rule 2: a dependency on a teammate must be backed by a blocker naming them.
"""
from __future__ import annotations

import inspect
import json
import logging
import re
from collections.abc import Awaitable, Callable
from datetime import date, timedelta

from pydantic import ValidationError

from ..providers.base import ProviderError
from ..schemas import CommitmentStatus, ExtractedUpdate
from . import people
from .text import dedupe

logger = logging.getLogger("standly.ai.extraction")

COMPLETE = re.compile(r"\b(completed|finished|done|wrapped up|shipped|merged)\b", re.IGNORECASE)
NOT_DONE = re.compile(
    r"\b(not yet|didn'?t|did not|couldn'?t|could not|haven'?t|have not|not completed|not finished|unable to finish)\b",
    re.IGNORECASE,
)
PARTIAL = re.compile(r"\b(in progress|partially|still working|halfway|almost there)\b", re.IGNORECASE)
BLOCKER = re.compile(
    r"\b(blocked|blocker|waiting|wait for|pending|can'?t|cannot|unable|need(?:s|ing)?(?!\s+to\b)|missing|stuck|depend\w*)\b",
    re.IGNORECASE,
)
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
HANDOFF = re.compile(r"\b(share|send|give|deliver|provide|hand over|publish|walk \w+ through)\b", re.IGNORECASE)
DATE = re.compile(r"\b(\d{4}-\d{2}-\d{2})\b")
RELATIVE_DUE = re.compile(
    r"\bby\s+(today|tonight|eod|end of (?:the )?day|tomorrow|noon|\d{1,2}(?::\d{2})?\s*(?:am|pm))\b", re.IGNORECASE
)
SPLIT = re.compile(r"(?<=[.!?])\s+|[\n;]+")
LABEL = re.compile(r"^\s*(user|employee|engineer)\s*:\s*", re.IGNORECASE)
ASSISTANT = re.compile(r"^\s*(assistant|agent|standly|ai)\s*:", re.IGNORECASE)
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
AsyncLLMFn = Callable[[str, str], Awaitable[str]]


def user_text(transcript: str) -> str:
    lines = [line for line in transcript.splitlines() if line.strip()]
    labelled = [LABEL.sub("", line) for line in lines if LABEL.match(line)]
    if labelled:
        return " ".join(labelled)
    return " ".join(line for line in lines if not ASSISTANT.match(line))


def sentences(text: str) -> list[str]:
    parts = [p.strip(" -•*\t") for p in SPLIT.split(text)]
    return [p for p in parts if p and not p.endswith("?")]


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


def _people(
    known_names: list[str], employee_name: str, roster: dict[int, str] | None
) -> tuple[dict[int, str], int | None]:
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

    status: CommitmentStatus = "unknown"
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
        mentions = people.resolve(s, names, speaker, aliases)
        blocking = is_blocker(s)
        past = bool(COMPLETE.search(s) or NOT_DONE.search(s) or PARTIAL.search(s))
        future = bool(PLAN.search(s))

        if blocking:
            blockers.append(s)
            subject = _subject(s, mentions)
            for m in mentions:
                if m.ambiguous:
                    options = " or ".join(names[c] for c in m.candidates)
                    uncertain.append(f"{m.text} (ambiguous: {options}) - {subject or s[:80]}")
                else:
                    who = names[m.employee_id]  # type: ignore[index]
                    deps.append(f"{who} - {subject}" if subject else who)
        else:
            handoff = bool(HANDOFF.search(s))
            for m in mentions:
                if handoff:
                    continue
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
    "yesterday_update",
    "previous_commitment_status",
    "today_plan",
    "blockers",
    "dependencies",
    "uncertain_dependencies",
    "expected_date",
    "notes",
)
LIST_FIELDS = frozenset({"blockers", "dependencies", "uncertain_dependencies"})
EMPTY = frozenset({"", "none", "n/a", "na", "null", "nil", "no", "nothing", "-", "no blockers"})
STATUS_ALIASES = {
    "done": "completed",
    "complete": "completed",
    "finished": "completed",
    "yes": "completed",
    "not_done": "not_completed",
    "incomplete": "not_completed",
    "no": "not_completed",
    "not_yet": "not_completed",
    "partial": "in_progress",
    "partially_done": "in_progress",
    "ongoing": "in_progress",
}


def _value(item: object) -> object:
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
    if not isinstance(extracted_data, dict):
        return None
    source = extracted_data.get(category)
    if not isinstance(source, dict):
        source = extracted_data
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


def _enforce_dependency_rule(
    ext: ExtractedUpdate,
    known_names: list[str],
    roster: dict[int, str] | None = None,
    aliases: list[tuple[str, int, int | None]] | None = None,
) -> ExtractedUpdate:
    names, speaker = _people(known_names, ext.employee_name, roster)
    blocked_ids = {
        m.employee_id for b in ext.blockers for m in people.resolve(b, names, speaker, aliases) if not m.ambiguous
    }
    kept: list[str] = []
    uncertain = list(ext.uncertain_dependencies)
    for dep in ext.dependencies:
        mentions = people.resolve(dep, names, speaker, aliases)
        resolved = [m for m in mentions if not m.ambiguous]
        if any(m.ambiguous for m in mentions):
            uncertain.append(f"{dep} (person is ambiguous)")
        elif resolved and all(m.employee_id in blocked_ids for m in resolved):
            subject = people.strip_mentions(dep, resolved).strip(" -:.,")
            for m in resolved:
                kept.append(f"{names[m.employee_id]} - {subject}" if subject else names[m.employee_id])  # type: ignore[index]
        elif not mentions:
            kept.append(dep)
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
    if structured:
        try:
            ext = ExtractedUpdate.model_validate({**structured, "employee_name": employee_name})
            return _enforce_dependency_rule(ext, known_names, roster, aliases), "bolna"
        except ValueError:
            pass
    if llm is not None:
        try:
            raw = llm(transcript, employee_name)
            ext = ExtractedUpdate.model_validate(json.loads(raw))
            return _enforce_dependency_rule(ext, known_names, roster, aliases), "llm"
        except ProviderError as exc:
            logger.warning("llm extraction failed, falling back to rules reason=%s", str(exc))
        except json.JSONDecodeError:
            logger.warning("llm extraction failed, falling back to rules reason=invalid_json")
        except ValidationError:
            logger.warning("llm extraction failed, falling back to rules reason=schema_validation_failed")
        except Exception as exc:  # noqa: BLE001
            logger.warning(
                "llm extraction failed, falling back to rules reason=%s",
                type(exc).__name__,
            )
    return extract_rules(transcript, employee_name, known_names, roster=roster, aliases=aliases, today=today), "rules"


async def extract_update_async(
    transcript: str,
    employee_name: str,
    known_names: list[str],
    llm: AsyncLLMFn | LLMFn | None = None,
    structured: dict | None = None,
    *,
    roster: dict[int, str] | None = None,
    aliases: list[tuple[str, int, int | None]] | None = None,
    today: str | None = None,
) -> tuple[ExtractedUpdate, str]:
    if structured:
        try:
            ext = ExtractedUpdate.model_validate({**structured, "employee_name": employee_name})
            return _enforce_dependency_rule(ext, known_names, roster, aliases), "bolna"
        except ValueError:
            pass
    if llm is not None:
        try:
            raw_or_awaitable = llm(transcript, employee_name)
            raw = await raw_or_awaitable if inspect.isawaitable(raw_or_awaitable) else raw_or_awaitable
            ext = ExtractedUpdate.model_validate(json.loads(raw))
            return _enforce_dependency_rule(ext, known_names, roster, aliases), "llm"
        except ProviderError as exc:
            logger.warning("llm extraction failed, falling back to rules reason=%s", str(exc))
        except json.JSONDecodeError:
            logger.warning("llm extraction failed, falling back to rules reason=invalid_json")
        except ValidationError:
            logger.warning("llm extraction failed, falling back to rules reason=schema_validation_failed")
        except Exception as exc:  # noqa: BLE001
            logger.warning(
                "llm extraction failed, falling back to rules reason=%s",
                type(exc).__name__,
            )
    return extract_rules(transcript, employee_name, known_names, roster=roster, aliases=aliases, today=today), "rules"
