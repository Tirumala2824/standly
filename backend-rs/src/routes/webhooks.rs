use axum::{
    body::Bytes,
    extract::{Path, State},
    http::HeaderMap,
    routing::post,
    Json, Router,
};
use serde_json::Value;
use standly_domain::{AppError, ExtractRequest, WebhookResultResponse};
use std::collections::HashMap;

use crate::connectors::builtins::resolve_webhook_voice_providers;
use crate::error::AppResult;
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
) -> AppResult<Json<WebhookResultResponse>> {
    handle_voice_webhook(state, "bolna".to_string(), headers, body).await
}

async fn voice_webhook(
    State(state): State<AppState>,
    Path(provider): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> AppResult<Json<WebhookResultResponse>> {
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
        if crate::routes::calls::is_terminal_call_status(input.status)
            && input.status != "completed"
        {
            let _ = sqlx::query("UPDATE calls SET processing_status = 'no_update' WHERE id = ?")
                .bind(input.call_id)
                .execute(&state.pool)
                .await;
        }
        return Ok("ignored");
    }

    let existing_updates: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM updates WHERE call_id = ?")
            .bind(input.call_id)
            .fetch_one(&state.pool)
            .await?;
    if existing_updates > 0 {
        standly_storage::webhooks::mark_call_processed(&state.pool, input.call_id).await?;
        return Ok("duplicate");
    }

    let (emp_name, roster) =
        standly_storage::webhooks::load_employee_and_roster(&state.pool, input.employee_id).await?;
    let extracted_data: Option<HashMap<String, Value>> = input
        .extracted_data
        .and_then(|v| v.as_object())
        .map(|m| m.iter().map(|(k, v)| (k.clone(), v.clone())).collect());

    let extracted = match state
        .ai
        .extract_standup(&ExtractRequest {
            transcript: redacted.as_deref().unwrap_or("").to_string(),
            employee_name: emp_name,
            known_names: roster,
            roster: None,
            aliases: None,
            extracted_data,
            today: Some(input.call_date.to_string()),
        })
        .await
    {
        Ok(resp) => Some(resp),
        Err(err) => {
            tracing::warn!(
                route = "/api/webhooks/bolna",
                skill = "standup-extraction",
                call_id = input.call_id,
                error = %err,
                "ai-service standup extraction failed; falling back to redacted transcript"
            );
            None
        }
    };

    standly_storage::webhooks::insert_update_from_extraction(
        &state.pool,
        input.employee_id,
        input.call_id,
        input.call_date,
        extracted.as_ref().map(|e| (&e.update, e.method.as_str())),
        redacted.as_deref(),
        "fallback",
    )
    .await?;

    standly_storage::webhooks::mark_call_processed(&state.pool, input.call_id).await?;

    Ok("processed")
}

async fn handle_voice_webhook(
    state: AppState,
    provider_name: String,
    headers: HeaderMap,
    body: Bytes,
) -> AppResult<Json<WebhookResultResponse>> {
    let Some(candidates) = resolve_webhook_voice_providers(&state, &provider_name).await else {
        return Err(AppError::NotFound(format!(
            "unknown voice provider '{}'",
            provider_name
        ))
        .into());
    };

    let client_ip = extract_client_ip(&headers, state.config.proxy_hops);
    let authed_provider = candidates
        .into_iter()
        .find(|p| p.verify_webhook(&headers, &body, Some(client_ip.as_str())));

    let Some(voice_provider) = authed_provider else {
        return Err(AppError::Unauthorized(
            "invalid or missing webhook credentials".into(),
        )
        .into());
    };

    let payload: Value = serde_json::from_slice(&body)
        .map_err(|_| AppError::Unauthorized("payload is not JSON".into()))?;
    let event = voice_provider.normalize_webhook(&payload, &body);

    let inserted = standly_storage::webhooks::record_webhook_event(
        &state.pool,
        &event.event_id,
        event.execution_id.as_deref(),
        &event.provider_status,
    )
    .await?;

    if !inserted {
        return Ok(Json(WebhookResultResponse {
            result: "duplicate".into(),
        }));
    }

    let Some(ref exec_id) = event.execution_id else {
        standly_storage::webhooks::set_webhook_result(&state.pool, &event.event_id, "unknown_call")
            .await;
        return Ok(Json(WebhookResultResponse {
            result: "unknown_call".into(),
        }));
    };

    let Some(call) =
        standly_storage::webhooks::find_call_by_execution_id(&state.pool, exec_id).await?
    else {
        standly_storage::webhooks::set_webhook_result(&state.pool, &event.event_id, "unknown_call")
            .await;
        return Ok(Json(WebhookResultResponse {
            result: "unknown_call".into(),
        }));
    };

    let call_date = call.call_date.unwrap_or_else(|| state.config.today_ist());

    let result = ingest_call_execution(
        &state,
        CallExecutionInput {
            call_id: call.id,
            employee_id: call.employee_id,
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

    standly_storage::webhooks::set_webhook_result(&state.pool, &event.event_id, result).await;

    Ok(Json(WebhookResultResponse {
        result: result.into(),
    }))
}
