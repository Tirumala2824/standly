-- Connector team scoping, role restrictions, and dispatch approval queue.

ALTER TABLE connectors ADD COLUMN team_id TEXT NOT NULL DEFAULT '';
ALTER TABLE connectors ADD COLUMN scopes TEXT NOT NULL DEFAULT '[]';
ALTER TABLE connectors ADD COLUMN allowed_roles TEXT NOT NULL DEFAULT '[]';
ALTER TABLE connectors ADD COLUMN require_approval INTEGER NOT NULL DEFAULT 0;

CREATE INDEX IF NOT EXISTS idx_connectors_team ON connectors(team_id);

CREATE TABLE IF NOT EXISTS connector_dispatch_approvals (
    id TEXT PRIMARY KEY,
    connector_id TEXT NOT NULL REFERENCES connectors(id) ON DELETE CASCADE,
    event TEXT NOT NULL,
    payload_json TEXT NOT NULL DEFAULT '{}',
    requested_by TEXT NOT NULL,
    requested_by_account_id TEXT NOT NULL,
    team_id TEXT NOT NULL DEFAULT '',
    state TEXT NOT NULL DEFAULT 'pending' CHECK (state IN ('pending', 'approved', 'rejected', 'consumed')),
    decided_by TEXT,
    decided_at TEXT,
    decision_note TEXT,
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE INDEX IF NOT EXISTS idx_connector_approvals_conn ON connector_dispatch_approvals(connector_id, state);
