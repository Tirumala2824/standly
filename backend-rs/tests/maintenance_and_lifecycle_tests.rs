use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::str::FromStr;
use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use standly_api::config::{Config, ConfigError, RunMode};
use standly_api::db;
use standly_api::maintenance::{
    run_maintenance_cycle, spawn_maintenance_worker, MaintenancePolicy,
};
use tempfile::TempDir;

fn base_config(dir: &TempDir) -> Config {
    Config {
        mode: RunMode::Local,
        bind_addr: "127.0.0.1:0".into(),
        db_path: dir.path().join("maint.db"),
        seeds_dir: PathBuf::from("../seeds"),
        ai_service_url: "http://127.0.0.1:19999".into(),
        internal_token: "test-int".into(),
        session_secret: "a".repeat(64),
        connector_encryption_key: "c".repeat(64),
        bolna_webhook_secret: Some("wh-check-123".into()),
        bolna_webhook_allowed_ips: vec![],
        bolna_api_key: None,
        bolna_base_url: "https://api.bolna.ai".into(),
        bolna_agent_id: None,
        bolna_from_number: None,
        calling_window: "00:00-23:59".into(),
        demo_now: None,
        transcript_retention_days: 30,
        webhook_retention_days: 30,
        session_prune_grace_days: 7,
        maintenance_interval_secs: 3600,
        cors_origins: vec!["http://localhost:3000".into()],
        proxy_hops: 0,
        session_ttl_seconds: 3600,
        login_rate_limit_per_min: 100,
        webhook_rate_limit_per_min: 100,
        mcp_stdio_allowlist: vec![],
        mcp_default_timeout_ms: 15_000,
        mcp_max_timeout_ms: 60_000,
        mcp_stdio_max_memory_mb: 256,
        mcp_require_approval_writes: true,
    }
}

#[test]
fn test_config_retention_validation_rejects_zero_and_negative() {
    let dir = TempDir::new().unwrap();
    let valid = base_config(&dir);
    assert!(valid.validate_retention().is_ok());

    let mut zero_transcript = base_config(&dir);
    zero_transcript.transcript_retention_days = 0;
    assert!(matches!(
        zero_transcript.validate_retention(),
        Err(ConfigError::InvalidConfig(msg)) if msg.contains("STANDLY_TRANSCRIPT_RETENTION_DAYS")
    ));

    let mut neg_transcript = base_config(&dir);
    neg_transcript.transcript_retention_days = -5;
    assert!(matches!(
        neg_transcript.validate_retention(),
        Err(ConfigError::InvalidConfig(msg)) if msg.contains("STANDLY_TRANSCRIPT_RETENTION_DAYS")
    ));

    let mut zero_webhook = base_config(&dir);
    zero_webhook.webhook_retention_days = 0;
    assert!(matches!(
        zero_webhook.validate_retention(),
        Err(ConfigError::InvalidConfig(msg)) if msg.contains("STANDLY_WEBHOOK_RETENTION_DAYS")
    ));

    let mut zero_grace = base_config(&dir);
    zero_grace.session_prune_grace_days = 0;
    assert!(matches!(
        zero_grace.validate_retention(),
        Err(ConfigError::InvalidConfig(msg)) if msg.contains("STANDLY_SESSION_PRUNE_GRACE_DAYS")
    ));

    let mut zero_interval = base_config(&dir);
    zero_interval.maintenance_interval_secs = 0;
    assert!(matches!(
        zero_interval.validate_retention(),
        Err(ConfigError::InvalidConfig(msg)) if msg.contains("STANDLY_MAINTENANCE_INTERVAL_SECS")
    ));
}

