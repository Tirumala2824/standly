"""SQLite connection, schema, idempotent migrations, and FastAPI dependency.

`init_db` is safe to run on every start: new tables use CREATE IF NOT EXISTS and new columns on
existing tables are added by `_migrate`, so a database created by an older version keeps its data.
"""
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
    phone TEXT NOT NULL,
    role TEXT,
    consent INTEGER NOT NULL DEFAULT 0,
    calling_window_start TEXT NOT NULL DEFAULT '10:00',
    calling_window_end TEXT NOT NULL DEFAULT '18:00',
    timezone TEXT NOT NULL DEFAULT 'Asia/Kolkata',
    language TEXT NOT NULL DEFAULT 'en',
    skip_date TEXT,                                -- "skip today": no call on this date
    consent_updated_at TEXT,
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE TABLE IF NOT EXISTS calls (
    id INTEGER PRIMARY KEY,
    employee_id INTEGER NOT NULL REFERENCES employees(id),
    execution_id TEXT UNIQUE,
    status TEXT NOT NULL DEFAULT 'queued',
    provider_status TEXT,                          -- raw Bolna status, e.g. call-disconnected
    source TEXT NOT NULL DEFAULT 'live',           -- live | simulated | seed
    call_date TEXT,                                -- IST calendar day of the call (app clock)
    transcript TEXT,                               -- PII-redacted; purged after retention window
    transcript_purged_at TEXT,
    duration_seconds REAL,
    error TEXT,                                    -- provider error / termination reason
    processing_status TEXT NOT NULL DEFAULT 'pending',  -- pending | processed | no_update | failed
    processing_error TEXT,
    last_synced_at TEXT,
    updated_at TEXT,
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE INDEX IF NOT EXISTS idx_calls_employee_id ON calls(employee_id, id DESC);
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
    corrected INTEGER NOT NULL DEFAULT 0,          -- a human edited an extracted field
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE INDEX IF NOT EXISTS idx_updates_emp_date ON updates(employee_id, update_date);
CREATE INDEX IF NOT EXISTS idx_updates_call_id ON updates(call_id, id);
CREATE INDEX IF NOT EXISTS idx_updates_date_id ON updates(update_date, id);
CREATE TABLE IF NOT EXISTS commitments (
    id INTEGER PRIMARY KEY,
    employee_id INTEGER NOT NULL REFERENCES employees(id),
    source_update_id INTEGER REFERENCES updates(id),
    description TEXT NOT NULL,
    expected_date TEXT,
    status TEXT NOT NULL DEFAULT 'open',          -- open | in_progress | reported_done
    reported_done INTEGER NOT NULL DEFAULT 0,     -- what the employee said
    verified INTEGER NOT NULL DEFAULT 0,          -- confirmed by a human / independent check
    verification_method TEXT,                     -- lead (manual). Artifact connectors are not built.
    verified_by TEXT,
    verified_at TEXT,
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
    event_date TEXT,                               -- business date the event belongs to
    actor TEXT NOT NULL DEFAULT 'standly',         -- standly | lead name
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE INDEX IF NOT EXISTS idx_commitment_events_commitment_id ON commitment_events(commitment_id, id);
CREATE TABLE IF NOT EXISTS webhook_events (
    event_id TEXT PRIMARY KEY,
    execution_id TEXT,
    provider_status TEXT,
    result TEXT,
    received_at TEXT NOT NULL DEFAULT (datetime('now'))
);
-- Persisted insights: a stable identity per subject (pair of people, blocker cluster, commitment)
-- plus lifecycle. Evidence for a given day is recomputed from updates; this row keeps identity,
-- first/last seen and the union of every update ever cited.
CREATE TABLE IF NOT EXISTS insights (
    id TEXT PRIMARY KEY,
    subject_key TEXT NOT NULL UNIQUE,
    kind TEXT NOT NULL,
    title TEXT NOT NULL,
    severity TEXT NOT NULL,
    employees TEXT NOT NULL DEFAULT '[]',
    evidence_ids TEXT NOT NULL DEFAULT '[]',
    recommended_action TEXT NOT NULL,
    first_seen_date TEXT NOT NULL,
    last_seen_date TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    updated_at TEXT NOT NULL DEFAULT (datetime('now'))
);
-- Tech Lead decisions on insights. Append-only: the latest row per insight is current, and the
-- history plus snapshot is the labelled data for tuning precision (docs/MVP_PLAN.md, M4).
CREATE TABLE IF NOT EXISTS insight_reviews (
    id INTEGER PRIMARY KEY,
    insight_id TEXT NOT NULL,
    kind TEXT NOT NULL,
    decision TEXT NOT NULL CHECK (decision IN
        ('accepted', 'dismissed', 'deferred', 'resolved', 'clarification_requested', 'edited')),
    reason TEXT,
    note TEXT,
    edited_summary TEXT,
    reviewer_id TEXT NOT NULL,
    reviewer_name TEXT NOT NULL,
    insight_snapshot TEXT NOT NULL,              -- title, body, employees, evidence at review time
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE INDEX IF NOT EXISTS idx_insight_reviews ON insight_reviews(insight_id, id);
-- Proposed follow-ups. Nothing here is executed without approval (rule 5). The only effect of an
-- approved question/relay is that it is added to the target engineer's next call context.
CREATE TABLE IF NOT EXISTS actions (
    id INTEGER PRIMARY KEY,
    insight_id TEXT,
    promise_id INTEGER,
    kind TEXT NOT NULL,                            -- coordinate_sync | follow_up_question | relay_eta
    description TEXT NOT NULL,
    target_employee_id INTEGER REFERENCES employees(id),
    payload TEXT NOT NULL DEFAULT '{}',
    state TEXT NOT NULL DEFAULT 'proposed',        -- proposed | approved | rejected | delivered
    decided_by TEXT,
    decided_at TEXT,
    decision_note TEXT,
    delivered_call_id INTEGER,
    created_date TEXT,
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);
-- Promise graph: who promised what to whom, by when, with the call that recorded it.
CREATE TABLE IF NOT EXISTS promises (
    id INTEGER PRIMARY KEY,
    owner_id INTEGER NOT NULL REFERENCES employees(id),
    beneficiary_id INTEGER NOT NULL REFERENCES employees(id),
    subject TEXT NOT NULL,
    due_date TEXT,
    due_time TEXT,                                 -- HH:MM, owner's local time
    source_update_id INTEGER REFERENCES updates(id),
    quote TEXT,
    state TEXT NOT NULL DEFAULT 'open',            -- open | delivered | cancelled
    created_date TEXT,
    updated_at TEXT,
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);
-- Glossary: alias -> person. Lead corrections ("wrong person") land here and steer resolution.
CREATE TABLE IF NOT EXISTS person_aliases (
    id INTEGER PRIMARY KEY,
    alias TEXT NOT NULL,
    employee_id INTEGER NOT NULL REFERENCES employees(id),
    speaker_id INTEGER REFERENCES employees(id),   -- NULL = applies to everyone
    source TEXT NOT NULL DEFAULT 'lead',
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);
-- Human corrections of extracted fields (labelled data for extraction quality).
CREATE TABLE IF NOT EXISTS corrections (
    id INTEGER PRIMARY KEY,
    update_id INTEGER NOT NULL REFERENCES updates(id),
    field TEXT NOT NULL,
    old_value TEXT,
    new_value TEXT,
    corrected_by TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);
-- Who did what to sensitive records: transcript views, verifications, consent changes, exports.
CREATE TABLE IF NOT EXISTS audit_log (
    id INTEGER PRIMARY KEY,
    actor TEXT NOT NULL,
    action TEXT NOT NULL,
    target_type TEXT NOT NULL,
    target_id TEXT,
    detail TEXT,
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);

-- Runtime RBAC policy & auth tables (single source of truth on FastAPI)
CREATE TABLE IF NOT EXISTS permissions (
    key TEXT PRIMARY KEY,
    label TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS roles (
    id TEXT PRIMARY KEY,
    label TEXT NOT NULL,
    role_group TEXT NOT NULL DEFAULT 'custom',
    tier INTEGER NOT NULL DEFAULT 50,
    inherits TEXT NOT NULL DEFAULT '[]',
    scope TEXT NOT NULL DEFAULT 'team',           -- all | team | self
    visible_role_ids TEXT NOT NULL DEFAULT '[]',
    tone TEXT NOT NULL DEFAULT '#c8ff3e',
    permissions TEXT NOT NULL DEFAULT '[]'
);
CREATE TABLE IF NOT EXISTS role_rules (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    role_id TEXT NOT NULL REFERENCES roles(id) ON DELETE CASCADE,
    match_terms TEXT NOT NULL DEFAULT '[]',
    priority INTEGER NOT NULL DEFAULT 100
);
CREATE TABLE IF NOT EXISTS auth_accounts (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    email TEXT NOT NULL UNIQUE,
    title TEXT NOT NULL,
    team TEXT NOT NULL DEFAULT '',
    role_id TEXT NOT NULL REFERENCES roles(id),
    passcode_hash TEXT NOT NULL,
    source TEXT NOT NULL DEFAULT 'policy_directory',
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE TABLE IF NOT EXISTS auth_sessions (
    token_hash TEXT PRIMARY KEY,
    account_id TEXT NOT NULL REFERENCES auth_accounts(id) ON DELETE CASCADE,
    created_at INTEGER NOT NULL,
    expires_at INTEGER NOT NULL,
    revoked_at INTEGER
);
CREATE INDEX IF NOT EXISTS idx_auth_sessions_account ON auth_sessions(account_id);
CREATE INDEX IF NOT EXISTS idx_auth_sessions_expires ON auth_sessions(expires_at);
CREATE TABLE IF NOT EXISTS login_attempts (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    client_ip TEXT NOT NULL,
    email TEXT NOT NULL,
    attempted_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_login_attempts_ip_time ON login_attempts(client_ip, attempted_at);
CREATE INDEX IF NOT EXISTS idx_login_attempts_email_time ON login_attempts(email, attempted_at);

INSERT OR IGNORE INTO teams (id, name) VALUES (1, 'Default Team');
"""

# Columns added after the first release: (table, column, DDL). Applied only when missing.
_ADDED_COLUMNS: tuple[tuple[str, str, str], ...] = (
    ("employees", "timezone", "TEXT NOT NULL DEFAULT 'Asia/Kolkata'"),
    ("employees", "language", "TEXT NOT NULL DEFAULT 'en'"),
    ("employees", "skip_date", "TEXT"),
    ("employees", "consent_updated_at", "TEXT"),
    ("calls", "provider_status", "TEXT"),
    ("calls", "source", "TEXT NOT NULL DEFAULT 'live'"),
    ("calls", "call_date", "TEXT"),
    ("calls", "transcript_purged_at", "TEXT"),
    ("calls", "duration_seconds", "REAL"),
    ("calls", "error", "TEXT"),
    ("calls", "processing_status", "TEXT NOT NULL DEFAULT 'pending'"),
    ("calls", "processing_error", "TEXT"),
    ("calls", "last_synced_at", "TEXT"),
    ("calls", "updated_at", "TEXT"),
    ("updates", "corrected", "INTEGER NOT NULL DEFAULT 0"),
    ("commitments", "verification_method", "TEXT"),
    ("commitments", "verified_by", "TEXT"),
    ("commitments", "verified_at", "TEXT"),
    ("commitment_events", "event_date", "TEXT"),
    ("commitment_events", "actor", "TEXT NOT NULL DEFAULT 'standly'"),
    ("webhook_events", "execution_id", "TEXT"),
    ("webhook_events", "provider_status", "TEXT"),
    ("webhook_events", "result", "TEXT"),
)


def _columns(conn: sqlite3.Connection, table: str) -> set[str]:
    return {r[1] for r in conn.execute(f"PRAGMA table_info({table})")}


def _migrate(conn: sqlite3.Connection) -> None:
    for table, column, ddl in _ADDED_COLUMNS:
        if column not in _columns(conn, table):
            conn.execute(f"ALTER TABLE {table} ADD COLUMN {column} {ddl}")
    # v2 created insight_reviews with a 3-value CHECK; rebuild it once to allow the new decisions.
    sql = conn.execute("SELECT sql FROM sqlite_master WHERE name = 'insight_reviews'").fetchone()
    if sql and "clarification_requested" not in sql[0]:
        conn.executescript(
            """
            ALTER TABLE insight_reviews RENAME TO insight_reviews_v2;
            DROP INDEX IF EXISTS idx_insight_reviews;
            """
        )
        conn.executescript(SCHEMA)
        conn.execute(
            """INSERT INTO insight_reviews (id, insight_id, kind, decision, reason, note, reviewer_id,
                                            reviewer_name, insight_snapshot, created_at)
               SELECT id, insight_id, kind, decision, reason, note, reviewer_id, reviewer_name,
                      insight_snapshot, created_at FROM insight_reviews_v2"""
        )
        conn.execute("DROP TABLE insight_reviews_v2")
    conn.execute("CREATE INDEX IF NOT EXISTS idx_calls_date ON calls(call_date, employee_id)")
    conn.execute("CREATE INDEX IF NOT EXISTS idx_calls_employee_id ON calls(employee_id, id DESC)")
    conn.execute("CREATE INDEX IF NOT EXISTS idx_updates_call_id ON updates(call_id, id)")
    conn.execute("CREATE INDEX IF NOT EXISTS idx_updates_date_id ON updates(update_date, id)")
    conn.execute("CREATE INDEX IF NOT EXISTS idx_commitment_events_commitment_id ON commitment_events(commitment_id, id)")
    # Deduplicate existing NULL-keyed rows before enforcing normalized unique indexes.
    conn.execute(
        """DELETE FROM actions
           WHERE id NOT IN (
               SELECT MIN(id)
               FROM actions
               GROUP BY kind, COALESCE(insight_id, ''), COALESCE(promise_id, -1), COALESCE(target_employee_id, -1)
           )"""
    )
    conn.execute(
        """CREATE UNIQUE INDEX IF NOT EXISTS uq_actions_logical_key
           ON actions (kind, COALESCE(insight_id, ''), COALESCE(promise_id, -1), COALESCE(target_employee_id, -1))"""
    )
    conn.execute(
        """DELETE FROM person_aliases
           WHERE id NOT IN (
               SELECT MAX(id)
               FROM person_aliases
               GROUP BY alias, COALESCE(speaker_id, -1)
           )"""
    )
    conn.execute(
        """CREATE UNIQUE INDEX IF NOT EXISTS uq_person_aliases_logical_key
           ON person_aliases (alias, COALESCE(speaker_id, -1))"""
    )


BUSY_TIMEOUT_MS = 5000


class _Connection(sqlite3.Connection):
    """sqlite3.Connection subclass carrying the resolved filesystem path (None for :memory:)."""

    db_path: str | None = None


def connect(path: str | Path) -> sqlite3.Connection:
    path_str = str(path)
    if path_str == ":memory:" or path_str.startswith("file::memory:"):
        conn = sqlite3.connect(path_str, check_same_thread=False, factory=_Connection)
        conn.db_path = None
    else:
        resolved = Path(path).resolve()
        resolved.parent.mkdir(parents=True, exist_ok=True)
        conn = sqlite3.connect(str(resolved), check_same_thread=False, factory=_Connection)
        conn.db_path = str(resolved)
    conn.row_factory = sqlite3.Row
    conn.execute(f"PRAGMA busy_timeout = {BUSY_TIMEOUT_MS}")
    conn.execute("PRAGMA journal_mode = WAL")
    conn.execute("PRAGMA synchronous = NORMAL")
    conn.execute("PRAGMA foreign_keys = ON")
    return conn


def init_db(conn: sqlite3.Connection) -> None:
    conn.executescript(SCHEMA)
    _migrate(conn)
    conn.commit()


def get_conn() -> Iterator[sqlite3.Connection]:
    """FastAPI dependency. Reads the path at call time so tests can override settings."""
    conn = connect(config.settings.db_path)
    try:
        yield conn
    except BaseException:
        conn.rollback()
        raise
    finally:
        conn.close()
