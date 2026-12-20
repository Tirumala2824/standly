from app.services.dependencies import detect

NAMES = {1: "Rahul Mehta", 2: "Priya Nair", 3: "Arjun Rao"}


def upd(i, emp, date, blockers=(), deps=()):
    return {"id": i, "employee_id": emp, "update_date": date, "blockers": list(blockers), "dependencies": list(deps)}


def test_mutual_waiting_is_circular_with_evidence_from_both():
    updates = [
        upd(10, 1, "2026-12-16", ["Waiting for the frontend API requirements from Priya."]),
        upd(11, 2, "2026-12-16", ["Waiting for the backend API documentation from Rahul."]),
    ]
    out = detect(updates, NAMES)
    assert len(out) == 1
    d = out[0]
    assert d["kind"] == "circular_dependency"
    assert {e["update_id"] for e in d["evidence"]} == {10, 11}
    assert "coordinate" in d["recommended_action"]


def test_one_way_reference_is_uncertain_not_circular():
    updates = [upd(10, 1, "2026-12-16", ["Waiting for input from Priya."]), upd(11, 2, "2026-12-16")]
    out = detect(updates, NAMES)
    assert [d["kind"] for d in out] == ["one_way_dependency"]
    assert out[0]["status"] == "uncertain"


def test_no_dependency_when_nobody_is_blocked():
    updates = [upd(10, 1, "2026-12-16"), upd(11, 2, "2026-12-16")]
    assert detect(updates, NAMES) == []


def test_stale_updates_outside_window_are_ignored():
    updates = [
        upd(10, 1, "2026-12-01", ["Waiting for input from Priya."]),
        upd(11, 2, "2026-12-16", ["Waiting for input from Rahul."]),
    ]
    out = detect(updates, NAMES)
    # Rahul's stale mention is outside the window, so no circular dependency may form.
    assert all(d["kind"] != "circular_dependency" for d in out)
    assert [d["kind"] for d in out] == ["one_way_dependency"]


def test_evidence_is_not_repeated_when_name_appears_in_blocker_and_dependency():
    updates = [
        upd(10, 1, "2026-12-16", ["Waiting for frontend requirements from Priya."], ["Priya - frontend requirements"]),
        upd(11, 2, "2026-12-16", ["Waiting for backend docs from Rahul."], ["Rahul - backend docs"]),
    ]
    out = detect(updates, NAMES)
    ids = [e["update_id"] for e in out[0]["evidence"]]
    assert sorted(ids) == [10, 11]
