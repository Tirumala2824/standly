use sqlx::{
    sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous},
    SqlitePool,
};
use std::path::Path;
use std::str::FromStr;
use std::time::Duration;

const INIT_SQL: &str = include_str!("../../../migrations/001_init.sql");
const CONNECTOR_SCOPING_SQL: &str = include_str!("../../../migrations/002_connector_scoping.sql");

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
    if !col_names.contains("employee_id") {
        sqlx::query(
            "ALTER TABLE auth_accounts ADD COLUMN employee_id INTEGER REFERENCES employees(id) ON DELETE SET NULL",
        )
        .execute(pool)
        .await?;
    }

    // Track and apply 002_connector_scoping.sql idempotently
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS schema_migrations (
            version TEXT PRIMARY KEY,
            applied_at TEXT NOT NULL DEFAULT (datetime('now'))
        )",
    )
    .execute(pool)
    .await?;

    let applied_002: Option<(String,)> = sqlx::query_as(
        "SELECT version FROM schema_migrations WHERE version = '002_connector_scoping'",
    )
    .fetch_optional(pool)
    .await?;

    if applied_002.is_none() {
        let conn_cols: Vec<(String,)> =
            sqlx::query_as("SELECT name FROM pragma_table_info('connectors')")
                .fetch_all(pool)
                .await?;
        let conn_col_names: std::collections::HashSet<String> =
            conn_cols.into_iter().map(|(c,)| c).collect();
        if !conn_col_names.contains("team_id") {
            sqlx::raw_sql(CONNECTOR_SCOPING_SQL).execute(pool).await?;
        }
        sqlx::query(
            "INSERT OR IGNORE INTO schema_migrations (version) VALUES ('002_connector_scoping')",
        )
        .execute(pool)
        .await?;
    }

    let applied_003: Option<(String,)> = sqlx::query_as(
        "SELECT version FROM schema_migrations WHERE version = '003_auth_accounts_employee_id'",
    )
    .fetch_optional(pool)
    .await?;

    if applied_003.is_none() {
        backfill_unambiguous_employee_links(pool).await?;
        sqlx::query(
            "INSERT OR IGNORE INTO schema_migrations (version) VALUES ('003_auth_accounts_employee_id')",
        )
        .execute(pool)
        .await?;
    }

    Ok(())
}

/// Links `auth_accounts.employee_id` only where there is an unambiguous 1-to-1
/// case-insensitive name match between `auth_accounts` and `employees`.
pub async fn backfill_unambiguous_employee_links(pool: &SqlitePool) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE auth_accounts
         SET employee_id = (
             SELECT e.id
             FROM employees e
             WHERE lower(trim(e.name)) = lower(trim(auth_accounts.name))
         )
         WHERE employee_id IS NULL
           AND (
               SELECT COUNT(*)
               FROM employees e
               WHERE lower(trim(e.name)) = lower(trim(auth_accounts.name))
           ) = 1
           AND (
               SELECT COUNT(*)
               FROM auth_accounts a2
               WHERE lower(trim(a2.name)) = lower(trim(auth_accounts.name))
           ) = 1",
    )
    .execute(pool)
    .await?;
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
