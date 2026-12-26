use sqlx::{Row, SqliteExecutor, SqlitePool};
use standly_domain::{AppResult, ExtractedUpdate};

use crate::map_sqlx_err;

pub struct WebhookCallRow {
    pub id: i64,
    pub employee_id: i64,
    pub call_date: Option<String>,
}

pub async fn has_finalized_webhook_event(pool: &SqlitePool, event_key: &str) -> AppResult<bool> {
    let existing: Option<i64> = sqlx::query_scalar(
        "SELECT 1 FROM webhook_events WHERE event_id = ? AND result IS NOT NULL LIMIT 1",
    )
    .bind(event_key)
    .fetch_optional(pool)
    .await
    .map_err(map_sqlx_err)?;
    Ok(existing.is_some())
}

pub async fn record_finalized_webhook_event<'e, E>(
    executor: E,
    event_key: &str,
    execution_id: Option<&str>,
    raw_status: &str,
    result: &str,
) -> AppResult<bool>
where
    E: SqliteExecutor<'e>,
{
    let res = sqlx::query(
        "INSERT INTO webhook_events (event_id, execution_id, provider_status, result)
         VALUES (?, ?, ?, ?)
         ON CONFLICT(event_id) DO UPDATE SET
             execution_id = COALESCE(excluded.execution_id, webhook_events.execution_id),
             provider_status = excluded.provider_status,
             result = excluded.result
         WHERE webhook_events.result IS NULL",
    )
    .bind(event_key)
    .bind(execution_id)
    .bind(raw_status)
    .bind(result)
    .execute(executor)
    .await
    .map_err(map_sqlx_err)?;
    Ok(res.rows_affected() > 0)
}

pub async fn record_webhook_event(
    pool: &SqlitePool,
    event_key: &str,
    execution_id: Option<&str>,
    raw_status: &str,
) -> AppResult<bool> {
    let res = sqlx::query(
        "INSERT OR IGNORE INTO webhook_events (event_id, execution_id, provider_status) VALUES (?, ?, ?)",
    )
    .bind(event_key)
    .bind(execution_id)
    .bind(raw_status)
    .execute(pool)
    .await
    .map_err(map_sqlx_err)?;
    Ok(res.rows_affected() > 0)
}

pub async fn set_webhook_result(pool: &SqlitePool, event_key: &str, result: &str) {
    let _ = sqlx::query("UPDATE webhook_events SET result = ? WHERE event_id = ?")
        .bind(result)
        .bind(event_key)
        .execute(pool)
        .await;
}

pub async fn set_webhook_result_tx<'e, E>(
    executor: E,
    event_key: &str,
    result: &str,
) -> AppResult<()>
where
    E: SqliteExecutor<'e>,
{
    sqlx::query("UPDATE webhook_events SET result = ? WHERE event_id = ?")
        .bind(result)
        .bind(event_key)
        .execute(executor)
        .await
        .map_err(map_sqlx_err)?;
    Ok(())
}

pub async fn find_call_by_execution_id(
    pool: &SqlitePool,
    exec_id: &str,
) -> AppResult<Option<WebhookCallRow>> {
    let row = sqlx::query("SELECT id, employee_id, call_date FROM calls WHERE execution_id = ?")
        .bind(exec_id)
        .fetch_optional(pool)
        .await
        .map_err(map_sqlx_err)?;
    Ok(row.map(|r| WebhookCallRow {
        id: r.get("id"),
        employee_id: r.get("employee_id"),
        call_date: r.get("call_date"),
    }))
}

pub async fn update_call_status(
    pool: &SqlitePool,
    call_id: i64,
    mapped_status: &str,
    raw_status: &str,
    redacted: Option<&str>,
) -> AppResult<()> {
    sqlx::query(
        "UPDATE calls SET status = ?, provider_status = ?, transcript = COALESCE(?, transcript), updated_at = datetime('now') WHERE id = ?",
    )
    .bind(mapped_status)
    .bind(raw_status)
    .bind(redacted)
    .bind(call_id)
    .execute(pool)
    .await
    .map_err(map_sqlx_err)?;
    Ok(())
}

pub async fn load_employee_and_roster(
    pool: &SqlitePool,
    employee_id: i64,
) -> AppResult<(String, Vec<String>)> {
    let emp_name: String = sqlx::query_scalar("SELECT name FROM employees WHERE id = ?")
        .bind(employee_id)
        .fetch_one(pool)
        .await
        .map_err(map_sqlx_err)?;
    let roster: Vec<String> = sqlx::query_scalar("SELECT name FROM employees")
        .fetch_all(pool)
        .await
        .map_err(map_sqlx_err)?;
    Ok((emp_name, roster))
}

pub async fn insert_update_from_extraction<'e, E>(
    executor: E,
    employee_id: i64,
    call_id: i64,
    call_date: &str,
    extracted: Option<(&ExtractedUpdate, &str)>,
    fallback_yesterday: Option<&str>,
    fallback_method: &str,
) -> AppResult<i64>
where
    E: SqliteExecutor<'e>,
{
    let (yesterday, status, plan, blockers, deps, uncertain, method) =
        if let Some((u, method)) = extracted {
            (
                u.yesterday_update.clone(),
                u.previous_commitment_status.as_str().to_string(),
                u.today_plan.clone(),
                serde_json::to_string(&u.blockers).unwrap_or_else(|_| "[]".into()),
                serde_json::to_string(&u.dependencies).unwrap_or_else(|_| "[]".into()),
                serde_json::to_string(&u.uncertain_dependencies).unwrap_or_else(|_| "[]".into()),
                method.to_string(),
            )
        } else {
            (
                fallback_yesterday.map(|s| s.to_string()),
                "unknown".to_string(),
                None,
                "[]".to_string(),
                "[]".to_string(),
                "[]".to_string(),
                fallback_method.to_string(),
            )
        };

    let res = sqlx::query(
        "INSERT INTO updates (employee_id, call_id, update_date, yesterday_update, previous_commitment_status, today_plan, blockers, dependencies, uncertain_dependencies, extraction_method)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(employee_id)
    .bind(call_id)
    .bind(call_date)
    .bind(yesterday)
    .bind(status)
    .bind(plan)
    .bind(blockers)
    .bind(deps)
    .bind(uncertain)
    .bind(method)
    .execute(executor)
    .await
    .map_err(map_sqlx_err)?;

    Ok(res.last_insert_rowid())
}

pub async fn mark_call_processed<'e, E>(executor: E, call_id: i64) -> AppResult<()>
where
    E: SqliteExecutor<'e>,
{
    sqlx::query(
        "UPDATE calls SET processing_status = 'processed', processing_error = NULL WHERE id = ?",
    )
    .bind(call_id)
    .execute(executor)
    .await
    .map_err(map_sqlx_err)?;
    Ok(())
}
