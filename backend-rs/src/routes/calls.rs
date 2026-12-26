use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    routing::{get, post},
    Json, Router,
};
use chrono::NaiveTime;
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::Row;
use std::collections::HashSet;

use crate::auth::rbac::{self, AuthUser};
use crate::connectors::builtins::resolve_active_voice_provider;
use crate::connectors::VoiceCallRequest;
use crate::db::audit_log;
use crate::error::{AppError, AppResult};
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

fn require_call_read(user: &AuthUser) -> AppResult<bool> {
    let can_all = user.has_permission("calls:read_all");
    if !can_all && !user.has_permission("calls:read_own") {
        return Err(AppError::Forbidden(format!(
            "Forbidden: role \"{}\" lacks permission \"calls:read_all\" or \"calls:read_own\"",
            user.role.label
        )));
    }
    Ok(can_all)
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

#[derive(Debug, Deserialize)]
struct CallInitiateIn {
    employee_id: i64,
}

async fn initiate(
    State(state): State<AppState>,
    user: AuthUser,
    Json(body): Json<CallInitiateIn>,
) -> AppResult<(StatusCode, Json<Value>)> {
    user.require_permission("calls:initiate")?;
    let dir = rbac::build_directory(&state.pool, &user).await?;
    if !dir.allowed_backend_ids.contains(&body.employee_id) {
        return Err(AppError::Forbidden(format!(
            "Forbidden: role \"{}\" cannot initiate calls for employee {}",
            user.role.label, body.employee_id
        )));
    }

    let emp = sqlx::query("SELECT * FROM employees WHERE id = ?")
        .bind(body.employee_id)
        .fetch_optional(&state.pool)
        .await?
        .ok_or_else(|| AppError::NotFound(format!("employee {} not found", body.employee_id)))?;

    let consent: i64 = emp.get("consent");
    if consent == 0 {
        return Err(AppError::Conflict(
            "employee has not given consent to be called".into(),
        ));
    }
    let today = state.config.today_ist();
    let skip_date: Option<String> = emp.get("skip_date");
    if skip_date.as_deref() == Some(today.as_str()) {
        return Err(AppError::Conflict(
            "employee asked to skip today's call".into(),
        ));
    }
    let cw_start: String = emp.get("calling_window_start");
    let cw_end: String = emp.get("calling_window_end");
    let tz: String = emp.get("timezone");
    if !check_calling_window(state.config.now_ist(), &cw_start, &cw_end, &tz) {
        return Err(AppError::Conflict(format!(
            "outside calling window {cw_start}-{cw_end} ({tz})"
        )));
    }

    let (context, action_ids) = build_call_context(&state, body.employee_id).await?;
    let phone: String = emp.get("phone");
    let resolved = resolve_active_voice_provider(&state).await;
    let init_res = resolved
        .provider
        .initiate_call(&VoiceCallRequest {
            recipient_phone: phone,
            user_data: context.clone(),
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

    Ok((
        StatusCode::CREATED,
        Json(json!({
            "call_id": call_id,
            "execution_id": init_res.execution_id,
            "status": init_res.status,
            "source": init_res.source,
            "provider": resolved.provider.provider_id(),
            "context": context,
        })),
    ))
}

#[derive(Debug, Deserialize)]
struct CallsQuery {
    date: Option<String>,
}

async fn history(
    State(state): State<AppState>,
    user: AuthUser,
    Query(q): Query<CallsQuery>,
) -> AppResult<Json<Vec<Value>>> {
    let can_all = require_call_read(&user)?;
    let today = state.config.today_ist();
    let rows = if let Some(ref day) = q.date {
        sqlx::query(
            "SELECT c.id, c.employee_id, e.name AS employee_name, c.execution_id, c.status, c.provider_status,
                    c.source, c.call_date, c.duration_seconds, c.error, c.processing_status, c.processing_error,
                    c.last_synced_at, c.updated_at, c.created_at, c.transcript_purged_at,
                    c.transcript IS NOT NULL AS has_transcript,
                    (SELECT u.id FROM updates u WHERE u.call_id = c.id LIMIT 1) AS update_id
             FROM calls c JOIN employees e ON e.id = c.employee_id
             WHERE c.call_date = ? ORDER BY c.id DESC",
        )
        .bind(day)
        .fetch_all(&state.pool)
        .await?
    } else {
        sqlx::query(
            "SELECT c.id, c.employee_id, e.name AS employee_name, c.execution_id, c.status, c.provider_status,
                    c.source, c.call_date, c.duration_seconds, c.error, c.processing_status, c.processing_error,
                    c.last_synced_at, c.updated_at, c.created_at, c.transcript_purged_at,
                    c.transcript IS NOT NULL AS has_transcript,
                    (SELECT u.id FROM updates u WHERE u.call_id = c.id LIMIT 1) AS update_id
             FROM calls c JOIN employees e ON e.id = c.employee_id
             ORDER BY c.id DESC",
        )
        .fetch_all(&state.pool)
        .await?
    };

    let allowed = if can_all {
        None
    } else {
        Some(
            rbac::build_directory(&state.pool, &user)
                .await?
                .allowed_backend_ids,
        )
    };

    let mut out = Vec::new();
    for r in rows {
        let eid: i64 = r.get("employee_id");
        if let Some(ref set) = allowed {
            if !set.contains(&eid) {
                continue;
            }
        }
        let status: String = r.get("status");
        let source: String = r.get("source");
        let call_date: Option<String> = r.get("call_date");
        let retry_eligible = matches!(
            status.as_str(),
            "failed" | "no_answer" | "busy" | "no_response"
        ) && call_date.as_deref() == Some(today.as_str());
        out.push(json!({
            "id": r.get::<i64, _>("id"),
            "employee_id": eid,
            "employee_name": r.get::<String, _>("employee_name"),
            "execution_id": r.get::<Option<String>, _>("execution_id"),
            "status": status,
            "provider_status": r.get::<Option<String>, _>("provider_status"),
            "source": source,
            "call_date": call_date,
            "duration_seconds": r.get::<Option<f64>, _>("duration_seconds"),
            "error": r.get::<Option<String>, _>("error"),
            "processing_status": r.get::<String, _>("processing_status"),
            "processing_error": r.get::<Option<String>, _>("processing_error"),
            "last_synced_at": r.get::<Option<String>, _>("last_synced_at"),
            "updated_at": r.get::<Option<String>, _>("updated_at"),
            "created_at": r.get::<String, _>("created_at"),
            "transcript_purged_at": r.get::<Option<String>, _>("transcript_purged_at"),
            "has_transcript": r.get::<i64, _>("has_transcript") != 0,
            "update_id": r.get::<Option<i64>, _>("update_id"),
            "is_simulated": source != "live",
            "retry_eligible": retry_eligible,
        }));
    }
    Ok(Json(out))
}

async fn sync_calls(State(state): State<AppState>, user: AuthUser) -> AppResult<Json<Value>> {
    let can_all = require_call_read(&user)?;
    let resolved = resolve_active_voice_provider(&state).await;
    if !resolved.provider.is_live() {
        return Ok(Json(json!({
            "synced": 0,
            "updated": 0,
            "results": [],
            "mode": resolved.mode,
            "provider": resolved.provider.provider_id(),
        })));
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
                let _ = sqlx::query(
                    "INSERT OR IGNORE INTO webhook_events (event_id, execution_id, provider_status) VALUES (?, ?, ?)",
                )
                .bind(&event_key)
                .bind(&exec_id)
                .bind(&exec_status.provider_status)
                .execute(&state.pool)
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

                let _ = sqlx::query(
                    "UPDATE webhook_events SET result = ? WHERE event_id = ? AND result IS NULL",
                )
                .bind(ingest_res)
                .bind(&event_key)
                .execute(&state.pool)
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
                tracing::warn!(
                    call_id = call_id,
                    execution_id = %exec_id,
                    error = %err,
                    "voice provider sync failed"
                );
                let _ = sqlx::query("UPDATE calls SET processing_error = ? WHERE id = ?")
                    .bind("voice provider sync failed")
                    .bind(call_id)
                    .execute(&state.pool)
                    .await;
                results.push(json!({
                    "call_id": call_id,
                    "execution_id": exec_id,
                    "error": "voice provider sync failed",
                    "updated": false,
                }));
            }
        }
    }

    Ok(Json(json!({
        "synced": results.len(),
        "updated": updated_count,
        "results": results,
        "mode": "live",
        "provider": resolved.provider.provider_id(),
    })))
}

fn contains_mention(haystack: &str, needle: &str) -> bool {
    let h = haystack.to_lowercase();
    let n = needle.trim().to_lowercase();
    if n.is_empty() {
        return false;
    }
    let bytes = h.as_bytes();
    let mut start = 0;
    while let Some(pos) = h[start..].find(&n) {
        let abs = start + pos;
        let end = abs + n.len();
        let before_ok = abs == 0 || !bytes[abs - 1].is_ascii_alphanumeric();
        let after_ok = end == bytes.len() || !bytes[end].is_ascii_alphanumeric();
        if before_ok && after_ok {
            return true;
        }
        start = abs + 1;
    }
    false
}

async fn build_call_context(state: &AppState, employee_id: i64) -> AppResult<(Value, Vec<i64>)> {
    let emp = sqlx::query("SELECT name, role, language FROM employees WHERE id = ?")
        .bind(employee_id)
        .fetch_optional(&state.pool)
        .await?
        .ok_or_else(|| AppError::NotFound("employee not found".into()))?;
    let emp_name: String = emp.get("name");
    let today = state.config.today_ist();

    let commitments = sqlx::query(
        "SELECT description, expected_date, status, blocker FROM commitments
         WHERE employee_id = ? AND status IN ('open', 'in_progress') ORDER BY id",
    )
    .bind(employee_id)
    .fetch_all(&state.pool)
    .await?;
    let prev_commitments: Vec<Value> = commitments
        .into_iter()
        .map(|c| {
            json!({
                "description": c.get::<String, _>("description"),
                "expected_date": c.get::<Option<String>, _>("expected_date"),
                "status": c.get::<String, _>("status"),
                "blocker": c.get::<Option<String>, _>("blocker"),
            })
        })
        .collect();
    let last_blockers: Vec<String> = sqlx::query_scalar::<_, String>(
        "SELECT blockers FROM updates WHERE employee_id = ? ORDER BY update_date DESC, id DESC LIMIT 1",
    )
    .bind(employee_id)
    .fetch_optional(&state.pool)
    .await?
    .and_then(|s| serde_json::from_str(&s).ok())
    .unwrap_or_default();

    // 1. Open promises owned by this employee
    let promise_rows = sqlx::query(
        "SELECT p.subject, p.due_date, p.due_time, b.name AS beneficiary
         FROM promises p
         JOIN employees b ON b.id = p.beneficiary_id
         WHERE p.owner_id = ? AND p.state = 'open'
         ORDER BY p.id",
    )
    .bind(employee_id)
    .fetch_all(&state.pool)
    .await?;
    let your_open_promises: Vec<Value> = promise_rows
        .into_iter()
        .map(|p| {
            let due_date: Option<String> = p.get("due_date");
            let due_time: Option<String> = p.get("due_time");
            let due = format!(
                "{} {}",
                due_date.unwrap_or_default(),
                due_time.unwrap_or_default()
            )
            .trim()
            .to_string();
            json!({
                "to": p.get::<String, _>("beneficiary"),
                "subject": p.get::<String, _>("subject"),
                "due": due,
            })
        })
        .collect();

    // 2. Approved follow-up questions & relay updates for this employee
    let action_rows = sqlx::query(
        "SELECT id, kind, description, payload
         FROM actions
         WHERE target_employee_id = ? AND state = 'approved'
         ORDER BY id",
    )
    .bind(employee_id)
    .fetch_all(&state.pool)
    .await?;
    let mut approved_follow_up_questions: Vec<String> = Vec::new();
    let mut updates_for_you: Vec<String> = Vec::new();
    let mut action_ids: Vec<i64> = Vec::new();
    for a in action_rows {
        let aid: i64 = a.get("id");
        let kind: String = a.get("kind");
        let description: String = a.get("description");
        let payload_s: String = a.get("payload");
        let payload: Value = serde_json::from_str(&payload_s).unwrap_or_else(|_| json!({}));
        match kind.as_str() {
            "follow_up_question" => {
                let q = payload
                    .get("question")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string())
                    .unwrap_or(description);
                approved_follow_up_questions.push(q);
                action_ids.push(aid);
            }
            "relay_eta" => {
                let msg = payload
                    .get("message")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string())
                    .unwrap_or(description);
                updates_for_you.push(msg);
                action_ids.push(aid);
            }
            _ => {}
        }
    }

    // 3. Teammates waiting on this employee (from teammates' latest updates' blockers/dependencies)
    let all_names: Vec<(i64, String)> = sqlx::query_as("SELECT id, name FROM employees")
        .fetch_all(&state.pool)
        .await?;
    let aliases: Vec<String> =
        sqlx::query_scalar("SELECT alias FROM person_aliases WHERE employee_id = ?")
            .bind(employee_id)
            .fetch_all(&state.pool)
            .await
            .unwrap_or_default();

    let mut match_terms: Vec<String> = vec![emp_name.clone()];
    if let Some(first) = emp_name.split_whitespace().next() {
        let first_lower = first.to_lowercase();
        let same_first_count = all_names
            .iter()
            .filter(|(_, n)| {
                n.split_whitespace()
                    .next()
                    .map(|f| f.eq_ignore_ascii_case(&first_lower))
                    .unwrap_or(false)
            })
            .count();
        if same_first_count == 1 && first.len() >= 2 {
            match_terms.push(first.to_string());
        }
    }
    for alias in aliases {
        if !alias.trim().is_empty() {
            match_terms.push(alias);
        }
    }

    let teammate_updates = sqlx::query(
        "SELECT u.employee_id, e.name AS employee_name, u.update_date, u.blockers, u.dependencies
         FROM updates u
         JOIN employees e ON e.id = u.employee_id
         WHERE u.employee_id != ? AND u.update_date <= ?
         ORDER BY u.update_date DESC, u.id DESC",
    )
    .bind(employee_id)
    .bind(&today)
    .fetch_all(&state.pool)
    .await?;

    let mut seen_teammates: HashSet<i64> = HashSet::new();
    let mut teammates_waiting_on_you: Vec<Value> = Vec::new();
    for u in teammate_updates {
        let tid: i64 = u.get("employee_id");
        if !seen_teammates.insert(tid) {
            continue;
        }
        let tname: String = u.get("employee_name");
        let udate: String = u.get("update_date");
        let blockers_s: String = u.get("blockers");
        let deps_s: String = u.get("dependencies");
        let blockers: Vec<String> = serde_json::from_str(&blockers_s).unwrap_or_default();
        let deps: Vec<String> = serde_json::from_str(&deps_s).unwrap_or_default();

        let matched_item = blockers
            .iter()
            .chain(deps.iter())
            .find(|item| match_terms.iter().any(|term| contains_mention(item, term)));

        if let Some(subject) = matched_item {
            teammates_waiting_on_you.push(json!({
                "name": tname,
                "waiting_for": subject,
                "since": udate,
            }));
        }
    }

    Ok((
        json!({
            "employee_name": emp_name,
            "role": emp.get::<Option<String>, _>("role"),
            "language": emp.get::<String, _>("language"),
            "previous_commitments": prev_commitments,
            "last_reported_blockers": last_blockers,
            "scrum_questions": [
                "What did you complete yesterday?",
                "What are you planning to work on today?",
                "Are you facing any blockers?"
            ],
            "teammates_waiting_on_you": teammates_waiting_on_you,
            "approved_follow_up_questions": approved_follow_up_questions,
            "updates_for_you": updates_for_you,
            "your_open_promises": your_open_promises,
        }),
        action_ids,
    ))
}

