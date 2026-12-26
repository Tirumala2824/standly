use axum::{
    body::Bytes,
    extract::{Path, State},
    http::HeaderMap,
    routing::post,
    Json, Router,
};
use serde_json::{json, Value};
use sqlx::Row;

use crate::connectors::builtins::resolve_webhook_voice_providers;
use crate::error::{AppError, AppResult};
use crate::middleware::extract_client_ip;
use crate::seed::redact_pii;
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/webhooks/voice/:provider", post(voice_webhook))
        .route("/api/webhooks/bolna", post(bolna_webhook_alias))
}

async fn bolna_webhook_alias(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> AppResult<Json<Value>> {
    handle_voice_webhook(state, "bolna".to_string(), headers, body).await
}

async fn voice_webhook(
    State(state): State<AppState>,
    Path(provider): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> AppResult<Json<Value>> {
    handle_voice_webhook(state, provider, headers, body).await
}

pub struct CallExecutionInput<'a> {
    pub call_id: i64,
    pub employee_id: i64,
    pub call_date: &'a str,
    pub status: &'a str,
    pub provider_status: &'a str,
    pub raw_transcript: Option<&'a str>,
    pub duration_seconds: Option<f64>,
    pub error: Option<&'a str>,
    pub extracted_data: Option<&'a Value>,
}

/// Shared execution ingestion for both webhook delivery and manual call sync.
/// Redacts PII before storing transcripts or calling AI extraction, and prevents duplicate update rows.
pub async fn ingest_call_execution(
    state: &AppState,
    input: CallExecutionInput<'_>,
) -> AppResult<&'static str> {
    let redacted = input.raw_transcript.map(redact_pii);

    sqlx::query(
        "UPDATE calls
         SET status = ?,
             provider_status = ?,
             transcript = COALESCE(?, transcript),
             duration_seconds = COALESCE(?, duration_seconds),
             error = COALESCE(?, error),
             updated_at = datetime('now')
         WHERE id = ?",
    )
    .bind(input.status)
    .bind(input.provider_status)
    .bind(&redacted)
    .bind(input.duration_seconds)
    .bind(input.error)
    .bind(input.call_id)
    .execute(&state.pool)
    .await?;

    if input.status != "completed" || redacted.as_deref().unwrap_or("").trim().is_empty() {
        return Ok("ignored");
    }

    let existing_updates: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM updates WHERE call_id = ?")
            .bind(input.call_id)
            .fetch_one(&state.pool)
            .await?;
    if existing_updates > 0 {
        sqlx::query(
            "UPDATE calls SET processing_status = 'processed', processing_error = NULL WHERE id = ?",
        )
        .bind(input.call_id)
        .execute(&state.pool)
        .await?;
        return Ok("duplicate");
    }

    let emp_name: String = sqlx::query_scalar("SELECT name FROM employees WHERE id = ?")
        .bind(input.employee_id)
        .fetch_one(&state.pool)
        .await?;
    let roster: Vec<String> = sqlx::query_scalar("SELECT name FROM employees")
        .fetch_all(&state.pool)
        .await?;

    // Delegate structured extraction to Python AI service; fallback to storing redacted text if AI service is unavailable.
    let extracted = state
        .ai
        .extract_standup(json!({
            "transcript": redacted.as_deref().unwrap_or(""),
            "employee_name": emp_name,
            "known_names": roster,
            "extracted_data": input.extracted_data,
            "today": input.call_date,
        }))
        .await
        .ok();

    let (yesterday, status, plan, blockers, deps, uncertain, method) =
        if let Some(ext_resp) = extracted {
            let u = ext_resp.get("update").cloned().unwrap_or_else(|| json!({}));
            (
                u.get("yesterday_update")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string()),
                u.get("previous_commitment_status")
                    .and_then(|v| v.as_str())
                    .unwrap_or("unknown")
                    .to_string(),
                u.get("today_plan")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string()),
                serde_json::to_string(u.get("blockers").unwrap_or(&json!([])))
                    .unwrap_or_else(|_| "[]".into()),
                serde_json::to_string(u.get("dependencies").unwrap_or(&json!([])))
                    .unwrap_or_else(|_| "[]".into()),
                serde_json::to_string(u.get("uncertain_dependencies").unwrap_or(&json!([])))
                    .unwrap_or_else(|_| "[]".into()),
                ext_resp
                    .get("method")
                    .and_then(|v| v.as_str())
                    .unwrap_or("ai-service")
                    .to_string(),
            )
        } else {
            (
                redacted.clone(),
                "unknown".to_string(),
                None,
                "[]".to_string(),
                "[]".to_string(),
                "[]".to_string(),
                "fallback".to_string(),
            )
        };

    sqlx::query(
        "INSERT INTO updates (employee_id, call_id, update_date, yesterday_update, previous_commitment_status, today_plan, blockers, dependencies, uncertain_dependencies, extraction_method)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(input.employee_id)
    .bind(input.call_id)
    .bind(input.call_date)
    .bind(yesterday)
    .bind(status)
    .bind(plan)
    .bind(blockers)
    .bind(deps)
    .bind(uncertain)
    .bind(method)
    .execute(&state.pool)
    .await?;

    sqlx::query(
        "UPDATE calls SET processing_status = 'processed', processing_error = NULL WHERE id = ?",
    )
    .bind(input.call_id)
    .execute(&state.pool)
    .await?;

    Ok("processed")
}

