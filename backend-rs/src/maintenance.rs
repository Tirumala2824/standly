use std::sync::Arc;
use std::time::Duration;

use chrono::Utc;
use sqlx::SqlitePool;
use tokio::sync::watch;
use tokio::task::JoinHandle;
use tokio::time::MissedTickBehavior;

pub use standly_storage::maintenance::{
    prune_expired_sessions, prune_revoked_sessions, prune_webhook_events,
    purge_expired_transcripts, run_maintenance_cycle, MaintenancePolicy, MaintenanceReport,
    DEFAULT_MAINTENANCE_BATCH_SIZE,
};

use crate::config::Config;

pub fn policy_from_config(config: &Config) -> MaintenancePolicy {
    MaintenancePolicy::new(
        config.transcript_retention_days,
        config.webhook_retention_days,
        config.session_prune_grace_days,
    )
}

pub async fn run_once(
    pool: &SqlitePool,
    config: &Config,
) -> Result<MaintenanceReport, sqlx::Error> {
    let now = config.now_ist().with_timezone(&Utc);
    run_maintenance_cycle(pool, now, policy_from_config(config)).await
}

pub fn spawn_maintenance_worker(
    pool: SqlitePool,
    config: Arc<Config>,
    mut shutdown_rx: watch::Receiver<bool>,
) -> JoinHandle<()> {
    let interval_secs = config.maintenance_interval_secs.max(1);
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(Duration::from_secs(interval_secs));
        ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);
        tracing::info!(
            interval_secs,
            transcript_retention_days = config.transcript_retention_days,
            webhook_retention_days = config.webhook_retention_days,
            session_prune_grace_days = config.session_prune_grace_days,
            "maintenance worker started"
        );

        loop {
            tokio::select! {
                biased;
                changed = shutdown_rx.changed() => {
                    if changed.is_err() || *shutdown_rx.borrow() {
                        tracing::info!("maintenance worker stopping");
                        break;
                    }
                }
                _ = ticker.tick() => {
                    if *shutdown_rx.borrow() {
                        tracing::info!("maintenance worker stopping");
                        break;
                    }
                    match run_once(&pool, &config).await {
                        Ok(report) => {
                            if report.total_affected() > 0 {
                                tracing::info!(
                                    transcripts_purged = report.transcripts_purged,
                                    expired_sessions_pruned = report.expired_sessions_pruned,
                                    revoked_sessions_pruned = report.revoked_sessions_pruned,
                                    webhook_events_pruned = report.webhook_events_pruned,
                                    "maintenance cycle completed"
                                );
                            } else {
                                tracing::debug!("maintenance cycle completed with no rows affected");
                            }
                        }
                        Err(err) => {
                            tracing::warn!(error = %err, "maintenance cycle failed");
                        }
                    }
                }
            }
        }
    })
}
