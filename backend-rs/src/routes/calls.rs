use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    routing::{get, post},
    Json, Router,
};
use serde::Deserialize;
use serde_json::json;
use standly_domain::{
    AppError, CallContextPreviewResponse, CallDetail, CallInitiateRequest, CallInitiateResponse,
    CallRecord, CallSource, CallsSyncResponse,
};

use crate::auth::rbac::{self, ApiAuthUser};
use crate::connectors::builtins::resolve_active_voice_provider;
use crate::connectors::VoiceCallRequest;
use crate::error::AppResult;
use crate::routes::webhooks::{ingest_call_execution, CallExecutionInput};
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/calls", get(history))
        .route("/api/calls/initiate", post(initiate))
        .route("/api/calls/sync", post(sync_calls))
        .route("/api/calls/context/:employee_id", get(context_preview))
        .route("/api/calls/:call_id", get(call_detail))
}

async fn initiate(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Json(body): Json<CallInitiateRequest>,
) -> AppResult<(StatusCode, Json<CallInitiateResponse>)> {
    let today = state.config.today_ist();
    let now_ist = state.config.now_ist();
    let phone = standly_storage::calls::validate_call_initiation(
        &state.pool,
        &user,
        body.employee_id,
        &today,
        now_ist,
    )
    .await?;

    let (context, action_ids) = standly_storage::calls::build_call_context_with_actions(
        &state.pool,
        body.employee_id,
        &today,
    )
    .await?;
    let user_data = serde_json::to_value(&context)
        .map_err(|e| AppError::Internal(format!("serialize call context: {e}")))?;

    let resolved = resolve_active_voice_provider(&state).await;
    let init_res = resolved
        .provider
        .initiate_call(&VoiceCallRequest {
            recipient_phone: phone,
            user_data,
        })
        .await
        .map_err(AppError::BadGateway)?;

    let call_id = standly_storage::calls::record_initiated_call(
        &state.pool,
        &user,
        body.employee_id,
        &init_res.execution_id,
        &init_res.status,
        &init_res.source,
        &today,
        &action_ids,
    )
    .await?;

    Ok((
        StatusCode::CREATED,
        Json(CallInitiateResponse {
            call_id,
            execution_id: init_res.execution_id,
            status: init_res.status,
            source: CallSource::from_db(&init_res.source),
            provider: resolved.provider.provider_id().to_string(),
            context,
        }),
    ))
}

#[derive(Debug, Deserialize)]
struct CallsQuery {
    date: Option<String>,
}

async fn history(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Query(q): Query<CallsQuery>,
) -> AppResult<Json<Vec<CallRecord>>> {
    let today = state.config.today_ist();
    let rows =
        standly_storage::calls::list_calls(&state.pool, &user, q.date.as_deref(), &today).await?;
    Ok(Json(rows))
}

async fn sync_calls(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
) -> AppResult<Json<CallsSyncResponse>> {
    let can_all = standly_storage::calls::require_call_read(&user)?;
    let resolved = resolve_active_voice_provider(&state).await;
    if !resolved.provider.is_live() {
        return Ok(Json(CallsSyncResponse {
            synced: 0,
            updated: 0,
            results: vec![],
            mode: resolved.mode.into(),
            provider: resolved.provider.provider_id().into(),
        }));
    }

    let allowed = if can_all {
        None
    } else {
        Some(
            rbac::build_directory(&state.pool, &user)
                .await?
                .allowed_backend_ids,
        )
    };

    let rows = standly_storage::calls::list_pending_live_calls(&state.pool).await?;
    let mut results = Vec::new();
    let mut updated_count: usize = 0;

    for r in rows {
        if let Some(ref set) = allowed {
            if !set.contains(&r.employee_id) {
                continue;
            }
        }
        let call_date = r.call_date.unwrap_or_else(|| state.config.today_ist());

        match resolved.provider.fetch_execution(&r.execution_id).await {
            Ok(Some(exec_status)) => {
                standly_storage::calls::touch_call_last_synced(&state.pool, r.id).await;

                let event_key = format!("{}:{}", r.execution_id, exec_status.provider_status);
                let _ = standly_storage::webhooks::record_webhook_event(
                    &state.pool,
                    &event_key,
                    Some(&r.execution_id),
                    &exec_status.provider_status,
                )
                .await;

                let ingest_res = ingest_call_execution(
                    &state,
                    CallExecutionInput {
                        call_id: r.id,
                        employee_id: r.employee_id,
                        call_date: &call_date,
                        status: &exec_status.status,
                        provider_status: &exec_status.provider_status,
                        raw_transcript: exec_status.transcript.as_deref(),
                        duration_seconds: exec_status.duration_seconds,
                        error: exec_status.error.as_deref(),
                        extracted_data: exec_status.extracted_data.as_ref(),
                    },
                )
                .await?;

                standly_storage::webhooks::set_webhook_result_if_null(
                    &state.pool,
                    &event_key,
                    ingest_res,
                )
                .await;

                let processed_update = ingest_res == "processed";
                let has_transcript = exec_status
                    .transcript
                    .as_deref()
                    .map(|t| !t.trim().is_empty())
                    .unwrap_or(false);
                let was_updated = exec_status.status != r.status
                    || processed_update
                    || (has_transcript && r.transcript.is_none());
                if was_updated {
                    updated_count += 1;
                }
                results.push(json!({
                    "call_id": r.id,
                    "execution_id": r.execution_id,
                    "status": exec_status.status,
                    "has_transcript": has_transcript,
                    "processed_update": processed_update,
                    "updated": was_updated,
                }));
            }
            Ok(None) => {
                standly_storage::calls::touch_call_last_synced(&state.pool, r.id).await;
                results.push(json!({
                    "call_id": r.id,
                    "execution_id": r.execution_id,
                    "status": r.status,
                    "updated": false,
                }));
            }
            Err(err) => {
                tracing::warn!(
                    call_id = r.id,
                    execution_id = %r.execution_id,
                    error = %err,
                    "voice provider sync failed"
                );
                standly_storage::calls::set_call_processing_error(
                    &state.pool,
                    r.id,
                    "voice provider sync failed",
                )
                .await;
                results.push(json!({
                    "call_id": r.id,
                    "execution_id": r.execution_id,
                    "error": "voice provider sync failed",
                    "updated": false,
                }));
            }
        }
    }

    Ok(Json(CallsSyncResponse {
        synced: results.len(),
        updated: updated_count,
        results,
        mode: "live".into(),
        provider: resolved.provider.provider_id().into(),
    }))
}

async fn context_preview(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Path(employee_id): Path<i64>,
) -> AppResult<Json<CallContextPreviewResponse>> {
    user.require_permission("calls:initiate")?;
    let dir = rbac::build_directory(&state.pool, &user).await?;
    if !dir.allowed_backend_ids.contains(&employee_id) {
        return Err(AppError::NotFound("employee not found".into()).into());
    }
    let today = state.config.today_ist();
    let (user_data, _) =
        standly_storage::calls::build_call_context_with_actions(&state.pool, employee_id, &today)
            .await?;
    let resolved = resolve_active_voice_provider(&state).await;
    Ok(Json(CallContextPreviewResponse {
        as_of: today,
        live: resolved.provider.is_live(),
        provider: resolved.provider_name,
        user_data,
    }))
}

async fn call_detail(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Path(call_id): Path<i64>,
) -> AppResult<Json<CallDetail>> {
    let detail = standly_storage::calls::get_call_detail(&state.pool, &user, call_id).await?;
    Ok(Json(detail))
}
