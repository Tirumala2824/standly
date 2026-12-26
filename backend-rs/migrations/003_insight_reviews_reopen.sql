-- Allow append-only 'reopened' decisions in insight_reviews while preserving existing rows.

CREATE TABLE insight_reviews_new (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    insight_id TEXT NOT NULL,
    kind TEXT NOT NULL,
    decision TEXT NOT NULL CHECK (decision IN
        ('accepted', 'dismissed', 'deferred', 'resolved', 'clarification_requested', 'edited', 'reopened')),
    reason TEXT,
    note TEXT,
    edited_summary TEXT,
    reviewer_id TEXT NOT NULL,
    reviewer_name TEXT NOT NULL,
    insight_snapshot TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);

INSERT INTO insight_reviews_new (
    id, insight_id, kind, decision, reason, note, edited_summary,
    reviewer_id, reviewer_name, insight_snapshot, created_at
)
SELECT
    id, insight_id, kind, decision, reason, note, edited_summary,
    reviewer_id, reviewer_name, insight_snapshot, created_at
FROM insight_reviews;

DROP TABLE insight_reviews;
ALTER TABLE insight_reviews_new RENAME TO insight_reviews;
CREATE INDEX IF NOT EXISTS idx_insight_reviews ON insight_reviews(insight_id, id);
