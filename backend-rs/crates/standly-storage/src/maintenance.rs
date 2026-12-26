use chrono::{DateTime, Duration, Utc};
use serde::Serialize;
use serde_json::json;
use sqlx::SqlitePool;

use crate::db::audit_log;

pub const DEFAULT_MAINTENANCE_BATCH_SIZE: i64 = 500;

#[derive(Debug, Clone, Copy)]
pub struct MaintenancePolicy {
    pub transcript_retention_days: i64,
    pub webhook_retention_days: i64,
    pub session_prune_grace_days: i64,
    pub batch_size: i64,
}

impl MaintenancePolicy {
    pub fn new(
        transcript_retention_days: i64,
        webhook_retention_days: i64,
        session_prune_grace_days: i64,
    ) -> Self {
        Self {
            transcript_retention_days,
            webhook_retention_days,
            session_prune_grace_days,
            batch_size: DEFAULT_MAINTENANCE_BATCH_SIZE,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct MaintenanceReport {
    pub transcripts_purged: u64,
    pub expired_sessions_pruned: u64,
    pub revoked_sessions_pruned: u64,
    pub webhook_events_pruned: u64,
}

impl MaintenanceReport {
    pub fn total_affected(&self) -> u64 {
        self.transcripts_purged
            + self.expired_sessions_pruned
            + self.revoked_sessions_pruned
            + self.webhook_events_pruned
    }
}

pub async fn purge_expired_transcripts(
    pool: &SqlitePool,
    now: DateTime<Utc>,
    retention_days: i64,
    batch_size: i64,
) -> Result<u64, sqlx::Error> {
    let limit = batch_size.max(1);
    let now_ts = now.format("%Y-%m-%d %H:%M:%S").to_string();
    let cutoff = now - Duration::days(retention_days.max(1));
    let cutoff_date = cutoff.format("%Y-%m-%d").to_string();
    let cutoff_ts = cutoff.format("%Y-%m-%d %H:%M:%S").to_string();

    let mut total = 0u64;
    loop {
        let mut tx = pool.begin().await?;
        let res = sqlx::query(
            "UPDATE calls
             SET transcript = NULL,
                 transcript_purged_at = ?,
                 updated_at = ?
             WHERE id IN (
                 SELECT id FROM calls
                 WHERE transcript IS NOT NULL
                   AND (
                       (call_date IS NOT NULL AND call_date != '' AND call_date < ?)
                       OR created_at <= ?
                   )
                 ORDER BY id ASC
                 LIMIT ?
             )",
        )
        .bind(&now_ts)
        .bind(&now_ts)
        .bind(&cutoff_date)
        .bind(&cutoff_ts)
        .bind(limit)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;

        let affected = res.rows_affected();
        total += affected;
        if affected < limit as u64 {
            break;
        }
    }
    Ok(total)
}

pub async fn prune_expired_sessions(
    pool: &SqlitePool,
    now: DateTime<Utc>,
    batch_size: i64,
) -> Result<u64, sqlx::Error> {
    let limit = batch_size.max(1);
    let now_ts = now.format("%Y-%m-%d %H:%M:%S").to_string();

    let mut total = 0u64;
    loop {
        let mut tx = pool.begin().await?;
        let res = sqlx::query(
            "DELETE FROM sessions
             WHERE id IN (
                 SELECT id FROM sessions
                 WHERE expires_at <= ?
                 ORDER BY expires_at ASC
                 LIMIT ?
             )",
        )
        .bind(&now_ts)
        .bind(limit)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;

        let affected = res.rows_affected();
        total += affected;
        if affected < limit as u64 {
            break;
        }
    }
    Ok(total)
}

pub async fn prune_revoked_sessions(
    pool: &SqlitePool,
    now: DateTime<Utc>,
    grace_days: i64,
    batch_size: i64,
) -> Result<u64, sqlx::Error> {
    let limit = batch_size.max(1);
    let cutoff_ts = (now - Duration::days(grace_days.max(1)))
        .format("%Y-%m-%d %H:%M:%S")
        .to_string();

    let mut total = 0u64;
    loop {
        let mut tx = pool.begin().await?;
        let res = sqlx::query(
            "DELETE FROM sessions
             WHERE id IN (
                 SELECT id FROM sessions
                 WHERE revoked_at IS NOT NULL AND revoked_at <= ?
                 ORDER BY revoked_at ASC
                 LIMIT ?
             )",
        )
        .bind(&cutoff_ts)
        .bind(limit)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;

        let affected = res.rows_affected();
        total += affected;
        if affected < limit as u64 {
            break;
        }
    }
    Ok(total)
}

pub async fn prune_webhook_events(
    pool: &SqlitePool,
    now: DateTime<Utc>,
    retention_days: i64,
    batch_size: i64,
) -> Result<u64, sqlx::Error> {
    let limit = batch_size.max(1);
    let cutoff_ts = (now - Duration::days(retention_days.max(1)))
        .format("%Y-%m-%d %H:%M:%S")
        .to_string();

    let mut total = 0u64;
    loop {
        let mut tx = pool.begin().await?;
        let res = sqlx::query(
            "DELETE FROM webhook_events
             WHERE event_id IN (
                 SELECT event_id FROM webhook_events
                 WHERE received_at <= ?
                 ORDER BY received_at ASC
                 LIMIT ?
             )",
        )
        .bind(&cutoff_ts)
        .bind(limit)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;

        let affected = res.rows_affected();
        total += affected;
        if affected < limit as u64 {
            break;
        }
    }
    Ok(total)
}

pub async fn run_maintenance_cycle(
    pool: &SqlitePool,
    now: DateTime<Utc>,
    policy: MaintenancePolicy,
) -> Result<MaintenanceReport, sqlx::Error> {
    let transcripts_purged = purge_expired_transcripts(
        pool,
        now,
        policy.transcript_retention_days,
        policy.batch_size,
    )
    .await?;
    let expired_sessions_pruned = prune_expired_sessions(pool, now, policy.batch_size).await?;
    let revoked_sessions_pruned = prune_revoked_sessions(
        pool,
        now,
        policy.session_prune_grace_days,
        policy.batch_size,
    )
    .await?;
    let webhook_events_pruned =
        prune_webhook_events(pool, now, policy.webhook_retention_days, policy.batch_size).await?;

    let report = MaintenanceReport {
        transcripts_purged,
        expired_sessions_pruned,
        revoked_sessions_pruned,
        webhook_events_pruned,
    };

    if report.total_affected() > 0 {
        let detail = json!({
            "transcripts_purged": report.transcripts_purged,
            "expired_sessions_pruned": report.expired_sessions_pruned,
            "revoked_sessions_pruned": report.revoked_sessions_pruned,
            "webhook_events_pruned": report.webhook_events_pruned,
            "transcript_retention_days": policy.transcript_retention_days,
            "session_prune_grace_days": policy.session_prune_grace_days,
            "webhook_retention_days": policy.webhook_retention_days,
        })
        .to_string();
        audit_log(
            pool,
            "system:maintenance",
            "maintenance_cycle",
            "storage",
            None,
            Some(&detail),
        )
        .await;
    }

    Ok(report)
}
