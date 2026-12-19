from app.services.blockers import recurring

NAMES = {3: "Arjun Rao", 4: "Meera Joshi"}


def upd(i, emp, date, blockers):
    return {"id": i, "employee_id": emp, "update_date": date, "blockers": blockers}


def test_three_day_blocker_detected_across_different_wording():
    updates = [
        upd(1, 3, "2026-12-14", ["Waiting for test credentials."]),
        upd(2, 3, "2026-12-15", ["Still waiting for test credentials."]),
        upd(3, 3, "2026-12-16", ["Unable to start integration testing without test credentials."]),
    ]
    out = recurring(updates, NAMES)
    assert len(out) == 1
    assert out[0]["days_reported"] == 3
    assert out[0]["severity"] == "high"
    assert out[0]["unresolved"] is True


def test_single_day_blocker_is_not_recurring():
    assert recurring([upd(1, 4, "2026-12-16", ["Waiting for design sign-off."])], NAMES) == []


def test_unrelated_blockers_do_not_cluster():
    updates = [
        upd(1, 3, "2026-12-14", ["Waiting for frontend requirements."]),
        upd(2, 3, "2026-12-15", ["Waiting for backend documentation."]),
    ]
    assert recurring(updates, NAMES) == []
