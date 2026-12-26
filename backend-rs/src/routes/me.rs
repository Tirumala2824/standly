use axum::{
    extract::State,
    http::StatusCode,
    routing::{get, post},
    Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::Row;

use crate::auth::rbac::AuthUser;
use crate::db::audit_log;
use crate::error::{AppError, AppResult};
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/me", get(my_record))
        .route("/api/me/check-in", post(my_check_in))
        .route("/api/me/consent", post(my_consent))
        .route("/api/me/skip-today", post(my_skip_today))
        .route("/api/me/export", get(my_export))
        .route("/api/me/deletion-request", post(my_deletion_request))
}

async fn find_self_employee(
    state: &AppState,
    user: &AuthUser,
) -> AppResult<sqlx::sqlite::SqliteRow> {
    sqlx::query("SELECT * FROM employees WHERE lower(name) = lower(?)")
        .bind(&user.name)
        .fetch_optional(&state.pool)
        .await?
        .ok_or_else(|| AppError::NotFound("No engineer record is linked to this account".into()))
}

async fn build_self_record(state: &AppState, emp: &sqlx::sqlite::SqliteRow) -> AppResult<Value> {
    let emp_id: i64 = emp.get("id");
    let today = state.config.today_ist();
    let skip_date: Option<String> = emp.get("skip_date");

    let updates = sqlx::query("SELECT * FROM updates WHERE employee_id = ? ORDER BY update_date DESC, id DESC")
        .bind(emp_id)
        .fetch_all(&state.pool)
        .await?
        .into_iter()
        .map(|r| {
            let b: String = r.get("blockers");
            let d: String = r.get("dependencies");
            let ud: String = r.get("uncertain_dependencies");
            json!({
                "id": r.get::<i64, _>("id"),
                "employee_id": emp_id,
                "call_id": r.get::<Option<i64>, _>("call_id"),
                "update_date": r.get::<String, _>("update_date"),
                "yesterday_update": r.get::<Option<String>, _>("yesterday_update"),
                "previous_commitment_status": r.get::<String, _>("previous_commitment_status"),
                "today_plan": r.get::<Option<String>, _>("today_plan"),
                "blockers": serde_json::from_str::<Value>(&b).unwrap_or_else(|_| json!([])),
                "dependencies": serde_json::from_str::<Value>(&d).unwrap_or_else(|_| json!([])),
                "uncertain_dependencies": serde_json::from_str::<Value>(&ud).unwrap_or_else(|_| json!([])),
                "extraction_method": r.get::<String, _>("extraction_method"),
                "corrected": r.get::<i64, _>("corrected") != 0,
            })
        })
        .collect::<Vec<_>>();

    let commitments = sqlx::query(
        "SELECT c.*, e.name AS employee_name FROM commitments c JOIN employees e ON e.id = c.employee_id WHERE c.employee_id = ? ORDER BY c.id",
    )
    .bind(emp_id)
    .fetch_all(&state.pool)
    .await?
    .into_iter()
    .map(|c| {
        let status: String = c.get("status");
        let expected: Option<String> = c.get("expected_date");
        let reported_done = c.get::<i64, _>("reported_done") != 0;
        let verified = c.get::<i64, _>("verified") != 0;
        let effective = if (status == "open" || status == "in_progress")
            && expected.as_deref().map(|d| d < today.as_str()).unwrap_or(false)
        {
            "delayed"
        } else {
            status.as_str()
        };
        json!({
            "id": c.get::<i64, _>("id"),
            "employee_id": emp_id,
            "employee_name": c.get::<String, _>("employee_name"),
            "description": c.get::<String, _>("description"),
            "expected_date": expected,
            "status": status,
            "effective_status": effective,
            "reported_done": reported_done,
            "verified": verified,
            "blocker": c.get::<Option<String>, _>("blocker"),
        })
    })
    .collect::<Vec<_>>();

    let views = sqlx::query(
        "SELECT a.actor, a.created_at, a.target_id AS call_id FROM audit_log a
         JOIN calls c ON CAST(a.target_id AS INTEGER) = c.id
         WHERE a.action = 'transcript_viewed' AND a.target_type = 'call' AND c.employee_id = ?
         ORDER BY a.id DESC",
    )
    .bind(emp_id)
    .fetch_all(&state.pool)
    .await?
    .into_iter()
    .map(|v| {
        json!({
            "actor": v.get::<String, _>("actor"),
            "created_at": v.get::<String, _>("created_at"),
            "call_id": v.get::<Option<String>, _>("call_id"),
        })
    })
    .collect::<Vec<_>>();

    Ok(json!({
        "employee": {
            "id": emp_id,
            "name": emp.get::<String, _>("name"),
            "role": emp.get::<Option<String>, _>("role"),
            "consent": emp.get::<i64, _>("consent") != 0,
            "calling_window_start": emp.get::<String, _>("calling_window_start"),
            "calling_window_end": emp.get::<String, _>("calling_window_end"),
            "timezone": emp.get::<String, _>("timezone"),
            "language": emp.get::<String, _>("language"),
            "skip_date": skip_date,
            "skipping_today": skip_date.as_deref() == Some(today.as_str()),
        },
        "updates": updates,
        "commitments": commitments,
        "promises": [],
        "transcript_views": views,
        "never_stored": ["performance scores", "ratings", "sentiment", "rankings"],
    }))
}

