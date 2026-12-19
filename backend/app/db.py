"""SQLite connection, schema, and FastAPI dependency."""
from __future__ import annotations

import sqlite3
from collections.abc import Iterator
from pathlib import Path

from . import config

SCHEMA = """
CREATE TABLE IF NOT EXISTS teams (
    id INTEGER PRIMARY KEY,
    name TEXT NOT NULL UNIQUE
);
CREATE TABLE IF NOT EXISTS employees (
    id INTEGER PRIMARY KEY,
    team_id INTEGER NOT NULL REFERENCES teams(id),
    name TEXT NOT NULL,
    phone TEXT NOT NULL UNIQUE,
    role TEXT,
    consent INTEGER NOT NULL DEFAULT 0,
    calling_window_start TEXT NOT NULL DEFAULT '10:00',
    calling_window_end TEXT NOT NULL DEFAULT '18:00',
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE TABLE IF NOT EXISTS calls (
    id INTEGER PRIMARY KEY,
    employee_id INTEGER NOT NULL REFERENCES employees(id),
    execution_id TEXT UNIQUE,
    status TEXT NOT NULL DEFAULT 'queued',
    transcript TEXT,
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE TABLE IF NOT EXISTS updates (
    id INTEGER PRIMARY KEY,
    employee_id INTEGER NOT NULL REFERENCES employees(id),
    call_id INTEGER REFERENCES calls(id),
    update_date TEXT NOT NULL,
    yesterday_update TEXT,
    previous_commitment_status TEXT NOT NULL DEFAULT 'unknown',
    today_plan TEXT,
    blockers TEXT NOT NULL DEFAULT '[]',
    dependencies TEXT NOT NULL DEFAULT '[]',
    uncertain_dependencies TEXT NOT NULL DEFAULT '[]',
    expected_date TEXT,
    notes TEXT,
    extraction_method TEXT NOT NULL DEFAULT 'rules',
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE INDEX IF NOT EXISTS idx_updates_emp_date ON updates(employee_id, update_date);
CREATE TABLE IF NOT EXISTS commitments (
    id INTEGER PRIMARY KEY,
    employee_id INTEGER NOT NULL REFERENCES employees(id),
    source_update_id INTEGER REFERENCES updates(id),
    description TEXT NOT NULL,
    expected_date TEXT,
    status TEXT NOT NULL DEFAULT 'open',          -- open | in_progress | reported_done
    reported_done INTEGER NOT NULL DEFAULT 0,     -- what the employee said
    verified INTEGER NOT NULL DEFAULT 0,          -- confirmed by a human / independent check
    blocker TEXT,
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    updated_at TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE TABLE IF NOT EXISTS commitment_events (
    id INTEGER PRIMARY KEY,
    commitment_id INTEGER NOT NULL REFERENCES commitments(id),
    status TEXT NOT NULL,
    note TEXT,
    source_update_id INTEGER REFERENCES updates(id),
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE TABLE IF NOT EXISTS webhook_events (
    event_id TEXT PRIMARY KEY,
    received_at TEXT NOT NULL DEFAULT (datetime('now'))
);
INSERT OR IGNORE INTO teams (id, name) VALUES (1, 'Default Team');
"""


def connect(path: str | Path) -> sqlite3.Connection:
    path = Path(path)
    path.parent.mkdir(parents=True, exist_ok=True)
    conn = sqlite3.connect(str(path), check_same_thread=False)
    conn.row_factory = sqlite3.Row
    conn.execute("PRAGMA foreign_keys = ON")
    return conn


def init_db(conn: sqlite3.Connection) -> None:
    conn.executescript(SCHEMA)
    conn.commit()


def get_conn() -> Iterator[sqlite3.Connection]:
    """FastAPI dependency. Reads the path at call time so tests can override settings."""
    conn = connect(config.settings.db_path)
    try:
        yield conn
    finally:
        conn.close()