#[test]
fn test_binary_startup_fails_fast_on_invalid_retention_env() {
    let bin = env!("CARGO_BIN_EXE_standly-api");
    let cases = [
        ("STANDLY_TRANSCRIPT_RETENTION_DAYS", "0"),
        ("STANDLY_TRANSCRIPT_RETENTION_DAYS", "-7"),
        ("STANDLY_TRANSCRIPT_RETENTION_DAYS", "not-a-number"),
        ("STANDLY_WEBHOOK_RETENTION_DAYS", "0"),
        ("STANDLY_SESSION_PRUNE_GRACE_DAYS", "-1"),
        ("STANDLY_MAINTENANCE_INTERVAL_SECS", "0"),
    ];

    for (var, val) in cases {
        let dir = TempDir::new().unwrap();
        let output = Command::new(bin)
            .env("STANDLY_MODE", "local")
            .env("STANDLY_DB_PATH", dir.path().join("fail.db"))
            .env("STANDLY_BIND_ADDR", "127.0.0.1:0")
            .env(var, val)
            .output()
            .expect("failed to execute standly-api binary");

        assert!(
            !output.status.success(),
            "expected non-zero exit for {var}={val}, got {:?}",
            output.status
        );
        let combined = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            combined.contains(var),
            "expected error output to mention {var}, got: {combined}"
        );
    }
}

