import time

from app.services.people import Mention, PersonMatcher, resolve


def test_full_name_beats_first_name_and_preserves_order():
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


def test_speaker_specific_and_global_aliases():
    names = {
        1: "Rahul Mehta",
        2: "Priya Nair",
        3: "Priya Sharma",
        4: "Arjun Rao",
    }
    aliases = [
        ("Priya", 2, None),        # global alias
        ("Priya", 3, 1),           # speaker-specific alias for Rahul (1)
        ("backend lead", 1, None),
        ("ghost", 999, None),      # unknown employee id should be ignored
        ("", 2, None),             # empty alias should be ignored
    ]
    matcher = PersonMatcher(names, aliases)

    # Speaker 1 has a speaker-specific alias for "Priya" -> 3.
    m1 = matcher.resolve("Waiting on Priya today", speaker_id=1)
    assert m1 == [Mention("Priya", 3, (3,), "alias")]
    assert resolve("Waiting on Priya today", names, speaker_id=1, aliases=aliases) == m1

    # Speaker 4 falls back to the global alias for "Priya" -> 2, and resolves "backend lead" -> 1.
    m4 = matcher.resolve("Blocked on backend lead and Priya", speaker_id=4)
    assert m4 == [
        Mention("backend lead", 1, (1,), "alias"),
        Mention("Priya", 2, (2,), "alias"),
    ]
    assert resolve("Blocked on backend lead and Priya", names, speaker_id=4, aliases=aliases) == m4

    # Unknown alias target produces no match.
    assert matcher.resolve("Waiting on ghost", speaker_id=4) == []


def test_speaker_exclusion_does_not_mark_taken_for_shared_first_name():
    names = {
        1: "Priya Nair",
        2: "Priya Sharma",
        3: "Arjun Rao",
    }
    aliases = [("priya-self", 1, None)]
    matcher = PersonMatcher(names, aliases)

    # When Priya Nair (1) says "Priya", only Priya Sharma (2) remains -> unique first_name.
    assert matcher.resolve("Waiting on Priya for API review", speaker_id=1) == [
        Mention("Priya", 2, (2,), "first_name"),
    ]

    # When Priya Nair (1) mentions her own full name, full_name excludes speaker 1 without
    # marking the span taken, so the shared first name resolves to teammate Priya Sharma (2).
    assert matcher.resolve("Priya Nair handed off to Arjun", speaker_id=1) == [
        Mention("Priya", 2, (2,), "first_name"),
        Mention("Arjun", 3, (3,), "first_name"),
    ]

    # Speaker's own alias does not match themselves.
    assert matcher.resolve("priya-self is fine", speaker_id=1) == []
    assert matcher.resolve("priya-self is blocking me", speaker_id=3) == [
        Mention("priya-self", 1, (1,), "alias"),
    ]


def test_duplicate_full_names_preserve_tie_breaking_and_speaker_exclusion():
    names = {
        10: "Priya Nair",
        20: "Priya Nair",
        30: "Arjun Rao",
    }
    matcher = PersonMatcher(names)

    # Insertion order from `names` breaks ties (10 before 20).
    assert matcher.resolve("Waiting on Priya Nair", speaker_id=30) == [
        Mention("Priya Nair", 10, (10,), "full_name"),
    ]
    # When 10 is the speaker, 20 matches instead.
    assert matcher.resolve("Waiting on Priya Nair", speaker_id=10) == [
        Mention("Priya Nair", 20, (20,), "full_name"),
    ]


def test_overlapping_spans_and_longest_first_precedence():
    names = {
        1: "Mary Jane Watson",
        2: "Mary Jane",
        3: "Arjun Rao",
    }
    aliases = [
        ("API", 1, None),
        ("API team", 2, None),
    ]
    matcher = PersonMatcher(names, aliases)

    assert matcher.resolve("Waiting on Mary Jane Watson and API team", speaker_id=3) == [
        Mention("Mary Jane Watson", 1, (1,), "full_name"),
        Mention("API team", 2, (2,), "alias"),
    ]
    # Word boundary prevents matching inside hyphenated or alphanumeric tokens.
    assert matcher.resolve("Arjun-test and Mary123 should not match", speaker_id=1) == []


def test_empty_roster_empty_aliases_short_names_and_regex_metacharacters():
    # Empty roster and empty text
    empty_matcher = PersonMatcher({}, [])
    assert empty_matcher.resolve("Waiting on Priya", speaker_id=1) == []
    assert empty_matcher.resolve("", speaker_id=1) == []
    assert resolve("", {1: "Priya Nair"}) == []

    # Single-character first names and whitespace-only names are ignored
    names = {1: "A Rao", 2: "   ", 3: "Priya Nair", 4: "Arjun Rao"}
    aliases = [
        ("C++", 3, None),
        ("lead (fe)", 3, None),
        ("a.b", 4, None),
    ]
    matcher = PersonMatcher(names, aliases)
    assert matcher.resolve("A is here", speaker_id=4) == []
    # Regex metacharacters in aliases are escaped properly.
    assert matcher.resolve("Waiting on a.b for review", speaker_id=3) == [
        Mention("a.b", 4, (4,), "alias"),
    ]
    assert matcher.resolve("Waiting on axb for review", speaker_id=3) == []
    assert matcher.resolve("Waiting on C++ and lead (fe)", speaker_id=4) == [
        Mention("C++", 3, (3,), "alias"),
        Mention("lead (fe)", 3, (3,), "alias"),
    ]


def test_scaling_benchmark_200_employees():
    def make_roster(count: int) -> dict[int, str]:
        return {i: f"First{i:03d} Last{i:03d}" for i in range(1, count + 1)}

    small_names = make_roster(10)
    large_names = make_roster(200)
    small_matcher = PersonMatcher(small_names)
    large_matcher = PersonMatcher(large_names)

    texts = [
        f"Blocked on First{(i % 10) + 1:03d} Last{(i % 10) + 1:03d} for API review and docs."
        for i in range(100)
    ]

    # Warm up and verify correctness on both sizes
    for t in texts[:5]:
        assert small_matcher.resolve(t, speaker_id=0) == large_matcher.resolve(t, speaker_id=0)

    t0 = time.perf_counter()
    for t in texts:
        small_matcher.resolve(t, speaker_id=0)
    small_ms = (time.perf_counter() - t0) * 1000

    t1 = time.perf_counter()
    for t in texts:
        large_matcher.resolve(t, speaker_id=0)
    large_ms = (time.perf_counter() - t1) * 1000

    # At 200 employees, 100 resolves with a reused PersonMatcher should stay well below the old
    # ~370 ms O(E^2) baseline and stay within a small multiple of the 10-employee time.
    assert large_ms < 50.0, f"200-employee resolve took {large_ms:.2f} ms (10-emp: {small_ms:.2f} ms)"
    assert large_ms < max(small_ms * 10.0, 15.0), (
        f"200-employee resolve ({large_ms:.2f} ms) scaled poorly vs 10-employee ({small_ms:.2f} ms)"
    )
