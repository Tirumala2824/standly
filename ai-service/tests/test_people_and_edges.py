"""Unit and regression tests for compiled PersonMatcher and single-pass edges."""
from __future__ import annotations

import re
from typing import Any
from unittest.mock import patch

from app.schemas import ExtractedUpdate
from app.services import broker, dependencies, extraction, people
from app.services.people import Mention, PersonMatcher, resolve, strip_mentions
from app.skills.builtins.dependency_detection import DependencyDetectionSkill
from app.skills.builtins.eta_broker import EtaBrokerSkill


def _reference_resolve(
    text: str,
    names: dict[int, str],
    speaker_id: int | None = None,
    aliases: list[tuple[str, int, int | None]] | None = None,
) -> list[Mention]:
    """Original per-name regex implementation kept here to assert exact equivalence."""
    if not text:
        return []
    others = {i: n for i, n in names.items() if i != speaker_id}
    taken: list[tuple[int, int]] = []
    found: list[tuple[int, Mention]] = []

    def free(start: int, end: int) -> bool:
        return all(end <= s or start >= e for s, e in taken)

    for emp_id, name in sorted(others.items(), key=lambda kv: -len(kv[1])):
        if len(name.split()) < 2:
            continue
        for m in re.finditer(people._word(name), text, re.IGNORECASE):
            if free(m.start(), m.end()):
                taken.append((m.start(), m.end()))
                found.append((m.start(), Mention(m.group(0), emp_id, (emp_id,), "full_name")))

    for alias, emp_id, alias_speaker in sorted(aliases or [], key=lambda a: (a[2] is None, -len(a[0]))):
        if not alias or emp_id not in others or (alias_speaker is not None and alias_speaker != speaker_id):
            continue
        for m in re.finditer(people._word(alias), text, re.IGNORECASE):
            if free(m.start(), m.end()):
                taken.append((m.start(), m.end()))
                found.append((m.start(), Mention(m.group(0), emp_id, (emp_id,), "alias")))

    by_first: dict[str, list[int]] = {}
    for emp_id, name in others.items():
        parts = name.split()
        if not parts:
            continue
        by_first.setdefault(parts[0].lower(), []).append(emp_id)
    for first, ids in by_first.items():
        if len(first) < 2:
            continue
        for m in re.finditer(people._word(first), text, re.IGNORECASE):
            if not free(m.start(), m.end()):
                continue
            taken.append((m.start(), m.end()))
            if len(ids) == 1:
                found.append((m.start(), Mention(m.group(0), ids[0], (ids[0],), "first_name")))
            else:
                found.append((m.start(), Mention(m.group(0), None, tuple(sorted(ids)), "ambiguous")))

    found.sort(key=lambda x: x[0])
    return [m for _, m in found]


def test_full_name_beats_first_name_and_preserves_order() -> None:
    names = {
        1: "Rahul Mehta",
        2: "Priya Nair",
        3: "Priya Sharma",
        4: "Arjun Rao",
    }
    text = "Waiting on Arjun for specs and Priya Nair for the UI, plus Priya for review."
    matcher = PersonMatcher(names)
    expected = [
        Mention("Arjun", 4, (4,), "first_name"),
        Mention("Priya Nair", 2, (2,), "full_name"),
        Mention("Priya", None, (2, 3), "ambiguous"),
    ]
    assert matcher.resolve(text, speaker_id=1) == expected
    assert resolve(text, names, speaker_id=1) == expected
    assert _reference_resolve(text, names, speaker_id=1) == expected


def test_speaker_specific_and_global_aliases_equivalence() -> None:
    names = {
        1: "Rahul Mehta",
        2: "Priya Nair",
        3: "Priya Sharma",
        4: "Arjun Rao",
    }
    aliases: list[tuple[str, int, int | None]] = [
        ("Priya", 2, None),        # global alias
        ("Priya", 3, 1),           # speaker-specific alias for Rahul (1)
        ("backend lead", 1, None),
        ("ghost", 999, None),      # unknown employee id should be ignored
        ("", 2, None),             # empty alias should be ignored
    ]
    matcher = PersonMatcher(names, aliases)

    for speaker_id, text in [
        (1, "Waiting on Priya today"),
        (4, "Blocked on backend lead and Priya"),
        (4, "Waiting on ghost"),
        (2, "Need Priya Nair and Priya and backend lead"),
    ]:
        expected = _reference_resolve(text, names, speaker_id=speaker_id, aliases=aliases)
        assert matcher.resolve(text, speaker_id=speaker_id) == expected
        assert resolve(text, names, speaker_id=speaker_id, aliases=aliases) == expected


