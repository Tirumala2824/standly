use sqlx::{
    sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous},
    SqlitePool,
};
use std::path::Path;
use std::str::FromStr;
use std::time::Duration;

const INIT_SQL: &str = include_str!("../../../migrations/001_init.sql");

pub async fn init_pool(db_path: &Path) -> Result<SqlitePool, sqlx::Error> {
    if let Some(parent) = db_path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).ok();
        }
    }

    let url = if db_path.to_string_lossy() == ":memory:" {
        "sqlite::memory:".to_string()
    } else {
        format!("sqlite://{}", db_path.to_string_lossy())
    };

    let options = SqliteConnectOptions::from_str(&url)?
        .create_if_missing(true)
        .journal_mode(SqliteJournalMode::Wal)
        .synchronous(SqliteSynchronous::Normal)
        .busy_timeout(Duration::from_secs(5))
        .foreign_keys(true);

    let max_conns = if url == "sqlite::memory:" { 1 } else { 8 };
    let pool = SqlitePoolOptions::new()
        .max_connections(max_conns)
        .connect_with(options)
        .await?;

    run_migrations(&pool).await?;
    Ok(pool)
}

pub async fn run_migrations(pool: &SqlitePool) -> Result<(), sqlx::Error> {
    sqlx::raw_sql(INIT_SQL).execute(pool).await?;

    let existing_cols: Vec<(String,)> =
        sqlx::query_as("SELECT name FROM pragma_table_info('auth_accounts')")
            .fetch_all(pool)
            .await?;
    let col_names: std::collections::HashSet<String> =
        existing_cols.into_iter().map(|(c,)| c).collect();
    if !col_names.contains("active") {
        sqlx::query("ALTER TABLE auth_accounts ADD COLUMN active INTEGER NOT NULL DEFAULT 1")
            .execute(pool)
            .await?;
    }
    if !col_names.contains("updated_at") {
        sqlx::query(
            "ALTER TABLE auth_accounts ADD COLUMN updated_at TEXT NOT NULL DEFAULT (datetime('now'))",
        )
        .execute(pool)
        .await?;
    }
    Ok(())
}

pub async fn audit_log(
    pool: &SqlitePool,
    actor: &str,
    action: &str,
    target_type: &str,
    target_id: Option<&str>,
    detail: Option<&str>,
) {
    let _ = sqlx::query(
        "INSERT INTO audit_log (actor, action, target_type, target_id, detail) VALUES (?, ?, ?, ?, ?)",
    )
    .bind(actor)
    .bind(action)
    .bind(target_type)
    .bind(target_id)
    .bind(detail)
    .execute(pool)
    .await;
}

pub async fn health_check(pool: &SqlitePool) -> bool {
    sqlx::query_scalar::<_, i64>("SELECT 1")
        .fetch_one(pool)
        .await
        .is_ok()
}

#[allow(clippy::too_many_arguments)]
pub async fn propose_action(
    pool: &SqlitePool,
    kind: &str,
    description: &str,
    insight_id: Option<&str>,
    promise_id: Option<i64>,
    target_employee_id: Option<i64>,
    payload: &serde_json::Value,
    created_date: Option<&str>,
) -> Result<i64, sqlx::Error> {
    let existing: Option<i64> = sqlx::query_scalar(
        "SELECT id FROM actions
         WHERE kind = ?
           AND COALESCE(insight_id, '') = COALESCE(?, '')
           AND COALESCE(promise_id, -1) = COALESCE(?, -1)
           AND COALESCE(target_employee_id, -1) = COALESCE(?, -1)
         LIMIT 1",
    )
    .bind(kind)
    .bind(insight_id)
    .bind(promise_id)
    .bind(target_employee_id)
    .fetch_optional(pool)
    .await?;

    if let Some(id) = existing {
        return Ok(id);
    }

    let payload_str = serde_json::to_string(payload).unwrap_or_else(|_| "{}".into());
    let res = sqlx::query(
        "INSERT OR IGNORE INTO actions (insight_id, promise_id, kind, description, target_employee_id, payload, created_date)
         VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(insight_id)
    .bind(promise_id)
    .bind(kind)
    .bind(description)
    .bind(target_employee_id)
    .bind(payload_str)
    .bind(created_date)
    .execute(pool)
    .await?;

    Ok(res.last_insert_rowid())
}
