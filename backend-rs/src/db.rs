pub use standly_storage::db::{audit_log, health_check, init_pool, run_migrations, shutdown_pool};

#[allow(clippy::too_many_arguments)]
pub async fn propose_action(
    pool: &sqlx::SqlitePool,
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