def test_speaker_exclusion_and_shared_first_name() -> None:
    names = {
        1: "Priya Nair",
        2: "Priya Sharma",
        3: "Arjun Rao",
    }
    aliases: list[tuple[str, int, int | None]] = [("priya-self", 1, None)]
    matcher = PersonMatcher(names, aliases)

    for speaker_id, text in [
        (1, "Waiting on Priya for API review"),
        (1, "Priya Nair handed off to Arjun"),
        (1, "priya-self is fine"),
        (3, "priya-self is blocking me"),
    ]:
        expected = _reference_resolve(text, names, speaker_id=speaker_id, aliases=aliases)
        assert matcher.resolve(text, speaker_id=speaker_id) == expected


def test_duplicate_full_names_tie_breaking_and_speaker_exclusion() -> None:
    names = {
        10: "Priya Nair",
        20: "Priya Nair",
        30: "Arjun Rao",
    }
    matcher = PersonMatcher(names)
    assert matcher.resolve("Waiting on Priya Nair", speaker_id=30) == [
        Mention("Priya Nair", 10, (10,), "full_name"),
    ]
    assert matcher.resolve("Waiting on Priya Nair", speaker_id=10) == [
        Mention("Priya Nair", 20, (20,), "full_name"),
    ]


def test_overlapping_spans_word_boundaries_and_strip_mentions() -> None:
    names = {
        1: "Mary Jane Watson",
        2: "Mary Jane",
        3: "Arjun Rao",
    }
    aliases: list[tuple[str, int, int | None]] = [
        ("API", 1, None),
        ("API team", 2, None),
    ]
    matcher = PersonMatcher(names, aliases)
    text = "Waiting on Mary Jane Watson and API team"
    mentions = matcher.resolve(text, speaker_id=3)
    assert mentions == [
        Mention("Mary Jane Watson", 1, (1,), "full_name"),
        Mention("API team", 2, (2,), "alias"),
    ]
    assert mentions == _reference_resolve(text, names, speaker_id=3, aliases=aliases)
    assert matcher.resolve("Arjun-test and Mary123 should not match", speaker_id=1) == []
    assert strip_mentions("Waiting on Mary Jane Watson for specs", [mentions[0]]).strip() == "Waiting for specs"


def test_empty_inputs_short_names_and_regex_metacharacters() -> None:
    empty_matcher = PersonMatcher({}, [])
    assert empty_matcher.resolve("Waiting on Priya", speaker_id=1) == []
    assert empty_matcher.resolve("", speaker_id=1) == []
    assert resolve("", {1: "Priya Nair"}) == []

    names = {1: "A Rao", 2: "   ", 3: "Priya Nair", 4: "Arjun Rao"}
    aliases: list[tuple[str, int, int | None]] = [
        ("C++", 3, None),
        ("lead (fe)", 3, None),
        ("a.b", 4, None),
    ]
    matcher = PersonMatcher(names, aliases)
    assert matcher.resolve("A is here", speaker_id=4) == []
    assert matcher.resolve("Waiting on a.b for review", speaker_id=3) == [
        Mention("a.b", 4, (4,), "alias"),
    ]
    assert matcher.resolve("Waiting on axb for review", speaker_id=3) == []
    assert matcher.resolve("Waiting on C++ and lead (fe)", speaker_id=4) == [
        Mention("C++", 3, (3,), "alias"),
        Mention("lead (fe)", 3, (3,), "alias"),
    ]


def test_dependency_detection_skill_computes_edges_once() -> None:
    payload: dict[str, Any] = {
        "names": {"1": "Rahul Mehta", "2": "Priya Nair", "3": "Sneha Rao", "4": "Sneha Iyer", "5": "Arjun Verma"},
        "as_of": "2026-12-18",
        "updates": [
            {
                "id": 10,
                "employee_id": 1,
                "update_date": "2026-12-18",
                "blockers": ["Waiting on Priya Nair for frontend API requirements"],
                "dependencies": [],
            },
            {
                "id": 11,
                "employee_id": 2,
                "update_date": "2026-12-18",
                "blockers": ["Blocked on Rahul Mehta for backend API documentation"],
                "dependencies": [],
            },
            {
                "id": 12,
                "employee_id": 5,
                "update_date": "2026-12-18",
                "blockers": ["Waiting on Sneha for QA signoff"],
                "dependencies": [],
            },
        ],
    }
    skill = DependencyDetectionSkill()
    with patch.object(dependencies, "edges", wraps=dependencies.edges) as spy_edges:
        out = skill.execute(payload)
        assert spy_edges.call_count == 1

    names = {int(k): v for k, v in payload["names"].items()}
    assert out["insights"] == dependencies.detect(payload["updates"], names, as_of="2026-12-18")
    assert out["graph"] == dependencies.graph(payload["updates"], names, as_of="2026-12-18")