async fn my_record(State(state): State<AppState>, user: AuthUser) -> AppResult<Json<Value>> {
    let emp = find_self_employee(&state, &user).await?;
    Ok(Json(build_self_record(&state, &emp).await?))
}

#[derive(Debug, Deserialize)]
struct CheckInIn {
    yesterday_update: String,
    today_plan: String,
    #[serde(default)]
    blockers: Vec<String>,
    call_id: Option<i64>,
    previous_commitment_status: Option<String>,
}

async fn my_check_in(
    State(state): State<AppState>,
    user: AuthUser,
    Json(body): Json<CheckInIn>,
) -> AppResult<(StatusCode, Json<Value>)> {
    let emp = find_self_employee(&state, &user).await?;
    let emp_id: i64 = emp.get("id");
    let emp_name: String = emp.get("name");
    let today = state.config.today_ist();

    let yesterday = body.yesterday_update.trim().to_string();
    let today_plan = body.today_plan.trim().to_string();
    if yesterday.is_empty() {
        return Err(AppError::Unprocessable(
            "yesterday_update is required".into(),
        ));
    }
    if today_plan.is_empty() {
        return Err(AppError::Unprocessable("today_plan is required".into()));
    }

    let blockers: Vec<String> = body
        .blockers
        .into_iter()
        .map(|b| b.trim().to_string())
        .filter(|b| !b.is_empty())
        .collect();

    let prev_status = body
        .previous_commitment_status
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("unknown");
    if !matches!(
        prev_status,
        "completed" | "partially_completed" | "not_completed" | "unknown"
    ) {
        return Err(AppError::Unprocessable(
            "previous_commitment_status must be completed, partially_completed, not_completed, or unknown".into(),
        ));
    }

    // Do not overwrite an existing completed standup update for today.
    let existing = sqlx::query(
        "SELECT id, extraction_method FROM updates WHERE employee_id = ? AND update_date = ? LIMIT 1",
    )
    .bind(emp_id)
    .bind(&today)
    .fetch_optional(&state.pool)
    .await?;
    if let Some(row) = existing {
        let existing_id: i64 = row.get("id");
        let method: String = row.get("extraction_method");
        let detail = if method == "text_checkin" {
            format!(
                "You already submitted a text check-in for today (update #{existing_id}). Edit it via PATCH /api/updates/{existing_id}."
            )
        } else {
            format!(
                "A completed voice standup update already exists for today (update #{existing_id}). Edit it via PATCH /api/updates/{existing_id}."
            )
        };
        return Err(AppError::Conflict(detail));
    }

    if let Some(cid) = body.call_id {
        let call_owner: Option<i64> =
            sqlx::query_scalar("SELECT employee_id FROM calls WHERE id = ?")
                .bind(cid)
                .fetch_optional(&state.pool)
                .await?;
        match call_owner {
            None => return Err(AppError::NotFound(format!("call #{cid} not found"))),
            Some(owner_id) if owner_id != emp_id => {
                return Err(AppError::Forbidden(format!(
                    "Forbidden: call #{cid} does not belong to you"
                )));
            }
            Some(_) => {}
        }
    }

    let blockers_json = serde_json::to_string(&blockers).unwrap_or_else(|_| "[]".into());
    let res = sqlx::query(
        "INSERT INTO updates (
            employee_id, call_id, update_date, yesterday_update, previous_commitment_status,
            today_plan, blockers, dependencies, uncertain_dependencies, extraction_method
         ) VALUES (?, ?, ?, ?, ?, ?, ?, '[]', '[]', 'text_checkin')",
    )
    .bind(emp_id)
    .bind(body.call_id)
    .bind(&today)
    .bind(&yesterday)
    .bind(prev_status)
    .bind(&today_plan)
    .bind(&blockers_json)
    .execute(&state.pool)
    .await?;

    let update_id = res.last_insert_rowid();
    let uid_str = update_id.to_string();
    let detail = body
        .call_id
        .map(|cid| format!("self-service text check-in for call #{cid}"))
        .unwrap_or_else(|| "self-service text check-in".to_string());
    audit_log(
        &state.pool,
        &user.name,
        "text_checkin_submitted",
        "update",
        Some(&uid_str),
        Some(&detail),
    )
    .await;

    Ok((
        StatusCode::CREATED,
        Json(json!({
            "id": update_id,
            "employee_id": emp_id,
            "employee_name": emp_name,
            "call_id": body.call_id,
            "update_date": today,
            "yesterday_update": yesterday,
            "previous_commitment_status": prev_status,
            "today_plan": today_plan,
            "blockers": blockers,
            "dependencies": [],
            "uncertain_dependencies": [],
            "extraction_method": "text_checkin",
            "corrected": false,
        })),
    ))
}