async fn handle_voice_webhook(
    state: AppState,
    provider_name: String,
    headers: HeaderMap,
    body: Bytes,
) -> AppResult<Json<Value>> {
    let Some(candidates) = resolve_webhook_voice_providers(&state, &provider_name).await else {
        return Err(AppError::NotFound(format!(
            "unknown voice provider '{}'",
            provider_name
        )));
    };

    let client_ip = extract_client_ip(&headers, state.config.proxy_hops);
    let authed_provider = candidates
        .into_iter()
        .find(|p| p.verify_webhook(&headers, &body, Some(client_ip.as_str())));

    let Some(voice_provider) = authed_provider else {
        return Err(AppError::Unauthorized(
            "invalid or missing webhook credentials".into(),
        ));
    };

    let payload: Value = serde_json::from_slice(&body)
        .map_err(|_| AppError::Unauthorized("payload is not JSON".into()))?;
    let event = voice_provider.normalize_webhook(&payload, &body);

    let inserted = sqlx::query(
        "INSERT OR IGNORE INTO webhook_events (event_id, execution_id, provider_status) VALUES (?, ?, ?)",
    )
    .bind(&event.event_id)
    .bind(&event.execution_id)
    .bind(&event.provider_status)
    .execute(&state.pool)
    .await?;

    if inserted.rows_affected() == 0 {
        return Ok(Json(json!({ "result": "duplicate" })));
    }

    let Some(ref exec_id) = event.execution_id else {
        let _ = sqlx::query("UPDATE webhook_events SET result = 'unknown_call' WHERE event_id = ?")
            .bind(&event.event_id)
            .execute(&state.pool)
            .await;
        return Ok(Json(json!({ "result": "unknown_call" })));
    };

    let call = sqlx::query("SELECT id, employee_id, call_date FROM calls WHERE execution_id = ?")
        .bind(exec_id)
        .fetch_optional(&state.pool)
        .await?;
    let Some(call) = call else {
        let _ = sqlx::query("UPDATE webhook_events SET result = 'unknown_call' WHERE event_id = ?")
            .bind(&event.event_id)
            .execute(&state.pool)
            .await;
        return Ok(Json(json!({ "result": "unknown_call" })));
    };

    let call_id: i64 = call.get("id");
    let employee_id: i64 = call.get("employee_id");
    let call_date: String = call
        .get::<Option<String>, _>("call_date")
        .unwrap_or_else(|| state.config.today_ist());

    let result = ingest_call_execution(
        &state,
        CallExecutionInput {
            call_id,
            employee_id,
            call_date: &call_date,
            status: &event.status,
            provider_status: &event.provider_status,
            raw_transcript: event.transcript.as_deref(),
            duration_seconds: event.duration_seconds,
            error: event.error.as_deref(),
            extracted_data: event.extracted_data.as_ref(),
        },
    )
    .await?;

    let _ = sqlx::query("UPDATE webhook_events SET result = ? WHERE event_id = ?")
        .bind(result)
        .bind(&event.event_id)
        .execute(&state.pool)
        .await;

    Ok(Json(json!({ "result": result })))
}
