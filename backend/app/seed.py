"""Load seeds/seed.json and baseline RBAC policy into SQLite.

Usage (from backend/):  python -m app.seed [--reset]

The seed is deterministic: the same file always produces the same rows, commitments, promises and
insights. Seeded calls are marked source='seed' and their phone numbers are non-dialable
placeholders, so a seeded database can never place a real call.
"""
from __future__ import annotations

import argparse
import json
import sqlite3
from pathlib import Path

from . import config
from .db import connect, init_db
from .schemas import ExtractedUpdate
from .services import reports
from .services.rbac import seed_rbac_defaults
from .services.updates import record_update

SEED_FILE = config.REPO_DIR / "seeds" / "seed.json"
SCENARIO_FILE = config.REPO_DIR / "seeds" / "demo_scenarios.json"
# Data tables wiped by a reset, children first. RBAC roles and accounts are kept.
DATA_TABLES = (
    "audit_log", "corrections", "person_aliases", "actions", "promises", "insight_reviews", "insights",
    "commitment_events", "commitments", "updates", "webhook_events", "calls", "employees",
)


def reset_data(conn: sqlite3.Connection) -> None:
    for table in DATA_TABLES:
        conn.execute(f"DELETE FROM {table}")
    conn.execute("DELETE FROM teams WHERE id != 1")
    conn.commit()


def load_into(conn: sqlite3.Connection, seed_file: Path = SEED_FILE) -> dict[str, int]:
    data = json.loads(seed_file.read_text(encoding="utf-8"))
    init_db(conn)
    seed_rbac_defaults(conn)

    conn.execute("INSERT OR IGNORE INTO teams (name) VALUES (?)", (data["team"],))
    team_id = conn.execute("SELECT id FROM teams WHERE name = ?", (data["team"],)).fetchone()["id"]

    ids: dict[str, int] = {}
    for emp in data["employees"]:
        values = (
            emp["phone"], emp.get("role"), int(emp.get("consent", True)),
            emp.get("calling_window_start", "10:00"), emp.get("calling_window_end", "18:00"),
            emp.get("timezone", config.TIMEZONE), emp.get("language", "en"), emp.get("skip_date"),
        )
        row = conn.execute("SELECT id FROM employees WHERE name = ?", (emp["name"],)).fetchone()
        if row is None:
            cur = conn.execute(
                """INSERT INTO employees (team_id, phone, role, consent, calling_window_start, calling_window_end,
                                          timezone, language, skip_date, name)
                   VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)""",
                (team_id, *values, emp["name"]),
            )
            assert cur.lastrowid is not None
            ids[emp["name"]] = int(cur.lastrowid)
        else:
            conn.execute(
                """UPDATE employees SET phone = ?, role = ?, consent = ?, calling_window_start = ?, calling_window_end = ?,
                                        timezone = ?, language = ?, skip_date = ? WHERE id = ?""",
                (*values, row["id"]),
            )
            ids[emp["name"]] = int(row["id"])
    conn.commit()

    # Oldest first, so follow-ups apply to earlier commitments exactly as live calls would.
    entries = sorted(data["updates"], key=lambda e: e["date"])
    for i, entry in enumerate(entries, start=1):
        emp_id = ids[entry["employee"]]
        fields = {k: v for k, v in entry.items() if k not in ("date", "employee")}
        ext = ExtractedUpdate(employee_name=entry["employee"], **fields)
        cur = conn.execute(
            """INSERT OR IGNORE INTO calls (employee_id, execution_id, status, transcript, source, call_date,
                                            processing_status, provider_status)
               VALUES (?, ?, 'completed', NULL, 'seed', ?, 'processed', 'completed')""",
            (emp_id, f"seed-{i:03d}", entry["date"]),
        )
        if not cur.rowcount:
            continue  # already seeded
        assert cur.lastrowid is not None
        record_update(conn, emp_id, entry["date"], ext, call_id=int(cur.lastrowid), method="seed")
    conn.commit()

    # Materialise insights day by day so first-seen dates do not depend on what was viewed first.
    for day in sorted({e["date"] for e in entries} | ({data["demo_date"]} if data.get("demo_date") else set())):
        reports.sync_insights(conn, day)
    conn.commit()
    return {"employees": len(ids), "updates": len(entries)}


def load(seed_file: Path = SEED_FILE, db_path: Path | None = None) -> dict[str, int]:
    conn = connect(db_path or config.settings.db_path)
    try:
        return load_into(conn, seed_file)
    finally:
        conn.close()


def reset(conn: sqlite3.Connection, seed_file: Path = SEED_FILE) -> dict[str, int]:
    """Back to the known demo state in place (open sessions stay valid)."""
    init_db(conn)
    reset_data(conn)
    return load_into(conn, seed_file)


def main() -> None:
    parser = argparse.ArgumentParser(description="Seed Standly with demo data and RBAC roles")
    parser.add_argument("--reset", action="store_true", help="delete the existing database first")
    args = parser.parse_args()
    db = config.settings.db_path
    if args.reset:
        for sidecar in (db, Path(f"{db}-wal"), Path(f"{db}-shm")):
            if sidecar.exists():
                sidecar.unlink()
    result = load(db_path=db)
    print(f"Seeded {result['employees']} employees and {result['updates']} updates into {db}")


if __name__ == "__main__":
    main()
