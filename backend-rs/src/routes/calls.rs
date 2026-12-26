use axum::{
    body::Bytes,
    extract::{Path, Query, State},
    http::StatusCode,
    routing::{get, post},
    Json, Router,
};
use chrono::NaiveTime;
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::Row;
use standly_domain::{
    AppError, CallContextPreviewResponse, CallCounts, CallDetail, CallInitiateRequest,
    CallInitiateResponse, CallRecord, CallSource, CallsSyncResponse,
};

use crate::auth::rbac::{self, ApiAuthUser};
use crate::connectors::builtins::resolve_active_voice_provider;
use crate::connectors::VoiceCallRequest;
use crate::db::audit_log;
use crate::error::AppResult;
use crate::routes::webhooks::{ingest_call_execution, CallExecutionInput};
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/calls", get(history))
        .route("/api/calls/counts", get(call_counts))
        .route("/api/calls/initiate", post(initiate))
        .route("/api/calls/sync", post(sync_calls))
        .route("/api/calls/context/:employee_id", get(context_preview))
        .route("/api/calls/:call_id", get(call_detail))
        .route("/api/calls/:call_id/cancel", post(cancel_call))
}

pub(crate) fn is_terminal_call_status(status: &str) -> bool {
    matches!(
        status,
        "completed" | "failed" | "no_answer" | "busy" | "no_response" | "cancelled"
    )
}

fn check_calling_window(
    now_ist: chrono::DateTime<chrono::FixedOffset>,
    start: &str,
    end: &str,
    tz_name: &str,
) -> bool {
    let s = NaiveTime::parse_from_str(start, "%H:%M")
        .unwrap_or_else(|_| NaiveTime::from_hms_opt(10, 0, 0).unwrap());
    let e = NaiveTime::parse_from_str(end, "%H:%M")
        .unwrap_or_else(|_| NaiveTime::from_hms_opt(18, 0, 0).unwrap());
    let local_time = if let Ok(tz) = tz_name.parse::<chrono_tz::Tz>() {
        now_ist.with_timezone(&tz).time()
    } else {
        now_ist.time()
    };
    local_time >= s && local_time <= e
}

async fn initiate(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Json(body): Json<CallInitiateRequest>,
) -> AppResult<(StatusCode, Json<CallInitiateResponse>)> {
    user.require_permission("calls:initiate")?;
    let dir = rbac::build_directory(&state.pool, &user).await?;
    if !dir.allowed_backend_ids.contains(&body.employee_id) {
        return Err(AppError::Forbidden(format!(
            "Forbidden: role \"{}\" cannot initiate calls for employee {}",
            user.role.label, body.employee_id
        ))
        .into());
    }

    let emp = sqlx::query("SELECT * FROM employees WHERE id = ?")
        .bind(body.employee_id)
        .fetch_optional(&state.pool)
        .await?
        .ok_or_else(|| AppError::NotFound(format!("employee {} not found", body.employee_id)))?;

    let consent: i64 = emp.get("consent");
    if consent == 0 {
        return Err(
            AppError::Conflict("employee has not given consent to be called".into()).into(),
        );
    }

    let today = state.config.today_ist();
    let skip_date: Option<String> = emp.get("skip_date");
    if skip_date.as_deref() == Some(today.as_str()) {
        return Err(AppError::Conflict("employee asked to skip today's call".into()).into());
    }

    let cw_start: String = emp.get("calling_window_start");
    let cw_end: String = emp.get("calling_window_end");
    let tz: String = emp.get("timezone");
    if !check_calling_window(state.config.now_ist(), &cw_start, &cw_end, &tz) {
        return Err(AppError::Conflict(format!(
            "outside calling window {cw_start}-{cw_end} ({tz})"
        ))
        .into());
    }

    let (context, action_ids) = standly_storage::calls::build_call_context_with_actions(
        &state.pool,
        body.employee_id,
        &today,
    )
    .await?;
    let phone: String = emp.get("phone");
    let resolved = resolve_active_voice_provider(&state).await;
    let init_res = resolved
        .provider
        .initiate_call(&VoiceCallRequest {
            recipient_phone: phone,
            user_data: serde_json::to_value(&context).unwrap_or_else(|_| json!({})),
        })
        .await
        .map_err(AppError::BadGateway)?;

    let res = sqlx::query(
        "INSERT INTO calls (employee_id, execution_id, status, source, call_date, updated_at)
         VALUES (?, ?, ?, ?, ?, datetime('now'))",
    )
    .bind(body.employee_id)
    .bind(&init_res.execution_id)
    .bind(&init_res.status)
    .bind(&init_res.source)
    .bind(&today)
    .execute(&state.pool)
    .await?;

    let call_id = res.last_insert_rowid();
    for action_id in action_ids {
        let _ = sqlx::query(
            "UPDATE actions SET state = 'delivered', delivered_call_id = ? WHERE id = ? AND state = 'approved'",
        )
        .bind(call_id)
        .bind(action_id)
        .execute(&state.pool)
        .await;
    }
    let cid_str = call_id.to_string();
    audit_log(
        &state.pool,
        &user.name,
        "call_initiated",
        "call",
        Some(&cid_str),
        Some(&init_res.source),
    )
    .await;

    let call_source = match init_res.source.as_str() {
        "live" => CallSource::Live,
        "seed" => CallSource::Seed,
        _ => CallSource::Simulated,
    };

    Ok((
        StatusCode::CREATED,
        Json(CallInitiateResponse {
            call_id,
            execution_id: init_res.execution_id,
            status: init_res.status,
            source: call_source,
            provider: Some(resolved.provider.provider_id().to_string()),
            context,
        }),
    ))
}

