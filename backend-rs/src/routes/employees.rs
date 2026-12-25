use axum::{
    extract::{Path, State},
    http::StatusCode,
    routing::{get, patch, post},
    Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::Row;

use crate::auth::rbac::{self, AuthUser};
use crate::db::audit_log;
use crate::error::{AppError, AppResult};
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/employees", get(list_employees).post(create_employee))
        .route("/api/employees/:emp_id", patch(edit_employee))
        .route("/api/employees/:emp_id/calls", get(employee_calls))
        .route("/api/employees/:emp_id/skip-today", post(skip_today))
}

async fn shape_employee(state: &AppState, emp_id: i64) -> AppResult<Value> {
    let r = sqlx::query("SELECT * FROM employees WHERE id = ?")
        .bind(emp_id)
        .fetch_optional(&state.pool)
        .await?
        .ok_or_else(|| AppError::NotFound("employee not found".into()))?;
    let role: Option<String> = r.get("role");
    let skip_date: Option<String> = r.get("skip_date");
    let today = state.config.today_ist();
    let last_call = sqlx::query(
        "SELECT status, call_date, source FROM calls WHERE employee_id = ? ORDER BY id DESC LIMIT 1",
    )
    .bind(emp_id)
    .fetch_optional(&state.pool)
    .await?
    .map(|c| {
        json!({
            "status": c.get::<String, _>("status"),
            "call_date": c.get::<Option<String>, _>("call_date"),
            "source": c.get::<String, _>("source"),
        })
    });

    Ok(json!({
        "id": emp_id,
        "team_id": r.get::<i64, _>("team_id"),
        "name": r.get::<String, _>("name"),
        "phone": r.get::<String, _>("phone"),
        "role": role,
        "team": rbac::parse_team(role.as_deref()),
        "consent": r.get::<i64, _>("consent") != 0,
        "calling_window_start": r.get::<String, _>("calling_window_start"),
        "calling_window_end": r.get::<String, _>("calling_window_end"),
        "timezone": r.get::<String, _>("timezone"),
        "language": r.get::<String, _>("language"),
        "skip_date": skip_date,
        "skipping_today": skip_date.as_deref() == Some(today.as_str()),
        "consent_updated_at": r.get::<Option<String>, _>("consent_updated_at"),
        "created_at": r.get::<String, _>("created_at"),
        "last_call": last_call,
    }))
}

#[derive(Debug, Deserialize)]
struct EmployeeIn {
    name: String,
    phone: String,
    role: Option<String>,
    #[serde(default = "default_team_id")]
    team_id: i64,
    #[serde(default)]
    consent: bool,
    #[serde(default = "default_start")]
    calling_window_start: String,
    #[serde(default = "default_end")]
    calling_window_end: String,
    #[serde(default = "default_tz")]
    timezone: String,
    #[serde(default = "default_lang")]
    language: String,
}

fn default_team_id() -> i64 {
    1
}
fn default_start() -> String {
    "10:00".into()
}
fn default_end() -> String {
    "18:00".into()
}
fn default_tz() -> String {
    "Asia/Kolkata".into()
}
fn default_lang() -> String {
    "en".into()
}

async fn create_employee(
    State(state): State<AppState>,
    user: AuthUser,
    Json(body): Json<EmployeeIn>,
) -> AppResult<(StatusCode, Json<Value>)> {
    user.require_permission("team:manage")?;
    if body.name.trim().is_empty() || body.phone.trim().len() < 6 {
        return Err(AppError::Unprocessable(
            "valid name and phone are required".into(),
        ));
    }
    let res = sqlx::query(
        "INSERT INTO employees (team_id, name, phone, role, consent, calling_window_start, calling_window_end, timezone, language, consent_updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, datetime('now'))",
    )
    .bind(body.team_id)
    .bind(body.name.trim())
    .bind(body.phone.trim())
    .bind(&body.role)
    .bind(if body.consent { 1 } else { 0 })
    .bind(&body.calling_window_start)
    .bind(&body.calling_window_end)
    .bind(&body.timezone)
    .bind(&body.language)
    .execute(&state.pool)
    .await?;

    let id = res.last_insert_rowid();
    let id_str = id.to_string();
    audit_log(
        &state.pool,
        &user.name,
        if body.consent {
            "consent_set"
        } else {
            "consent_not_given"
        },
        "employee",
        Some(&id_str),
        None,
    )
    .await;
    Ok((StatusCode::CREATED, Json(shape_employee(&state, id).await?)))
}

async fn list_employees(
    State(state): State<AppState>,
    user: AuthUser,
) -> AppResult<Json<Vec<Value>>> {
    let allowed = rbac::build_directory(&state.pool, &user)
        .await?
        .allowed_backend_ids;
    let rows = sqlx::query("SELECT id FROM employees ORDER BY id")
        .fetch_all(&state.pool)
        .await?;
    let mut out = Vec::new();
    for r in rows {
        let id: i64 = r.get("id");
        if allowed.contains(&id) {
            out.push(shape_employee(&state, id).await?);
        }
    }
    Ok(Json(out))
}