#[tokio::test]
async fn test_maintenance_purges_expired_transcripts_and_preserves_structured_data() {
    let dir = TempDir::new().unwrap();
    let pool = db::init_pool(&dir.path().join("transcripts.db"))
        .await
        .unwrap();

    let emp1: i64 = sqlx::query(
        "INSERT INTO employees (team_id, name, phone, consent, role) VALUES (1, 'Alice', '+91-90000-0001', 1, 'Engineer')",
    )
    .execute(&pool)
    .await
    .unwrap()
    .last_insert_rowid();
    let emp2: i64 = sqlx::query(
        "INSERT INTO employees (team_id, name, phone, consent, role) VALUES (1, 'Bob', '+91-90000-0002', 1, 'Engineer')",
    )
    .execute(&pool)
    .await
    .unwrap()
    .last_insert_rowid();

    // 3 expired calls (2 by call_date, 1 with NULL call_date by created_at) + 1 fresh call
    let old_call_1: i64 = sqlx::query(
        "INSERT INTO calls (employee_id, execution_id, status, source, call_date, transcript, created_at)
         VALUES (?, 'exec-old-1', 'completed', 'live', '2026-10-01', 'old transcript 1', '2026-10-01 09:00:00')",
    )
    .bind(emp1)
    .execute(&pool)
    .await
    .unwrap()
    .last_insert_rowid();

    let old_call_2: i64 = sqlx::query(
        "INSERT INTO calls (employee_id, execution_id, status, source, call_date, transcript, created_at)
         VALUES (?, 'exec-old-2', 'completed', 'live', '2026-10-15', 'old transcript 2', '2026-10-15 09:00:00')",
    )
    .bind(emp1)
    .execute(&pool)
    .await
    .unwrap()
    .last_insert_rowid();

    let old_call_null_date: i64 = sqlx::query(
        "INSERT INTO calls (employee_id, execution_id, status, source, call_date, transcript, created_at)
         VALUES (?, 'exec-old-3', 'completed', 'live', NULL, 'old transcript 3', '2026-10-20 09:00:00')",
    )
    .bind(emp1)
    .execute(&pool)
    .await
    .unwrap()
    .last_insert_rowid();

    let fresh_call: i64 = sqlx::query(
        "INSERT INTO calls (employee_id, execution_id, status, source, call_date, transcript, created_at)
         VALUES (?, 'exec-fresh-1', 'completed', 'live', '2026-12-20', 'fresh transcript', '2026-12-20 09:00:00')",
    )
    .bind(emp1)
    .execute(&pool)
    .await
    .unwrap()
    .last_insert_rowid();

    // Structured standup data linked to old_call_1 must remain intact
    let update_id: i64 = sqlx::query(
        "INSERT INTO updates (employee_id, call_id, update_date, yesterday_update, today_plan)
         VALUES (?, ?, '2026-10-01', 'Finished auth', 'Deploy staging')",
    )
    .bind(emp1)
    .bind(old_call_1)
    .execute(&pool)
    .await
    .unwrap()
    .last_insert_rowid();

    let commit_id: i64 = sqlx::query(
        "INSERT INTO commitments (employee_id, source_update_id, description)
         VALUES (?, ?, 'Deploy staging')",
    )
    .bind(emp1)
    .bind(update_id)
    .execute(&pool)
    .await
    .unwrap()
    .last_insert_rowid();

    let promise_id: i64 = sqlx::query(
        "INSERT INTO promises (owner_id, beneficiary_id, subject, source_update_id)
         VALUES (?, ?, 'API spec', ?)",
    )
    .bind(emp1)
    .bind(emp2)
    .bind(update_id)
    .execute(&pool)
    .await
    .unwrap()
    .last_insert_rowid();

    let now = DateTime::parse_from_rfc3339("2026-12-26T12:00:00Z")
        .unwrap()
        .with_timezone(&Utc);
    let policy = MaintenancePolicy {
        transcript_retention_days: 30,
        webhook_retention_days: 30,
        session_prune_grace_days: 7,
        batch_size: 2, // force multi-batch loop across 3 expired transcripts
    };

    let report = run_maintenance_cycle(&pool, now, policy).await.unwrap();
    assert_eq!(report.transcripts_purged, 3);
    assert_eq!(report.expired_sessions_pruned, 0);
    assert_eq!(report.revoked_sessions_pruned, 0);
    assert_eq!(report.webhook_events_pruned, 0);

    for cid in [old_call_1, old_call_2, old_call_null_date] {
        let (transcript, purged_at): (Option<String>, Option<String>) =
            sqlx::query_as("SELECT transcript, transcript_purged_at FROM calls WHERE id = ?")
                .bind(cid)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert!(transcript.is_none(), "call {cid} transcript should be NULL");
        assert_eq!(purged_at.as_deref(), Some("2026-12-26 12:00:00"));
    }

    // Fresh call untouched
    let (fresh_tx, fresh_purged): (Option<String>, Option<String>) =
        sqlx::query_as("SELECT transcript, transcript_purged_at FROM calls WHERE id = ?")
            .bind(fresh_call)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(fresh_tx.as_deref(), Some("fresh transcript"));
    assert!(fresh_purged.is_none());

    // Structured data preserved
    let update_exists: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM updates WHERE id = ?")
        .bind(update_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    let commit_exists: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM commitments WHERE id = ?")
        .bind(commit_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    let promise_exists: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM promises WHERE id = ?")
        .bind(promise_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(update_exists, 1);
    assert_eq!(commit_exists, 1);
    assert_eq!(promise_exists, 1);

    // One structured audit_log entry written
    let audit_rows: Vec<(String, String, String, Option<String>)> = sqlx::query_as(
        "SELECT actor, action, target_type, detail FROM audit_log WHERE action = 'maintenance_cycle'",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(audit_rows.len(), 1);
    assert_eq!(audit_rows[0].0, "system:maintenance");
    assert_eq!(audit_rows[0].2, "storage");
    let detail: Value = serde_json::from_str(audit_rows[0].3.as_deref().unwrap()).unwrap();
    assert_eq!(detail["transcripts_purged"], 3);

    // Second run with nothing to purge writes no additional audit_log entry
    let second = run_maintenance_cycle(&pool, now, policy).await.unwrap();
    assert_eq!(second.total_affected(), 0);
    let audit_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM audit_log WHERE action = 'maintenance_cycle'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(audit_count, 1);
}

#[tokio::test]
async fn test_maintenance_prunes_expired_sessions_revoked_sessions_and_aged_webhooks() {
    let dir = TempDir::new().unwrap();
    let pool = db::init_pool(&dir.path().join("prune.db")).await.unwrap();

    // Seed minimal role + account for sessions FK
    sqlx::query("INSERT INTO roles (id, label) VALUES ('eng', 'Engineer')")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO auth_accounts (id, name, email, title, role_id, passcode_hash)
         VALUES ('acc-1', 'Alice', 'alice@example.com', 'Engineer', 'eng', 'hash')",
    )
    .execute(&pool)
    .await
    .unwrap();

    // Sessions:
    // 1. Active session -> keep
    // 2. Two expired sessions -> delete
    // 3. Recently revoked (2 days ago, expires in future) -> keep within 7-day grace
    // 4. Aged revoked (10 days ago, expires in future) -> delete
    sqlx::query(
        "INSERT INTO sessions (id, account_id, token_hash, csrf_token, expires_at, revoked_at) VALUES
         ('sess-active', 'acc-1', 'h-active', 'c1', '2026-12-27 12:00:00', NULL),
         ('sess-exp-1', 'acc-1', 'h-exp-1', 'c2', '2026-12-25 00:00:00', NULL),
         ('sess-exp-2', 'acc-1', 'h-exp-2', 'c3', '2026-12-26 11:00:00', NULL),
         ('sess-rev-recent', 'acc-1', 'h-rev-1', 'c4', '2026-12-28 12:00:00', '2026-12-24 12:00:00'),
         ('sess-rev-aged', 'acc-1', 'h-rev-2', 'c5', '2026-12-28 12:00:00', '2026-12-15 12:00:00')",
    )
    .execute(&pool)
    .await
    .unwrap();

    // Webhook events:
    // 2 aged (> 30 days) -> delete
    // 1 recent (5 days ago) -> keep
    sqlx::query(
        "INSERT INTO webhook_events (event_id, execution_id, provider_status, result, received_at) VALUES
         ('wh-old-1', 'ex-1', 'completed', 'processed', '2026-11-01 10:00:00'),
         ('wh-old-2', 'ex-2', 'completed', 'processed', '2026-11-20 10:00:00'),
         ('wh-recent', 'ex-3', 'completed', 'processed', '2026-12-21 10:00:00')",
    )
    .execute(&pool)
    .await
    .unwrap();

    let now = DateTime::parse_from_rfc3339("2026-12-26T12:00:00Z")
        .unwrap()
        .with_timezone(&Utc);
    let policy = MaintenancePolicy {
        transcript_retention_days: 30,
        webhook_retention_days: 30,
        session_prune_grace_days: 7,
        batch_size: 1, // test multi-batch stepping
    };

    let report = run_maintenance_cycle(&pool, now, policy).await.unwrap();
    assert_eq!(report.transcripts_purged, 0);
    assert_eq!(report.expired_sessions_pruned, 2);
    assert_eq!(report.revoked_sessions_pruned, 1);
    assert_eq!(report.webhook_events_pruned, 2);

    let remaining_sessions: Vec<String> =
        sqlx::query_scalar("SELECT id FROM sessions ORDER BY id ASC")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(remaining_sessions, vec!["sess-active", "sess-rev-recent"]);

    let remaining_webhooks: Vec<String> =
        sqlx::query_scalar("SELECT event_id FROM webhook_events ORDER BY event_id ASC")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(remaining_webhooks, vec!["wh-recent"]);

    let audit_detail: String = sqlx::query_scalar(
        "SELECT detail FROM audit_log WHERE action = 'maintenance_cycle' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let parsed: Value = serde_json::from_str(&audit_detail).unwrap();
    assert_eq!(parsed["expired_sessions_pruned"], 2);
    assert_eq!(parsed["revoked_sessions_pruned"], 1);
    assert_eq!(parsed["webhook_events_pruned"], 2);
}

#[tokio::test]
async fn test_sqlx_migrations_fresh_and_legacy_databases() {
    // 1. Fresh DB
    let dir_fresh = TempDir::new().unwrap();
    let fresh_path = dir_fresh.path().join("fresh.db");
    let pool_fresh = db::init_pool(&fresh_path).await.unwrap();
    let versions: Vec<(i64, bool)> =
        sqlx::query_as("SELECT version, success FROM _sqlx_migrations ORDER BY version ASC")
            .fetch_all(&pool_fresh)
            .await
            .unwrap();
    assert_eq!(versions, vec![(1, true), (2, true), (3, true)]);
    let idx_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'index' AND name IN (
            'idx_calls_transcript_retention',
            'idx_sessions_expires_at',
            'idx_sessions_revoked_at',
            'idx_webhook_events_received_at'
        )",
    )
    .fetch_one(&pool_fresh)
    .await
    .unwrap();
    assert_eq!(idx_count, 4);
    db::shutdown_pool(&pool_fresh).await;

    // 2. Legacy pre-002 DB (only 001_init.sql executed, no _sqlx_migrations or schema_migrations)
    let dir_pre002 = TempDir::new().unwrap();
    let pre002_path = dir_pre002.path().join("legacy_pre002.db");
    {
        let opts = SqliteConnectOptions::from_str(&format!("sqlite://{}", pre002_path.display()))
            .unwrap()
            .create_if_missing(true);
        let raw_pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(opts)
            .await
            .unwrap();
        sqlx::raw_sql(include_str!("../migrations/001_init.sql"))
            .execute(&raw_pool)
            .await
            .unwrap();
        raw_pool.close().await;
    }
    let pool_pre002 = db::init_pool(&pre002_path).await.unwrap();
    let versions_pre002: Vec<(i64, bool)> =
        sqlx::query_as("SELECT version, success FROM _sqlx_migrations ORDER BY version ASC")
            .fetch_all(&pool_pre002)
            .await
            .unwrap();
    assert_eq!(versions_pre002, vec![(1, true), (2, true), (3, true)]);
    // Confirm 002 column exists
    let _: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM connector_dispatch_approvals")
        .fetch_one(&pool_pre002)
        .await
        .unwrap();
    db::shutdown_pool(&pool_pre002).await;

    // 3. Legacy post-002 DB (001_init.sql + 002_connector_scoping.sql + schema_migrations)
    let dir_post002 = TempDir::new().unwrap();
    let post002_path = dir_post002.path().join("legacy_post002.db");
    {
        let opts = SqliteConnectOptions::from_str(&format!("sqlite://{}", post002_path.display()))
            .unwrap()
            .create_if_missing(true);
        let raw_pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(opts)
            .await
            .unwrap();
        sqlx::raw_sql(include_str!("../migrations/001_init.sql"))
            .execute(&raw_pool)
            .await
            .unwrap();
        sqlx::raw_sql(include_str!("../migrations/002_connector_scoping.sql"))
            .execute(&raw_pool)
            .await
            .unwrap();
        sqlx::query(
            "CREATE TABLE IF NOT EXISTS schema_migrations (
                version TEXT PRIMARY KEY,
                applied_at TEXT NOT NULL DEFAULT (datetime('now'))
            )",
        )
        .execute(&raw_pool)
        .await
        .unwrap();
        sqlx::query("INSERT INTO schema_migrations (version) VALUES ('002_connector_scoping')")
            .execute(&raw_pool)
            .await
            .unwrap();
        raw_pool.close().await;
    }
    let pool_post002 = db::init_pool(&post002_path).await.unwrap();
    let versions_post002: Vec<(i64, bool)> =
        sqlx::query_as("SELECT version, success FROM _sqlx_migrations ORDER BY version ASC")
            .fetch_all(&pool_post002)
            .await
            .unwrap();
    assert_eq!(versions_post002, vec![(1, true), (2, true), (3, true)]);
    db::shutdown_pool(&pool_post002).await;

    // 4. Re-opening migrated DB is idempotent
    let pool_reopen = db::init_pool(&post002_path).await.unwrap();
    let versions_reopen: Vec<(i64, bool)> =
        sqlx::query_as("SELECT version, success FROM _sqlx_migrations ORDER BY version ASC")
            .fetch_all(&pool_reopen)
            .await
            .unwrap();
    assert_eq!(versions_reopen, vec![(1, true), (2, true), (3, true)]);
    db::shutdown_pool(&pool_reopen).await;
}

#[tokio::test]
async fn test_maintenance_worker_runs_on_startup_and_stops_on_shutdown() {
    let dir = TempDir::new().unwrap();
    let cfg = base_config(&dir);
    let pool = db::init_pool(&cfg.db_path).await.unwrap();

    let emp_id: i64 = sqlx::query(
        "INSERT INTO employees (team_id, name, phone, consent, role) VALUES (1, 'WorkerEmp', '+91-90000-0003', 1, 'Engineer')",
    )
    .execute(&pool)
    .await
    .unwrap()
    .last_insert_rowid();
    let call_id: i64 = sqlx::query(
        "INSERT INTO calls (employee_id, execution_id, status, source, call_date, transcript, created_at)
         VALUES (?, 'exec-worker-1', 'completed', 'live', '2025-01-01', 'very old transcript', '2025-01-01 09:00:00')",
    )
    .bind(emp_id)
    .execute(&pool)
    .await
    .unwrap()
    .last_insert_rowid();

    let (shutdown_tx, shutdown_rx) = tokio::sync::watch::channel(false);
    let handle = spawn_maintenance_worker(pool.clone(), Arc::new(cfg), shutdown_rx);

    // Poll briefly for startup cycle to complete
    let mut purged = false;
    for _ in 0..40 {
        let tx: Option<String> = sqlx::query_scalar("SELECT transcript FROM calls WHERE id = ?")
            .bind(call_id)
            .fetch_one(&pool)
            .await
            .unwrap();
        if tx.is_none() {
            purged = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(
        purged,
        "startup maintenance cycle should purge old transcript"
    );

    shutdown_tx.send(true).unwrap();
    tokio::time::timeout(Duration::from_secs(2), handle)
        .await
        .expect("maintenance worker did not exit promptly on shutdown")
        .expect("maintenance worker task panicked");

    db::shutdown_pool(&pool).await;
}

#[cfg(unix)]
#[tokio::test]
async fn test_sigterm_graceful_shutdown_checkpoints_wal_and_closes_cleanly() {
    let bin = env!("CARGO_BIN_EXE_standly-api");
    let dir = TempDir::new().unwrap();
    let db_path = dir.path().join("sigterm.db");

    // Pick a free local port
    let probe = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = probe.local_addr().unwrap().port();
    drop(probe);

    let bind_addr = format!("127.0.0.1:{port}");
    let child = Command::new(bin)
        .env("STANDLY_MODE", "local")
        .env("STANDLY_BIND_ADDR", &bind_addr)
        .env("STANDLY_DB_PATH", &db_path)
        .env("STANDLY_SEEDS_DIR", "../seeds")
        .env("STANDLY_MAINTENANCE_INTERVAL_SECS", "3600")
        .env("RUST_LOG", "info")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("failed to spawn standly-api");

    let client = reqwest::Client::new();
    let health_url = format!("http://{bind_addr}/api/health");
    let mut ready = false;
    for _ in 0..100 {
        if let Ok(resp) = client.get(&health_url).send().await {
            if resp.status().is_success() {
                ready = true;
                break;
            }
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    if !ready {
        let _ = Command::new("kill")
            .args(["-KILL", &child.id().to_string()])
            .status();
        let output = child.wait_with_output().expect("wait failed");
        panic!(
            "standly-api did not become healthy on {health_url}; stdout:\n{}\nstderr:\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }

    // Send SIGTERM
    let pid = child.id().to_string();
    let kill_status = Command::new("kill")
        .args(["-TERM", &pid])
        .status()
        .expect("failed to send SIGTERM");
    assert!(kill_status.success(), "kill -TERM failed");

    let output = tokio::task::spawn_blocking(move || child.wait_with_output())
        .await
        .unwrap()
        .expect("failed waiting for standly-api");

    let logs = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        output.status.success(),
        "expected clean exit after SIGTERM, got {:?}; logs:\n{logs}",
        output.status
    );
    assert!(
        logs.contains("SQLite WAL checkpoint(TRUNCATE) completed"),
        "expected WAL checkpoint log, got:\n{logs}"
    );
    assert!(
        logs.contains("standly-api shut down cleanly"),
        "expected clean shutdown log, got:\n{logs}"
    );

    // Verify WAL file is either removed on close or truncated to 0 bytes
    let wal_path = PathBuf::from(format!("{}-wal", db_path.display()));
    if wal_path.exists() {
        let len = std::fs::metadata(&wal_path).unwrap().len();
        assert_eq!(len, 0, "expected WAL file to be truncated to 0 bytes");
    }
}