def test_eta_broker_skill_computes_edges_once() -> None:
    payload: dict[str, Any] = {
        "employee_id": 1,
        "update_date": "2026-12-18",
        "roster": {"1": "Rahul Mehta", "2": "Priya Nair", "3": "Arjun Rao"},
        "updates": [
            {
                "id": 5,
                "employee_id": 2,
                "update_date": "2026-12-18",
                "blockers": ["Waiting on Rahul Mehta for backend API documentation"],
                "dependencies": [],
            }
        ],
        "update": {
            "employee_name": "Rahul Mehta",
            "today_plan": "I will share the backend API documentation with Priya Nair by 3 PM.",
        },
    }
    skill = EtaBrokerSkill()
    with patch.object(dependencies, "edges", wraps=dependencies.edges) as spy_edges:
        out = skill.execute(payload)
        assert spy_edges.call_count == 1

    assert len(out["promises"]) == 1
    assert out["promises"][0]["beneficiary_id"] == 2
    assert out["promises"][0]["due_time"] == "15:00"
    assert len(out["open_asks"]) == 1
    assert out["open_asks"][0]["from_id"] == 2


def test_batch_callers_instantiate_person_matcher_once() -> None:
    roster = {1: "Rahul Mehta", 2: "Priya Nair", 3: "Arjun Rao"}

    with patch.object(people, "PersonMatcher", wraps=PersonMatcher) as spy_matcher:
        ext = extraction.extract_rules(
            "User: Finished auth tests. Waiting on Priya Nair for specs. Blocked on Arjun Rao for deploy.",
            "Rahul Mehta",
            list(roster.values()),
            roster=roster,
        )
        assert spy_matcher.call_count == 1
        assert len(ext.dependencies) == 2

    with patch.object(people, "PersonMatcher", wraps=PersonMatcher) as spy_matcher:
        enforced = extraction._enforce_dependency_rule(
            ExtractedUpdate(
                employee_name="Rahul Mehta",
                blockers=["Waiting on Priya Nair for specs", "Blocked on Arjun Rao for deploy"],
                dependencies=["Priya Nair - specs", "Arjun Rao - deploy"],
            ),
            list(roster.values()),
            roster=roster,
        )
        assert spy_matcher.call_count == 1
        assert len(enforced.dependencies) == 2

    with patch.object(people, "PersonMatcher", wraps=PersonMatcher) as spy_matcher:
        promises = broker.extract_promises(
            1,
            ExtractedUpdate(
                employee_name="Rahul Mehta",
                today_plan="I will send the specs to Priya Nair by 3 PM. I will share the deploy script with Arjun Rao by 5 PM.",
            ),
            "2026-12-18",
            roster,
            updates=[],
            asks=[],
        )
        assert spy_matcher.call_count == 1
        assert len(promises) == 2


def test_regression_no_per_name_regex_compilation_in_hot_loop() -> None:
    """Fails if people.resolve() or dependencies.edges() reverts to compiling per-name patterns."""
    names = {i: f"First{i:03d} Last{i:03d}" for i in range(1, 51)}
    aliases: list[tuple[str, int, int | None]] = [
        ("backend lead", 2, None),
        ("qa partner", 3, 1),
    ]
    updates = [
        {
            "id": i,
            "employee_id": i,
            "update_date": "2026-12-18",
            "blockers": [f"Waiting on {names[(i % 50) + 1]} for API specs"],
            "dependencies": [f"{names[((i + 1) % 50) + 1]} - schema review"],
        }
        for i in range(1, 51)
    ]

    with (
        patch.object(people.re, "compile", wraps=re.compile) as spy_compile,
        patch.object(people.re, "finditer", wraps=re.finditer) as spy_finditer,
    ):
        mentions = people.resolve("Waiting on First002 Last002 and backend lead and qa partner", names, 1, aliases)
        assert len(mentions) == 3
        # At most 4 compiled alternation patterns: full names, speaker-1 aliases, global aliases, first names.
        assert spy_compile.call_count <= 4
        assert spy_finditer.call_count == 0

    with (
        patch.object(people.re, "compile", wraps=re.compile) as spy_compile,
        patch.object(people.re, "finditer", wraps=re.finditer) as spy_finditer,
    ):
        resolved, ambiguous = dependencies.edges(updates, names, as_of="2026-12-18", aliases=aliases)
        assert len(resolved) == 100
        assert ambiguous == {}
        # Compiled once for the entire 50-employee batch (100 items), never per name or per item.
        assert spy_compile.call_count <= 4
        assert spy_finditer.call_count == 0
