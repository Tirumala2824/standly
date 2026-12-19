from app.schemas import ExtractedUpdate
from app.services import commitments as svc
from app.services.updates import record_update


def ext(**kw):
    return ExtractedUpdate(employee_name="Rahul Mehta", **kw)


def test_monday_commitment_moves_to_in_progress_with_blocker_on_tuesday(conn, add_employee):
    rahul = add_employee("Rahul Mehta", "+910001")
    record_update(conn, rahul, "2026-12-14", ext(today_plan="Complete authentication API."))
    record_update(
        conn, rahul, "2026-12-15",
        ext(previous_commitment_status="not_completed", blockers=["Waiting for API credentials."]),
    )
    rows = svc.list_commitments(conn, "2026-12-15", rahul)
    assert len(rows) == 1
    assert rows[0]["effective_status"] == "in_progress"
    assert rows[0]["blocker"] == "Waiting for API credentials."


def test_reported_completion_is_not_verified_until_confirmed(conn, add_employee):
    rahul = add_employee("Rahul Mehta", "+910002")
    record_update(conn, rahul, "2026-12-14", ext(today_plan="Ship login endpoint."))
    record_update(conn, rahul, "2026-12-15", ext(previous_commitment_status="completed"))
    c = svc.list_commitments(conn, "2026-12-15", rahul)[0]
    assert c["status"] == "reported_done" and c["reported_done"] is True and c["verified"] is False
    assert svc.verify(conn, c["id"], note="checked PR merged")
    assert svc.list_commitments(conn, "2026-12-15", rahul)[0]["verified"] is True


def test_duplicate_plan_is_not_recreated(conn, add_employee):
    rahul = add_employee("Rahul Mehta", "+910003")
    record_update(conn, rahul, "2026-12-14", ext(today_plan="Complete authentication API."))
    record_update(conn, rahul, "2026-12-15", ext(today_plan="Continue the authentication API."))
    assert len(svc.list_commitments(conn, "2026-12-15", rahul)) == 1


def test_past_due_commitment_is_delayed(conn, add_employee):
    rahul = add_employee("Rahul Mehta", "+910004")
    record_update(conn, rahul, "2026-12-14", ext(today_plan="Finish API docs.", expected_date="2026-12-15"))
    c = svc.list_commitments(conn, "2026-12-16", rahul)[0]
    assert c["effective_status"] == "delayed"
