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
