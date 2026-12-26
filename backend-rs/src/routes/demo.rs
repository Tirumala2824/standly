use axum::{
    extract::{Path, State},
    http::StatusCode,
    routing::{get, post},
    Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::auth::rbac::{self, AuthUser};
use crate::db::audit_log;
use crate::error::{AppError, AppResult};
use crate::seed::{redact_pii, reset_and_seed};
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/demo/status", get(demo_status))
        .route("/api/demo/scenarios/:scenario_id", get(demo_scenario))
        .route("/api/demo/simulate-call", post(simulate_call))
        .route("/api/demo/reset", post(reset))
}

fn load_scenarios(state: &AppState) -> Vec<Value> {
    let path = state.config.seeds_dir.join("demo_scenarios.json");
    let Ok(raw) = std::fs::read_to_string(path) else {
        return vec![];
    };
    let parsed: Value = serde_json::from_str(&raw).unwrap_or_else(|_| json!({}));
    parsed
        .get("scenarios")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default()
}

async fn demo_status(State(state): State<AppState>, _user: AuthUser) -> Json<Value> {
    let is_demo = state.config.is_demo();
    let scenarios = if is_demo {
        load_scenarios(&state)
            .into_iter()
            .map(|mut sc| {
                let lines = sc
                    .get("transcript")
                    .and_then(|v| v.as_array())
                    .map(|a| a.len())
                    .unwrap_or(0);
                if let Some(obj) = sc.as_object_mut() {
                    obj.remove("transcript");
                    obj.insert("lines".into(), json!(lines));
                }
                sc
            })
            .collect::<Vec<_>>()
    } else {
        vec![]
    };

    Json(json!({
        "mode": state.config.mode.as_str(),
        "is_demo": is_demo,
        "clock": state.config.now_ist().to_rfc3339(),
        "clock_pinned": is_demo && state.config.demo_now.is_some(),
        "bolna_live": state.config.bolna_live(),
        "scenarios": scenarios,
    }))
}

async fn demo_scenario(
    State(state): State<AppState>,
    _user: AuthUser,
    Path(scenario_id): Path<String>,
) -> AppResult<Json<Value>> {
    if !state.config.is_demo() {
        return Err(AppError::NotFound(
            "demo endpoints require STANDLY_MODE=demo".into(),
        ));
    }
    load_scenarios(&state)
        .into_iter()
        .find(|s| s.get("id").and_then(|v| v.as_str()) == Some(scenario_id.as_str()))
        .map(Json)
        .ok_or_else(|| AppError::NotFound("scenario not found".into()))
}

#[derive(Debug, Deserialize)]
struct SimulateCallIn {
    employee_id: i64,
    scenario_id: Option<String>,
    transcript: Option<Vec<String>>,
}

async fn simulate_call(
    State(state): State<AppState>,
    user: AuthUser,
    Json(body): Json<SimulateCallIn>,
) -> AppResult<(StatusCode, Json<Value>)> {
    user.require_permission("calls:initiate")?;
    if !state.config.is_demo() {
        return Err(AppError::NotFound(
            "demo endpoints require STANDLY_MODE=demo".into(),
        ));
    }
    let dir = rbac::build_directory(&state.pool, &user).await?;
    if !dir.allowed_backend_ids.contains(&body.employee_id) {
        return Err(AppError::NotFound("employee not found".into()));
    }

    let lines = if let Some(ref sc_id) = body.scenario_id {
        let sc = load_scenarios(&state)
            .into_iter()
            .find(|s| s.get("id").and_then(|v| v.as_str()) == Some(sc_id.as_str()))
            .ok_or_else(|| AppError::NotFound("scenario not found".into()))?;
        sc.get("transcript")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(|s| s.to_string()))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default()
    } else {
        body.transcript.unwrap_or_default()
    };

    if lines.is_empty() {
        return Err(AppError::Unprocessable(
            "give a scenario_id or transcript lines".into(),
        ));
    }

    let today = state.config.today_ist();
    let redacted = redact_pii(&lines.join("\n"));
    let exec_id = format!("sim-{}", &Uuid::new_v4().simple().to_string()[..12]);

    let call_res = sqlx::query(
        "INSERT INTO calls (employee_id, execution_id, status, provider_status, source, call_date, transcript, duration_seconds, processing_status, updated_at)
         VALUES (?, ?, 'completed', 'completed', 'simulated', ?, ?, 60.0, 'processed', datetime('now'))",
    )
    .bind(body.employee_id)
    .bind(&exec_id)
    .bind(&today)
    .bind(&redacted)
    .execute(&state.pool)
    .await?;
    let call_id = call_res.last_insert_rowid();

    let emp_name: String = sqlx::query_scalar("SELECT name FROM employees WHERE id = ?")
        .bind(body.employee_id)
        .fetch_one(&state.pool)
        .await?;
    let roster: Vec<String> = sqlx::query_scalar("SELECT name FROM employees")
        .fetch_all(&state.pool)
        .await?;

    let extracted = match state
        .ai
        .extract_standup(json!({
            "transcript": redacted,
            "employee_name": emp_name,
            "known_names": roster,
            "today": today,
        }))
        .await
    {
        Ok(resp) => Some(resp),
        Err(err) => {
            tracing::warn!(
                route = "/api/demo/simulate-call",
                skill = "standup-extraction",
                call_id = call_id,
                error = %err,
                "ai-service standup extraction failed; falling back to redacted transcript"
            );
            None
        }
    };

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
                Some(redacted.clone()),
                "unknown".into(),
                None,
                "[]".into(),
                "[]".into(),
                "[]".into(),
                "simulated".into(),
            )
        };

    let upd_res = sqlx::query(
        "INSERT INTO updates (employee_id, call_id, update_date, yesterday_update, previous_commitment_status, today_plan, blockers, dependencies, uncertain_dependencies, extraction_method)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(body.employee_id)
    .bind(call_id)
    .bind(&today)
    .bind(yesterday)
    .bind(status)
    .bind(plan)
    .bind(blockers)
    .bind(deps)
    .bind(uncertain)
    .bind(method)
    .execute(&state.pool)
    .await?;

    let cid_str = call_id.to_string();
    audit_log(
        &state.pool,
        &user.name,
        "demo_call_simulated",
        "call",
        Some(&cid_str),
        body.scenario_id.as_deref(),
    )
    .await;

    Ok((
        StatusCode::CREATED,
        Json(json!({
            "call_id": call_id,
            "execution_id": exec_id,
            "update_id": upd_res.last_insert_rowid(),
            "source": "simulated",
            "status": "completed",
        })),
    ))
}

async fn reset(State(state): State<AppState>, user: AuthUser) -> AppResult<Json<Value>> {
    user.require_permission("commitments:verify")?;
    if !state.config.is_demo() {
        return Err(AppError::NotFound(
            "demo endpoints require STANDLY_MODE=demo".into(),
        ));
    }
    let (employees, updates) = reset_and_seed(
        &state.pool,
        &state.config.seeds_dir,
        state.config.is_production(),
    )
    .await?;
    Ok(Json(json!({
        "reset": true,
        "employees": employees,
        "updates": updates,
        "clock": state.config.now_ist().to_rfc3339(),
    })))
}
