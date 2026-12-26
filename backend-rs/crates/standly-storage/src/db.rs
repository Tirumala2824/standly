use sqlx::{
    sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous},
    SqlitePool,
};
use std::path::Path;
use std::str::FromStr;
use std::time::Duration;

const INIT_SQL: &str = include_str!("../../../migrations/001_init.sql");
const CONNECTOR_SCOPING_SQL: &str = include_str!("../../../migrations/002_connector_scoping.sql");
const EMPLOYEE_ACCOUNT_LINK_SQL: &str =
    include_str!("../../../migrations/003_employee_account_link.sql");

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
        "SELECT version FROM schema_migrations WHERE version = '003_employee_account_link'",
    )
    .fetch_optional(pool)
    .await?;

    if applied_003.is_none() {
        let emp_cols: Vec<(String,)> =
            sqlx::query_as("SELECT name FROM pragma_table_info('employees')")
                .fetch_all(pool)
                .await?;
        let emp_col_names: std::collections::HashSet<String> =
            emp_cols.into_iter().map(|(c,)| c).collect();
        if !emp_col_names.contains("account_id") {
            sqlx::raw_sql(EMPLOYEE_ACCOUNT_LINK_SQL)
                .execute(pool)
                .await?;
        } else {
            sqlx::query(
                "CREATE UNIQUE INDEX IF NOT EXISTS idx_employees_account_id
                 ON employees(account_id)
                 WHERE account_id IS NOT NULL",
            )
            .execute(pool)
            .await?;
            backfill_employee_account_links(pool).await?;
        }
        sqlx::query(
            "INSERT OR IGNORE INTO schema_migrations (version) VALUES ('003_employee_account_link')",
        )
        .execute(pool)
        .await?;
    }

    Ok(())
}

pub async fn backfill_employee_account_links(pool: &SqlitePool) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE employees
         SET account_id = (
             SELECT a.id
             FROM auth_accounts a
             WHERE lower(trim(a.name)) = lower(trim(employees.name))
               AND (SELECT COUNT(*) FROM auth_accounts a2 WHERE lower(trim(a2.name)) = lower(trim(employees.name))) = 1
               AND (SELECT COUNT(*) FROM employees e2 WHERE lower(trim(e2.name)) = lower(trim(employees.name))) = 1
               AND NOT EXISTS (SELECT 1 FROM employees e3 WHERE e3.account_id = a.id)
         )
         WHERE account_id IS NULL
           AND EXISTS (
             SELECT 1
             FROM auth_accounts a
             WHERE lower(trim(a.name)) = lower(trim(employees.name))
               AND (SELECT COUNT(*) FROM auth_accounts a2 WHERE lower(trim(a2.name)) = lower(trim(employees.name))) = 1
               AND (SELECT COUNT(*) FROM employees e2 WHERE lower(trim(e2.name)) = lower(trim(employees.name))) = 1
               AND NOT EXISTS (SELECT 1 FROM employees e3 WHERE e3.account_id = a.id)
           )",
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
