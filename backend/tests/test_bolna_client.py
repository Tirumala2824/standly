from datetime import datetime

import httpx
import pytest

from app import config
from app.config import IST_TZ as IST
from app.services import bolna_client as bc
from app.services import commitments as svc
from app.schemas import ExtractedUpdate
from app.services.updates import record_update

def at(hour: int) -> datetime:
    return datetime(2026, 12, 16, hour, 0, tzinfo=IST)


def test_window_check():
    assert bc.within_window(at(11), "10:00", "18:00")
    assert not bc.within_window(at(20), "10:00", "18:00")


def test_no_consent_blocks_call(conn, add_employee):
    emp = add_employee("Rahul Mehta", "+910020", consent=False)
    with pytest.raises(bc.CallNotAllowed):
        bc.initiate_call(conn, emp, now=at(11))


def test_outside_window_blocks_call(conn, add_employee):
    emp = add_employee("Rahul Mehta", "+910021")
    with pytest.raises(bc.CallNotAllowed):
        bc.initiate_call(conn, emp, now=at(22))


def test_dry_run_creates_call_row_with_context(conn, add_employee, monkeypatch):
    monkeypatch.setattr(config, "settings", config.Settings(db_path=config.settings.db_path, bolna_api_key=None))
    emp = add_employee("Rahul Mehta", "+910022")
    record_update(conn, emp, "2026-12-14", ExtractedUpdate(employee_name="Rahul Mehta", today_plan="Complete authentication API."))
    out = bc.initiate_call(conn, emp, now=at(11))
    assert out["status"] == "dry_run" and out["execution_id"].startswith("dry-")
    assert out["context"]["previous_commitments"][0]["description"] == "Complete authentication API."
    assert len(out["context"]["scrum_questions"]) == 3


def test_live_call_posts_to_bolna_with_auth(conn, add_employee, monkeypatch):
    monkeypatch.setattr(
        config, "settings",
        config.Settings(
            db_path=config.settings.db_path,
            bolna_api_key="k-test",
            bolna_agent_id="agent-1",
            bolna_from_number=None,
        ),
    )
    seen = {}

    def handler(request: httpx.Request) -> httpx.Response:
        seen["auth"] = request.headers["authorization"]
        seen["body"] = request.read()
        return httpx.Response(200, json={"execution_id": "exec-live-1"})

    emp = add_employee("Rahul Mehta", "+910023")
    client = httpx.Client(transport=httpx.MockTransport(handler))
    out = bc.initiate_call(conn, emp, now=at(11), client=client)
    assert seen["auth"] == "Bearer k-test"
    assert b"agent-1" in seen["body"]
    assert b"from_phone_number" not in seen["body"]
    assert out["execution_id"] == "exec-live-1" and out["status"] == "queued"


def test_live_call_blocks_masked_placeholder(conn, add_employee, monkeypatch):
    monkeypatch.setattr(
        config, "settings",
        config.Settings(db_path=config.settings.db_path, bolna_api_key="k-test", bolna_agent_id="agent-1"),
    )
    emp = add_employee("Arjun Kumar", "+91-XXXXX-0015")
    with pytest.raises(bc.CallNotAllowed, match="masked placeholder"):
        bc.initiate_call(conn, emp, now=at(11))


def test_live_call_surfaces_bolna_error_detail(conn, add_employee, monkeypatch):
    monkeypatch.setattr(
        config, "settings",
        config.Settings(db_path=config.settings.db_path, bolna_api_key="bad-key", bolna_agent_id="agent-1"),
    )
    emp = add_employee("Test Engineer", "+910029")
    client = httpx.Client(transport=httpx.MockTransport(lambda req: httpx.Response(403, json={"detail": "Unrecognized access token"})))
    with pytest.raises(bc.BolnaRequestError, match="Unrecognized access token"):
        bc.initiate_call(conn, emp, now=at(11), client=client)
