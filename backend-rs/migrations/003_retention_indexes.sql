-- Retention and maintenance pruning indexes for bounded batch cleanup.

CREATE INDEX IF NOT EXISTS idx_calls_transcript_retention
    ON calls(call_date, created_at)
    WHERE transcript IS NOT NULL;

CREATE INDEX IF NOT EXISTS idx_sessions_expires_at
    ON sessions(expires_at);

CREATE INDEX IF NOT EXISTS idx_sessions_revoked_at
    ON sessions(revoked_at)
    WHERE revoked_at IS NOT NULL;

CREATE INDEX IF NOT EXISTS idx_webhook_events_received_at
    ON webhook_events(received_at);