#[derive(Debug, Deserialize)]
struct CallsQuery {
    date: Option<String>,
    source: Option<String>,
    status: Option<String>,
    #[serde(default)]
    attention_only: bool,
    limit: Option<usize>,
}

#[derive(Debug, Deserialize)]
struct CallCountsQuery {
    date: Option<String>,
}

async fn history(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Query(q): Query<CallsQuery>,
) -> AppResult<Json<Vec<CallRecord>>> {
    let today = state.config.today_ist();
    let filter = standly_storage::calls::CallListFilter {
        date: q.date.as_deref(),
        source: q.source.as_deref(),
        status: q.status.as_deref(),
        attention_only: q.attention_only,
        limit: q.limit,
    };
    let rows =
        standly_storage::calls::list_calls_filtered(&state.pool, &user, &filter, &today).await?;
    Ok(Json(rows))
}

async fn call_counts(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Query(q): Query<CallCountsQuery>,
) -> AppResult<Json<CallCounts>> {
    let today = state.config.today_ist();
    let counts =
        standly_storage::calls::call_counts(&state.pool, &user, q.date.as_deref(), &today).await?;
    Ok(Json(counts))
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
            provider: Some(resolved.provider.provider_id().to_string()),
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

    let rows = sqlx::query(
        "SELECT id, employee_id, execution_id, status, transcript, call_date, processing_status
         FROM calls
         WHERE execution_id IS NOT NULL
           AND source = 'live'
           AND (status IN ('queued', 'scheduled', 'rescheduled', 'initiated', 'ringing', 'in_progress', 'disconnected')
                OR (status = 'completed' AND processing_status IN ('pending', 'failed')))
         ORDER BY id DESC
         LIMIT 50",
    )
    .fetch_all(&state.pool)
    .await?;

    let mut results = Vec::new();
    let mut updated_count: usize = 0;

    for r in rows {
        let call_id: i64 = r.get("id");
        let employee_id: i64 = r.get("employee_id");
        if let Some(ref set) = allowed {
            if !set.contains(&employee_id) {
                continue;
            }
        }
        let exec_id: String = r.get("execution_id");
        let old_status: String = r.get("status");
        let old_transcript: Option<String> = r.get("transcript");
        let call_date: String = r
            .get::<Option<String>, _>("call_date")
            .unwrap_or_else(|| state.config.today_ist());

        match resolved.provider.fetch_execution(&exec_id).await {
            Ok(Some(exec_status)) => {
                let _ =
                    sqlx::query("UPDATE calls SET last_synced_at = datetime('now') WHERE id = ?")
                        .bind(call_id)
                        .execute(&state.pool)
                        .await;

                let event_key = format!("{exec_id}:{}", exec_status.provider_status);
                let _ = standly_storage::webhooks::record_webhook_event(
                    &state.pool,
                    &event_key,
                    Some(&exec_id),
                    &exec_status.provider_status,
                )
                .await;

                let ingest_res = ingest_call_execution(
                    &state,
                    CallExecutionInput {
                        call_id,
                        employee_id,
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

                standly_storage::webhooks::set_webhook_result(&state.pool, &event_key, ingest_res)
                    .await;

                let processed_update = ingest_res == "processed";
                let has_transcript = exec_status
                    .transcript
                    .as_deref()
                    .map(|t| !t.trim().is_empty())
                    .unwrap_or(false);
                let was_updated = exec_status.status != old_status
                    || processed_update
                    || (has_transcript && old_transcript.is_none());
                if was_updated {
                    updated_count += 1;
                }
                results.push(json!({
                    "call_id": call_id,
                    "execution_id": exec_id,
                    "status": exec_status.status,
                    "has_transcript": has_transcript,
                    "processed_update": processed_update,
                    "updated": was_updated,
                }));
            }
            Ok(None) => {
                let _ =
                    sqlx::query("UPDATE calls SET last_synced_at = datetime('now') WHERE id = ?")
                        .bind(call_id)
                        .execute(&state.pool)
                        .await;
                results.push(json!({
                    "call_id": call_id,
                    "execution_id": exec_id,
                    "status": old_status,
                    "updated": false,
                }));
            }
            Err(err) => {
                tracing::warn!(call_id, execution_id = %exec_id, error = %err, "voice sync failed");
                results.push(json!({
                    "call_id": call_id,
                    "execution_id": exec_id,
                    "error": err,
                    "updated": false,
                }));
            }
        }
    }

    Ok(Json(CallsSyncResponse {
        synced: results.len(),
        updated: updated_count,
        results,
        mode: resolved.mode.into(),
        provider: Some(resolved.provider.provider_id().to_string()),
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
        as_of: state.config.today_ist(),
        live: resolved.provider.is_live(),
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

#[derive(Debug, Deserialize)]
struct CancelCallIn {
    reason: Option<String>,
}

async fn cancel_call(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Path(call_id): Path<i64>,
    body: Bytes,
) -> AppResult<Json<Value>> {
    let row = sqlx::query(
        "SELECT c.id, c.employee_id, c.status, c.execution_id, c.source, e.name AS employee_name
         FROM calls c JOIN employees e ON e.id = c.employee_id
         WHERE c.id = ?",
    )
    .bind(call_id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(|| AppError::NotFound("call not found".into()))?;

    let eid: i64 = row.get("employee_id");
    let emp_name: String = row.get("employee_name");
    let is_owner = emp_name.eq_ignore_ascii_case(&user.name)
        && (user.has_permission("calls:read_own") || user.has_permission("calls:read_all"));
    let can_lead_cancel = if user.has_permission("calls:initiate") {
        let dir = rbac::build_directory(&state.pool, &user).await?;
        dir.allowed_backend_ids.contains(&eid)
    } else {
        false
    };

    if !is_owner && !can_lead_cancel {
        return Err(AppError::Forbidden(format!(
            "Forbidden: role \"{}\" cannot cancel call #{call_id}",
            user.role.label
        ))
        .into());
    }

    let current_status: String = row.get("status");
    if is_terminal_call_status(&current_status) {
        return Err(AppError::Conflict(format!(
            "call #{call_id} is already in terminal status \"{current_status}\""
        ))
        .into());
    }

    let reason = if body.is_empty() {
        None
    } else {
        serde_json::from_slice::<CancelCallIn>(&body)
            .ok()
            .and_then(|b| b.reason)
            .map(|r| r.trim().to_string())
            .filter(|r| !r.is_empty())
    };

    sqlx::query(
        "UPDATE calls
         SET status = 'cancelled',
             processing_status = 'no_update',
             error = COALESCE(?, error),
             updated_at = datetime('now')
         WHERE id = ?",
    )
    .bind(&reason)
    .bind(call_id)
    .execute(&state.pool)
    .await?;

    let cid_str = call_id.to_string();
    let audit_detail = reason
        .as_deref()
        .map(|r| format!("cancelled from {current_status}: {r}"))
        .unwrap_or_else(|| format!("cancelled from {current_status}"));
    audit_log(
        &state.pool,
        &user.name,
        "call_cancelled",
        "call",
        Some(&cid_str),
        Some(&audit_detail),
    )
    .await;

    Ok(Json(json!({
        "id": call_id,
        "call_id": call_id,
        "status": "cancelled",
        "previous_status": current_status,
        "processing_status": "no_update",
    })))
}