async fn employee_calls(
    State(state): State<AppState>,
    user: AuthUser,
    Path(emp_id): Path<i64>,
) -> AppResult<Json<Vec<Value>>> {
    let allowed = rbac::build_directory(&state.pool, &user)
        .await?
        .allowed_backend_ids;
    if !allowed.contains(&emp_id) {
        return Err(AppError::NotFound("employee not found".into()));
    }
    let rows = sqlx::query(
        "SELECT id, execution_id, status, source, call_date, duration_seconds, processing_status
         FROM calls WHERE employee_id = ? ORDER BY id DESC",
    )
    .bind(emp_id)
    .fetch_all(&state.pool)
    .await?;
    let out = rows
        .into_iter()
        .map(|r| {
            json!({
                "id": r.get::<i64, _>("id"),
                "execution_id": r.get::<Option<String>, _>("execution_id"),
                "status": r.get::<String, _>("status"),
                "source": r.get::<String, _>("source"),
                "call_date": r.get::<Option<String>, _>("call_date"),
                "duration_seconds": r.get::<Option<f64>, _>("duration_seconds"),
                "processing_status": r.get::<String, _>("processing_status"),
            })
        })
        .collect();
    Ok(Json(out))
}

#[derive(Debug, Deserialize)]
struct EmployeePatch {
    name: Option<String>,
    phone: Option<String>,
    role: Option<String>,
    consent: Option<bool>,
    calling_window_start: Option<String>,
    calling_window_end: Option<String>,
    timezone: Option<String>,
    language: Option<String>,
    skip_date: Option<String>,
}

async fn edit_employee(
    State(state): State<AppState>,
    user: AuthUser,
    Path(emp_id): Path<i64>,
    Json(body): Json<EmployeePatch>,
) -> AppResult<Json<Value>> {
    user.require_permission("team:manage")?;
    let before = shape_employee(&state, emp_id).await?;
    let prev_consent = before
        .get("consent")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    if let Some(ref v) = body.name {
        sqlx::query("UPDATE employees SET name = ? WHERE id = ?")
            .bind(v.trim())
            .bind(emp_id)
            .execute(&state.pool)
            .await?;
    }
    if let Some(ref v) = body.phone {
        sqlx::query("UPDATE employees SET phone = ? WHERE id = ?")
            .bind(v.trim())
            .bind(emp_id)
            .execute(&state.pool)
            .await?;
    }
    if let Some(ref v) = body.role {
        sqlx::query("UPDATE employees SET role = ? WHERE id = ?")
            .bind(v)
            .bind(emp_id)
            .execute(&state.pool)
            .await?;
    }
    if let Some(v) = body.consent {
        sqlx::query(
            "UPDATE employees SET consent = ?, consent_updated_at = datetime('now') WHERE id = ?",
        )
        .bind(if v { 1 } else { 0 })
        .bind(emp_id)
        .execute(&state.pool)
        .await?;
        if v != prev_consent {
            let id_str = emp_id.to_string();
            audit_log(
                &state.pool,
                &user.name,
                if v {
                    "consent_granted"
                } else {
                    "consent_withdrawn"
                },
                "employee",
                Some(&id_str),
                None,
            )
            .await;
        }
    }
    if let Some(ref v) = body.calling_window_start {
        sqlx::query("UPDATE employees SET calling_window_start = ? WHERE id = ?")
            .bind(v)
            .bind(emp_id)
            .execute(&state.pool)
            .await?;
    }
    if let Some(ref v) = body.calling_window_end {
        sqlx::query("UPDATE employees SET calling_window_end = ? WHERE id = ?")
            .bind(v)
            .bind(emp_id)
            .execute(&state.pool)
            .await?;
    }
    if let Some(ref v) = body.timezone {
        sqlx::query("UPDATE employees SET timezone = ? WHERE id = ?")
            .bind(v)
            .bind(emp_id)
            .execute(&state.pool)
            .await?;
    }
    if let Some(ref v) = body.language {
        sqlx::query("UPDATE employees SET language = ? WHERE id = ?")
            .bind(v)
            .bind(emp_id)
            .execute(&state.pool)
            .await?;
    }
    if let Some(ref v) = body.skip_date {
        let val = if v.is_empty() { None } else { Some(v.as_str()) };
        sqlx::query("UPDATE employees SET skip_date = ? WHERE id = ?")
            .bind(val)
            .bind(emp_id)
            .execute(&state.pool)
            .await?;
    }

    Ok(Json(shape_employee(&state, emp_id).await?))
}

async fn skip_today(
    State(state): State<AppState>,
    user: AuthUser,
    Path(emp_id): Path<i64>,
) -> AppResult<Json<Value>> {
    user.require_permission("calls:initiate")?;
    let allowed = rbac::build_directory(&state.pool, &user)
        .await?
        .allowed_backend_ids;
    if !allowed.contains(&emp_id) {
        return Err(AppError::NotFound("employee not found".into()));
    }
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
        None,
    )
    .await;
    Ok(Json(shape_employee(&state, emp_id).await?))
}
