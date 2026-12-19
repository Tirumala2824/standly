import pytest

from app.db import connect, init_db


@pytest.fixture
def conn(tmp_path):
    c = connect(tmp_path / "test.db")
    init_db(c)
    yield c
    c.close()


@pytest.fixture
def add_employee(conn):
    def _add(name: str, phone: str, consent: bool = True, window=("10:00", "18:00")) -> int:
        cur = conn.execute(
            "INSERT INTO employees (team_id, name, phone, consent, calling_window_start, calling_window_end) "
            "VALUES (1, ?, ?, ?, ?, ?)",
            (name, phone, int(consent), *window),
        )
        conn.commit()
        return int(cur.lastrowid)

    return _add
