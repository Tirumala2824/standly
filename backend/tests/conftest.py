import os

# Hermetic tests: never read backend/.env (it may hold real Bolna keys) and never inherit a run mode.
os.environ["STANDLY_SKIP_DOTENV"] = "1"
for _var in ("BOLNA_API_KEY", "BOLNA_AGENT_ID", "BOLNA_FROM_NUMBER", "BOLNA_WEBHOOK_SECRET",
             "BOLNA_WEBHOOK_ALLOWED_IPS", "STANDLY_MODE", "STANDLY_DEMO_NOW", "STANDLY_SESSION_SECRET"):
    os.environ.pop(_var, None)

import pytest  # noqa: E402

from app import config  # noqa: E402
from app.db import connect, init_db  # noqa: E402


@pytest.fixture(autouse=True)
def _isolated_settings(tmp_path, monkeypatch):
    """Every test starts in local mode, offline, against its own database file."""
    monkeypatch.setattr(config, "settings", config.Settings(db_path=tmp_path / "app.db", mode="local", bolna_api_key=None))


@pytest.fixture
def conn(tmp_path):
    c = connect(tmp_path / "test.db")
    init_db(c)
    yield c
    c.close()


@pytest.fixture
def add_employee(conn):
    def _add(name: str, phone: str, consent: bool = True, window=("10:00", "18:00"), role: str | None = None) -> int:
        cur = conn.execute(
            "INSERT INTO employees (team_id, name, phone, consent, calling_window_start, calling_window_end, role) "
            "VALUES (1, ?, ?, ?, ?, ?, ?)",
            (name, phone, int(consent), *window, role),
        )
        conn.commit()
        return int(cur.lastrowid)

    return _add
