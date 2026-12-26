-- Idempotent SQLite schema for Standly production multi-service architecture.
-- Structured so the storage layer can migrate cleanly to PostgreSQL.

CREATE TABLE IF NOT EXISTS teams (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL UNIQUE
);

CREATE TABLE IF NOT EXISTS employees (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    team_id INTEGER NOT NULL REFERENCES teams(id),
    name TEXT NOT NULL,
    phone TEXT NOT NULL,
    role TEXT,
    consent INTEGER NOT NULL DEFAULT 0,
    calling_window_start TEXT NOT NULL DEFAULT '10:00',
    calling_window_end TEXT NOT NULL DEFAULT '18:00',
    timezone TEXT NOT NULL DEFAULT 'Asia/Kolkata',
    language TEXT NOT NULL DEFAULT 'en',
    skip_date TEXT,
    consent_updated_at TEXT,
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE IF NOT EXISTS calls (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    employee_id INTEGER NOT NULL REFERENCES employees(id),
    execution_id TEXT UNIQUE,
    status TEXT NOT NULL DEFAULT 'queued',
    provider_status TEXT,
    source TEXT NOT NULL DEFAULT 'live',
    call_date TEXT,
    transcript TEXT,
    transcript_purged_at TEXT,
    duration_seconds REAL,
    error TEXT,
    processing_status TEXT NOT NULL DEFAULT 'pending',
    processing_error TEXT,
    last_synced_at TEXT,
    updated_at TEXT,
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE INDEX IF NOT EXISTS idx_calls_date ON calls(call_date, employee_id);

CREATE TABLE IF NOT EXISTS updates (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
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
    corrected INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE INDEX IF NOT EXISTS idx_updates_emp_date ON updates(employee_id, update_date);

CREATE TABLE IF NOT EXISTS commitments (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    employee_id INTEGER NOT NULL REFERENCES employees(id),
    source_update_id INTEGER REFERENCES updates(id),
    description TEXT NOT NULL,
    expected_date TEXT,
    status TEXT NOT NULL DEFAULT 'open',
    reported_done INTEGER NOT NULL DEFAULT 0,
    verified INTEGER NOT NULL DEFAULT 0,
    verification_method TEXT,
    verified_by TEXT,
    verified_at TEXT,
    blocker TEXT,
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    updated_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE IF NOT EXISTS commitment_events (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    commitment_id INTEGER NOT NULL REFERENCES commitments(id),
    status TEXT NOT NULL,
    note TEXT,
    source_update_id INTEGER REFERENCES updates(id),
    event_date TEXT,
    actor TEXT NOT NULL DEFAULT 'standly',
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE IF NOT EXISTS webhook_events (
    event_id TEXT PRIMARY KEY,
    execution_id TEXT,
    provider_status TEXT,
    result TEXT,
    received_at TEXT NOT NULL DEFAULT (datetime('now'))
);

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

CREATE TABLE IF NOT EXISTS insight_reviews (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    insight_id TEXT NOT NULL,
    kind TEXT NOT NULL,
    decision TEXT NOT NULL CHECK (decision IN
        ('accepted', 'dismissed', 'deferred', 'resolved', 'clarification_requested', 'edited')),
    reason TEXT,
    note TEXT,
    edited_summary TEXT,
    reviewer_id TEXT NOT NULL,
    reviewer_name TEXT NOT NULL,
    insight_snapshot TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE INDEX IF NOT EXISTS idx_insight_reviews ON insight_reviews(insight_id, id);

CREATE TABLE IF NOT EXISTS actions (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    insight_id TEXT,
    promise_id INTEGER,
    kind TEXT NOT NULL,
    description TEXT NOT NULL,
    target_employee_id INTEGER REFERENCES employees(id),
    payload TEXT NOT NULL DEFAULT '{}',
    state TEXT NOT NULL DEFAULT 'proposed',
    decided_by TEXT,
    decided_at TEXT,
    decision_note TEXT,
    delivered_call_id INTEGER,
    created_date TEXT,
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    UNIQUE (kind, insight_id, promise_id, target_employee_id)
);

CREATE TABLE IF NOT EXISTS promises (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    owner_id INTEGER NOT NULL REFERENCES employees(id),
    beneficiary_id INTEGER NOT NULL REFERENCES employees(id),
    subject TEXT NOT NULL,
    due_date TEXT,
    due_time TEXT,
    source_update_id INTEGER REFERENCES updates(id),
    quote TEXT,
    state TEXT NOT NULL DEFAULT 'open',
    created_date TEXT,
    updated_at TEXT,
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE IF NOT EXISTS person_aliases (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    alias TEXT NOT NULL,
    employee_id INTEGER NOT NULL REFERENCES employees(id),
    speaker_id INTEGER REFERENCES employees(id),
    source TEXT NOT NULL DEFAULT 'lead',
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    UNIQUE (alias, speaker_id)
);

CREATE TABLE IF NOT EXISTS corrections (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    update_id INTEGER NOT NULL REFERENCES updates(id),
    field TEXT NOT NULL,
    old_value TEXT,
    new_value TEXT,
    corrected_by TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE IF NOT EXISTS audit_log (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    actor TEXT NOT NULL,
    action TEXT NOT NULL,
    target_type TEXT NOT NULL,
    target_id TEXT,
    detail TEXT,
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);

-- RBAC & Auth tables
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
    scope TEXT NOT NULL DEFAULT 'team',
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
    active INTEGER NOT NULL DEFAULT 1,
    source TEXT NOT NULL DEFAULT 'policy_directory',
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    updated_at TEXT NOT NULL DEFAULT (datetime('now'))
);

-- Production DB-backed revocable sessions
CREATE TABLE IF NOT EXISTS sessions (
    id TEXT PRIMARY KEY,
    account_id TEXT NOT NULL REFERENCES auth_accounts(id) ON DELETE CASCADE,
    token_hash TEXT NOT NULL UNIQUE,
    csrf_token TEXT NOT NULL,
    user_agent TEXT,
    ip_address TEXT,
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    last_seen_at TEXT NOT NULL DEFAULT (datetime('now')),
    expires_at TEXT NOT NULL,
    revoked_at TEXT
);
CREATE INDEX IF NOT EXISTS idx_sessions_account ON sessions(account_id, revoked_at);
CREATE INDEX IF NOT EXISTS idx_sessions_token_hash ON sessions(token_hash);

-- Modular Connectors persistence
CREATE TABLE IF NOT EXISTS connectors (
    id TEXT PRIMARY KEY,
    kind TEXT NOT NULL,
    name TEXT NOT NULL,
    enabled INTEGER NOT NULL DEFAULT 1,
    config_json TEXT NOT NULL DEFAULT '{}',
    secrets_encrypted TEXT NOT NULL DEFAULT '',
    last_tested_at TEXT,
    last_test_ok INTEGER,
    last_test_message TEXT,
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    updated_at TEXT NOT NULL DEFAULT (datetime('now'))
);

-- Cached remote MCP tools and per-tool RBAC / approval policies
CREATE TABLE IF NOT EXISTS mcp_tools (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    connector_id TEXT NOT NULL REFERENCES connectors(id) ON DELETE CASCADE,
    tool_name TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    input_schema_json TEXT NOT NULL DEFAULT '{}',
    required_permission TEXT NOT NULL DEFAULT 'connectors:manage',
    requires_approval INTEGER NOT NULL DEFAULT 0,
    enabled INTEGER NOT NULL DEFAULT 1,
    discovered_at TEXT NOT NULL DEFAULT (datetime('now')),
    updated_at TEXT NOT NULL DEFAULT (datetime('now')),
    UNIQUE (connector_id, tool_name)
);
CREATE INDEX IF NOT EXISTS idx_mcp_tools_connector ON mcp_tools(connector_id);

-- Human-in-the-loop approval requests for MCP tool invocations
CREATE TABLE IF NOT EXISTS mcp_tool_approvals (
    id TEXT PRIMARY KEY,
    connector_id TEXT NOT NULL REFERENCES connectors(id) ON DELETE CASCADE,
    tool_name TEXT NOT NULL,
    arguments_json TEXT NOT NULL DEFAULT '{}',
    requested_by TEXT NOT NULL,
    requested_by_account_id TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'approved', 'rejected', 'executed')),
    decided_by TEXT,
    decided_at TEXT,
    decision_note TEXT,
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE INDEX IF NOT EXISTS idx_mcp_approvals_connector ON mcp_tool_approvals(connector_id, status);

INSERT OR IGNORE INTO teams (id, name) VALUES (1, 'Default Team');
