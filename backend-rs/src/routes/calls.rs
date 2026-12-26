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
use uuid::Uuid;

use crate::auth::rbac::{self, AuthUser};
use crate::db::audit_log;
use crate::error::{AppError, AppResult};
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

#[derive(Debug, Clone)]
pub struct InitiatedCall {
    pub call_id: i64,
    pub execution_id: String,
    pub status: String,
    pub source: String,
    pub context: Value,
}

pub async fn initiate_dry_run_call(state: &AppState, employee_id: i64) -> AppResult<InitiatedCall> {
    let emp = sqlx::query("SELECT * FROM employees WHERE id = ?")
        .bind(employee_id)
        .fetch_optional(&state.pool)
        .await?
        .ok_or_else(|| AppError::NotFound(format!("employee {employee_id} not found")))?;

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

    let context = build_call_context(state, employee_id).await?;
    let exec_id = format!("dry-{}", &Uuid::new_v4().simple().to_string()[..12]);
    let (status, source) = ("dry_run", "simulated");

    let res = sqlx::query(
        "INSERT INTO calls (employee_id, execution_id, status, source, call_date, updated_at)
         VALUES (?, ?, ?, ?, ?, datetime('now'))",
    )
    .bind(employee_id)
    .bind(&exec_id)
    .bind(status)
    .bind(source)
    .bind(&today)
    .execute(&state.pool)
    .await?;

    let call_id = res.last_insert_rowid();
    Ok(InitiatedCall {
        call_id,
        execution_id: exec_id,
        status: status.to_string(),
        source: source.to_string(),
        context,
    })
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

    let call = initiate_dry_run_call(&state, body.employee_id).await?;
    let cid_str = call.call_id.to_string();
    audit_log(
        &state.pool,
        &user.name,
        "call_initiated",
        "call",
        Some(&cid_str),
        Some(&call.source),
    )
    .await;

    Ok((
        StatusCode::CREATED,
        Json(json!({
            "call_id": call.call_id,
            "execution_id": call.execution_id,
            "status": call.status,
            "source": call.source,
            "context": call.context,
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
    let _ = require_call_read(&user)?;
    Ok(Json(json!({
        "synced": 0,
        "updated": 0,
        "results": [],
        "mode": if state.config.bolna_live() { "live" } else { "simulated" },
    })))
}

async fn build_call_context(state: &AppState, employee_id: i64) -> AppResult<Value> {
    let emp = sqlx::query("SELECT name, role, language FROM employees WHERE id = ?")
        .bind(employee_id)
        .fetch_optional(&state.pool)
        .await?
        .ok_or_else(|| AppError::NotFound("employee not found".into()))?;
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

    Ok(json!({
        "employee_name": emp.get::<String, _>("name"),
        "role": emp.get::<Option<String>, _>("role"),
        "language": emp.get::<String, _>("language"),
        "previous_commitments": prev_commitments,
        "last_reported_blockers": last_blockers,
        "scrum_questions": [
            "What did you complete yesterday?",
            "What are you planning to work on today?",
            "Are you facing any blockers?"
        ],
        "teammates_waiting_on_you": [],
        "approved_follow_up_questions": [],
        "updates_for_you": [],
        "your_open_promises": [],
    }))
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
    let ctx = build_call_context(&state, employee_id).await?;
    Ok(Json(json!({
        "as_of": state.config.today_ist(),
        "live": state.config.bolna_live(),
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
    let mut commitment_events: Vec<Value> = Vec::new();
    let mut promises: Vec<Value> = Vec::new();
    let mut corrections: Vec<Value> = Vec::new();

    let update = if let Some(u) = update_row {
        let uid: i64 = u.get("id");
        let b: String = u.get("blockers");
        let d: String = u.get("dependencies");
        let ud: String = u.get("uncertain_dependencies");

        let ce_rows = sqlx::query(
            "SELECT ce.*, c.description FROM commitment_events ce
             JOIN commitments c ON c.id = ce.commitment_id
             WHERE ce.source_update_id = ? ORDER BY ce.id",
        )
        .bind(uid)
        .fetch_all(&state.pool)
        .await?;
        commitment_events = ce_rows
            .into_iter()
            .map(|e| {
                json!({
                    "id": e.get::<i64, _>("id"),
                    "commitment_id": e.get::<i64, _>("commitment_id"),
                    "description": e.get::<String, _>("description"),
                    "status": e.get::<String, _>("status"),
                    "note": e.get::<Option<String>, _>("note"),
                    "source_update_id": e.get::<Option<i64>, _>("source_update_id"),
                    "event_date": e.get::<Option<String>, _>("event_date"),
                    "actor": e.get::<String, _>("actor"),
                })
            })
            .collect();

        let p_rows = sqlx::query(
            "SELECT p.*, b.name AS beneficiary_name FROM promises p
             JOIN employees b ON b.id = p.beneficiary_id
             WHERE p.source_update_id = ? ORDER BY p.id",
        )
        .bind(uid)
        .fetch_all(&state.pool)
        .await?;
        promises = p_rows
            .into_iter()
            .map(|p| {
                json!({
                    "id": p.get::<i64, _>("id"),
                    "owner_id": p.get::<i64, _>("owner_id"),
                    "beneficiary_id": p.get::<i64, _>("beneficiary_id"),
                    "beneficiary_name": p.get::<String, _>("beneficiary_name"),
                    "subject": p.get::<String, _>("subject"),
                    "due_date": p.get::<Option<String>, _>("due_date"),
                    "due_time": p.get::<Option<String>, _>("due_time"),
                    "source_update_id": p.get::<Option<i64>, _>("source_update_id"),
                    "quote": p.get::<Option<String>, _>("quote"),
                    "state": p.get::<String, _>("state"),
                    "created_date": p.get::<Option<String>, _>("created_date"),
                })
            })
            .collect();

        let corr_rows = sqlx::query("SELECT * FROM corrections WHERE update_id = ? ORDER BY id")
            .bind(uid)
            .fetch_all(&state.pool)
            .await?;
        corrections = corr_rows
            .into_iter()
            .map(|c| {
                json!({
                    "id": c.get::<i64, _>("id"),
                    "update_id": uid,
                    "field": c.get::<String, _>("field"),
                    "old_value": c.get::<Option<String>, _>("old_value"),
                    "new_value": c.get::<Option<String>, _>("new_value"),
                    "corrected_by": c.get::<String, _>("corrected_by"),
                    "created_at": c.get::<String, _>("created_at"),
                })
            })
            .collect();

        Some(json!({
            "id": uid,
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
        }))
    } else {
        None
    };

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
        "commitment_events": commitment_events,
        "promises": promises,
        "corrections": corrections,
        "webhook_events": webhooks,
    })))
}