async fn context_preview(
    State(state): State<AppState>,
    user: AuthUser,
    Path(employee_id): Path<i64>,
) -> AppResult<Json<Value>> {
    user.require_permission("calls:initiate")?;
    let dir = rbac::build_directory(&state.pool, &user).await?;
    if !dir.allowed_backend_ids.contains(&employee_id) {
        return Err(AppError::NotFound("employee not found".into()));
    }
    let (ctx, _) = build_call_context(&state, employee_id).await?;
    let resolved = resolve_active_voice_provider(&state).await;
    Ok(Json(json!({
        "as_of": state.config.today_ist(),
        "live": resolved.provider.is_live(),
        "provider": resolved.provider_name,
        "user_data": ctx,
    })))
}

async fn call_detail(
    State(state): State<AppState>,
    user: AuthUser,
    Path(call_id): Path<i64>,
) -> AppResult<Json<Value>> {
    let can_all = require_call_read(&user)?;
    let r = sqlx::query(
        "SELECT c.*, e.name AS employee_name FROM calls c JOIN employees e ON e.id = c.employee_id WHERE c.id = ?",
    )
    .bind(call_id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(|| AppError::NotFound("call not found".into()))?;

    let eid: i64 = r.get("employee_id");
    if !can_all {
        let dir = rbac::build_directory(&state.pool, &user).await?;
        if !dir.allowed_backend_ids.contains(&eid) {
            return Err(AppError::Forbidden(format!(
                "Forbidden: role \"{}\" cannot view call #{call_id}",
                user.role.label
            )));
        }
    }

    let transcript: Option<String> = r.get("transcript");
    if transcript.is_some() {
        let cid_str = call_id.to_string();
        audit_log(
            &state.pool,
            &user.name,
            "transcript_viewed",
            "call",
            Some(&cid_str),
            None,
        )
        .await;
    }

    let update_row = sqlx::query("SELECT * FROM updates WHERE call_id = ? LIMIT 1")
        .bind(call_id)
        .fetch_optional(&state.pool)
        .await?;
    let update = update_row.map(|u| {
        let b: String = u.get("blockers");
        let d: String = u.get("dependencies");
        let ud: String = u.get("uncertain_dependencies");
        json!({
            "id": u.get::<i64, _>("id"),
            "employee_id": u.get::<i64, _>("employee_id"),
            "call_id": u.get::<Option<i64>, _>("call_id"),
            "update_date": u.get::<String, _>("update_date"),
            "yesterday_update": u.get::<Option<String>, _>("yesterday_update"),
            "previous_commitment_status": u.get::<String, _>("previous_commitment_status"),
            "today_plan": u.get::<Option<String>, _>("today_plan"),
            "blockers": serde_json::from_str::<Value>(&b).unwrap_or_else(|_| json!([])),
            "dependencies": serde_json::from_str::<Value>(&d).unwrap_or_else(|_| json!([])),
            "uncertain_dependencies": serde_json::from_str::<Value>(&ud).unwrap_or_else(|_| json!([])),
            "expected_date": u.get::<Option<String>, _>("expected_date"),
            "notes": u.get::<Option<String>, _>("notes"),
            "extraction_method": u.get::<String, _>("extraction_method"),
            "corrected": u.get::<i64, _>("corrected") != 0,
        })
    });

    let exec_id: Option<String> = r.get("execution_id");
    let webhooks = if let Some(ref ex) = exec_id {
        sqlx::query("SELECT event_id, provider_status, result, received_at FROM webhook_events WHERE execution_id = ? ORDER BY received_at")
            .bind(ex)
            .fetch_all(&state.pool)
            .await?
            .into_iter()
            .map(|w| json!({
                "event_id": w.get::<String, _>("event_id"),
                "provider_status": w.get::<Option<String>, _>("provider_status"),
                "result": w.get::<Option<String>, _>("result"),
                "received_at": w.get::<String, _>("received_at"),
            }))
            .collect::<Vec<_>>()
    } else {
        vec![]
    };

    let source: String = r.get("source");
    Ok(Json(json!({
        "id": call_id,
        "employee_id": eid,
        "employee_name": r.get::<String, _>("employee_name"),
        "execution_id": exec_id,
        "status": r.get::<String, _>("status"),
        "provider_status": r.get::<Option<String>, _>("provider_status"),
        "source": source,
        "is_simulated": source != "live",
        "call_date": r.get::<Option<String>, _>("call_date"),
        "transcript": transcript,
        "has_transcript": transcript.is_some(),
        "duration_seconds": r.get::<Option<f64>, _>("duration_seconds"),
        "error": r.get::<Option<String>, _>("error"),
        "processing_status": r.get::<String, _>("processing_status"),
        "processing_error": r.get::<Option<String>, _>("processing_error"),
        "update": update,
        "commitment_events": [],
        "promises": [],
        "corrections": [],
        "webhook_events": webhooks,
    })))
}
