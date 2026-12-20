"""Load seeds/seed.json and baseline RBAC policy into SQLite.

Usage (from backend/):  python -m app.seed [--reset]
"""
from __future__ import annotations

import argparse
import json
from pathlib import Path

from . import config
from .db import connect, init_db
from .schemas import ExtractedUpdate
from .services.rbac import seed_rbac_defaults
from .services.updates import record_update

SEED_FILE = config.REPO_DIR / "seeds" / "seed.json"


def load(seed_file: Path = SEED_FILE, db_path: Path | None = None) -> dict[str, int]:
    data = json.loads(seed_file.read_text(encoding="utf-8"))
    conn = connect(db_path or config.settings.db_path)
    init_db(conn)
    seed_rbac_defaults(conn)

    team_id = conn.execute("INSERT OR IGNORE INTO teams (name) VALUES (?)", (data["team"],)).lastrowid
    if not team_id:
        team_id = conn.execute("SELECT id FROM teams WHERE name = ?", (data["team"],)).fetchone()["id"]

    ids: dict[str, int] = {}
    for emp in data["employees"]:
        row = conn.execute("SELECT id FROM employees WHERE name = ?", (emp["name"],)).fetchone()
        if row is None:
            cur = conn.execute(
                """INSERT INTO employees (team_id, name, phone, role, consent) VALUES (?, ?, ?, ?, 1)""",
                (team_id, emp["name"], emp["phone"], emp.get("role")),
            )
            ids[emp["name"]] = int(cur.lastrowid)
        else:
            conn.execute("UPDATE employees SET phone = ?, role = ? WHERE id = ?", (emp["phone"], emp.get("role"), row["id"]))
            ids[emp["name"]] = int(row["id"])
    conn.commit()

    # Oldest first, so follow-ups apply to earlier commitments exactly as live calls would.
    entries = sorted(data["updates"], key=lambda e: e["date"])
    for i, entry in enumerate(entries, start=1):
        emp_id = ids[entry["employee"]]
        fields = {k: v for k, v in entry.items() if k not in ("date", "employee")}
        ext = ExtractedUpdate(employee_name=entry["employee"], **fields)
        cur = conn.execute(
            "INSERT INTO calls (employee_id, execution_id, status, transcript) VALUES (?, ?, 'completed', NULL)",
            (emp_id, f"seed-{i:03d}"),
        )
        record_update(conn, emp_id, entry["date"], ext, call_id=int(cur.lastrowid), method="seed")
    conn.commit()
    conn.close()
    return {"employees": len(ids), "updates": len(entries)}


def main() -> None:
    parser = argparse.ArgumentParser(description="Seed Standly with demo data and RBAC roles")
    parser.add_argument("--reset", action="store_true", help="delete the existing database first")
    args = parser.parse_args()
    db = config.settings.db_path
    if args.reset and db.exists():
        db.unlink()
    result = load(db_path=db)
    print(f"Seeded {result['employees']} employees and {result['updates']} updates into {db}")


if __name__ == "__main__":
    main()