#[derive(Debug, Deserialize)]
struct ConsentIn {
    consent: bool,
}

async fn my_consent(
    State(state): State<AppState>,
    user: AuthUser,
    Json(body): Json<ConsentIn>,
) -> AppResult<Json<Value>> {
    let emp = find_self_employee(&state, &user).await?;
    let emp_id: i64 = emp.get("id");
    sqlx::query(
        "UPDATE employees SET consent = ?, consent_updated_at = datetime('now') WHERE id = ?",
    )
    .bind(if body.consent { 1 } else { 0 })
    .bind(emp_id)
    .execute(&state.pool)
    .await?;
    let id_str = emp_id.to_string();
    audit_log(
        &state.pool,
        &user.name,
        if body.consent {
            "consent_granted"
        } else {
            "consent_withdrawn"
        },
        "employee",
        Some(&id_str),
        Some("self-service"),
    )
    .await;
    Ok(Json(json!({ "consent": body.consent })))
}

async fn my_skip_today(State(state): State<AppState>, user: AuthUser) -> AppResult<Json<Value>> {
    let emp = find_self_employee(&state, &user).await?;
    let emp_id: i64 = emp.get("id");
    let today = state.config.today_ist();
    sqlx::query("UPDATE employees SET skip_date = ? WHERE id = ?")
        .bind(&today)
        .bind(emp_id)
        .execute(&state.pool)
        .await?;
    let id_str = emp_id.to_string();
    audit_log(
        &state.pool,
        &user.name,
        "skip_today",
        "employee",
        Some(&id_str),
        Some("self-service"),
    )
    .await;
    Ok(Json(json!({ "skip_date": today })))
}

async fn my_export(State(state): State<AppState>, user: AuthUser) -> AppResult<Json<Value>> {
    let emp = find_self_employee(&state, &user).await?;
    let emp_id: i64 = emp.get("id");
    let id_str = emp_id.to_string();
    audit_log(
        &state.pool,
        &user.name,
        "data_exported",
        "employee",
        Some(&id_str),
        Some("self-service"),
    )
    .await;
    let mut rec = build_self_record(&state, &emp).await?;
    if let Some(obj) = rec.as_object_mut() {
        obj.insert(
            "exported_at".into(),
            json!(state.config.now_ist().to_rfc3339()),
        );
    }
    Ok(Json(rec))
}

async fn my_deletion_request(
    State(state): State<AppState>,
    user: AuthUser,
) -> AppResult<(StatusCode, Json<Value>)> {
    let emp = find_self_employee(&state, &user).await?;
    let emp_id: i64 = emp.get("id");
    let id_str = emp_id.to_string();
    audit_log(
        &state.pool,
        &user.name,
        "deletion_requested",
        "employee",
        Some(&id_str),
        Some("self-service"),
    )
    .await;
    Ok((
        StatusCode::ACCEPTED,
        Json(json!({
            "status": "requested",
            "detail": "An administrator will action this request. Nothing has been deleted yet."
        })),
    ))
}
