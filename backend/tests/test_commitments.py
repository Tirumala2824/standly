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


# --- P0: a follow-up only moves the commitment(s) it is actually about -----------------------

def three_open(conn, emp):
    for day, plan in (("2026-12-10", "Build login page."), ("2026-12-11", "Write payment webhook."),
                      ("2026-12-12", "Fix flaky CI job.")):
        record_update(conn, emp, day, ext(today_plan=plan))


def statuses(conn, emp, as_of="2026-12-14"):
    return {c["description"]: (c["status"], c["blocker"]) for c in svc.list_commitments(conn, as_of, emp)}


def test_completion_only_marks_the_commitment_it_names(conn, add_employee):
    rahul = add_employee("Rahul Mehta", "+910005")
    three_open(conn, rahul)
    record_update(conn, rahul, "2026-12-14",
                  ext(previous_commitment_status="completed", yesterday_update="Finished the login page."))
    s = statuses(conn, rahul)
    assert s["Build login page."][0] == "reported_done"
    assert s["Write payment webhook."][0] == "open"
    assert s["Fix flaky CI job."][0] == "open"


def test_blocker_attaches_only_to_the_matching_commitment(conn, add_employee):
    rahul = add_employee("Rahul Mehta", "+910006")
    three_open(conn, rahul)
    record_update(conn, rahul, "2026-12-14",
                  ext(previous_commitment_status="not_completed",
                      blockers=["Payment webhook is waiting for the gateway sandbox keys."]))
    s = statuses(conn, rahul)
    assert s["Write payment webhook."] == ("in_progress", "Payment webhook is waiting for the gateway sandbox keys.")
    assert s["Build login page."] == ("open", None)


def test_ambiguous_followup_changes_nothing_and_leaves_a_note(conn, add_employee):
    rahul = add_employee("Rahul Mehta", "+910007")
    three_open(conn, rahul)
    uid = record_update(conn, rahul, "2026-12-14", ext(previous_commitment_status="completed", yesterday_update="Done."))
    assert all(st == "open" for st, _ in statuses(conn, rahul).values())
    note = conn.execute("SELECT notes FROM updates WHERE id = ?", (uid,)).fetchone()["notes"]
    assert "did not name a specific open commitment" in note


def test_unmatched_still_working_changes_nothing_and_is_flagged(conn, add_employee):
    """v3 policy: an unspecific follow-up with several open commitments moves none of them."""
    rahul = add_employee("Rahul Mehta", "+910009")
    three_open(conn, rahul)
    uid = record_update(conn, rahul, "2026-12-14", ext(previous_commitment_status="in_progress",
                                                       yesterday_update="Made progress, more tomorrow."))
    assert {st for st, _ in statuses(conn, rahul).values()} == {"open"}
    assert "left unchanged for review" in conn.execute("SELECT notes FROM updates WHERE id = ?", (uid,)).fetchone()[0]


def test_commitments_created_after_as_of_are_not_listed(conn, add_employee):
    rahul = add_employee("Rahul Mehta", "+910008")
    record_update(conn, rahul, "2026-12-14", ext(today_plan="Complete authentication API."))
    record_update(conn, rahul, "2026-12-16", ext(today_plan="Write deployment runbook."))
    assert [c["description"] for c in svc.list_commitments(conn, "2026-12-15", rahul)] == ["Complete authentication API."]
