use axum::{
    extract::{Path, State},
    http::StatusCode,
    routing::{get, post},
    Json, Router,
};
use serde::Deserialize;
use sqlx::Row;
use standly_domain::{
    AppError, AppMode, CallSource, DemoResetResponse, DemoScenario, DemoScenarioDetail, DemoStatus,
    ExtractRequest, SimulateCallRequest, SimulationResult, SimulationTraceStep,
};
use uuid::Uuid;

use crate::auth::rbac::{self, ApiAuthUser};
use crate::config::RunMode;
use crate::db::audit_log;
use crate::error::AppResult;
use crate::seed::{redact_pii, reset_and_seed};
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/demo/status", get(demo_status))
        .route("/api/demo/scenarios/:scenario_id", get(demo_scenario))
        .route("/api/demo/simulate-call", post(simulate_call))
        .route("/api/demo/reset", post(reset))
}

#[derive(Debug, Deserialize)]
struct ScenariosFile {
    #[serde(default)]
    scenarios: Vec<DemoScenarioDetail>,
}

fn load_scenarios(state: &AppState) -> Vec<DemoScenarioDetail> {
    let path = state.config.seeds_dir.join("demo_scenarios.json");
    let Ok(raw) = std::fs::read_to_string(path) else {
        return vec![];
    };
    serde_json::from_str::<ScenariosFile>(&raw)
        .map(|f| f.scenarios)
        .unwrap_or_default()
}

fn app_mode(mode: &RunMode) -> AppMode {
    match mode {
        RunMode::Local => AppMode::Local,
        RunMode::Demo => AppMode::Demo,
        RunMode::Production => AppMode::Production,
    }
}

async fn demo_status(State(state): State<AppState>, _user: ApiAuthUser) -> Json<DemoStatus> {
    let is_demo = state.config.is_demo();
    let scenarios = if is_demo {
        load_scenarios(&state)
            .into_iter()
            .map(|sc| DemoScenario {
                id: sc.id,
                employee: sc.employee,
                title: sc.title,
                shows: sc.shows,
                duration_seconds: sc.duration_seconds,
                lines: sc.transcript.len(),
            })
            .collect()
    } else {
        vec![]
    };

    Json(DemoStatus {
        mode: app_mode(&state.config.mode),
        is_demo,
        clock: state.config.now_ist().to_rfc3339(),
        clock_pinned: is_demo && state.config.demo_now.is_some(),
        bolna_live: state.config.bolna_live(),
        scenarios,
    })
}

async fn demo_scenario(
    State(state): State<AppState>,
    _user: ApiAuthUser,
    Path(scenario_id): Path<String>,
) -> AppResult<Json<DemoScenarioDetail>> {
    if !state.config.is_demo() {
        return Err(AppError::NotFound("demo endpoints require STANDLY_MODE=demo".into()).into());
    }
    load_scenarios(&state)
        .into_iter()
        .find(|s| s.id == scenario_id)
        .map(Json)
        .ok_or_else(|| AppError::NotFound("scenario not found".into()).into())
}

async fn simulate_call(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Json(body): Json<SimulateCallRequest>,
) -> AppResult<(StatusCode, Json<SimulationResult>)> {
    user.require_permission("calls:initiate")?;
    if !state.config.is_demo() {
        return Err(AppError::NotFound("demo endpoints require STANDLY_MODE=demo".into()).into());
    }
    let dir = rbac::build_directory(&state.pool, &user).await?;
    if !dir.allowed_backend_ids.contains(&body.employee_id) {
        return Err(AppError::NotFound("employee not found".into()).into());
    }

    let lines = if let Some(ref sc_id) = body.scenario_id {
        let sc = load_scenarios(&state)
            .into_iter()
            .find(|s| s.id == *sc_id)
            .ok_or_else(|| AppError::NotFound("scenario not found".into()))?;
        sc.transcript
    } else {
        body.transcript.unwrap_or_default()
    };

    if lines.is_empty() {
        return Err(
            AppError::Unprocessable("give a scenario_id or transcript lines".into()).into(),
        );
    }

    let emp_guard = sqlx::query(
        "SELECT consent, timezone, skip_date, ooo_start_date, ooo_end_date FROM employees WHERE id = ?",
    )
    .bind(body.employee_id)
    .fetch_optional(&state.pool)
    .await?;
    let Some(emp_row) = emp_guard else {
        return Err(AppError::NotFound("employee not found".into()).into());
    };
    let consent: i64 = emp_row.get("consent");
    let tz: String = emp_row.get("timezone");
    let skip_date: Option<String> = emp_row.get("skip_date");
    let ooo_start: Option<String> = emp_row.get("ooo_start_date");
    let ooo_end: Option<String> = emp_row.get("ooo_end_date");
    let today = state.config.today_in_tz(&tz);
    if consent == 0 {
        return Err(
            AppError::Conflict("employee has not given consent to be called".into()).into(),
        );
    }
    if skip_date.as_deref() == Some(today.as_str()) {
        return Err(AppError::Conflict("employee asked to skip today's call".into()).into());
    }
    if standly_storage::time::is_date_in_ooo_range(&today, ooo_start.as_deref(), ooo_end.as_deref())
    {
        return Err(AppError::Conflict(format!(
            "employee is out of office ({} to {})",
            ooo_start.unwrap_or_default(),
            ooo_end.unwrap_or_default()
        ))
        .into());
    }

    let context_val = standly_storage::calls::build_call_context(&state.pool, body.employee_id)
        .await
        .ok()
        .and_then(|c| serde_json::to_value(c).ok())
        .and_then(|v| v.as_object().cloned())
        .map(|m| m.into_iter().collect())
        .unwrap_or_default();

    let redacted = redact_pii(&lines.join("\n"));
    let exec_id = format!("sim-{}", &Uuid::new_v4().simple().to_string()[..12]);

    let call_res = sqlx::query(
        "INSERT INTO calls (employee_id, execution_id, status, provider_status, source, call_date, transcript, duration_seconds, processing_status, updated_at)
         VALUES (?, ?, 'dry_run', 'dry_run', 'simulated', ?, ?, 60.0, 'pending', datetime('now'))",
    )
    .bind(body.employee_id)
    .bind(&exec_id)
    .bind(&today)
    .bind(&redacted)
    .execute(&state.pool)
    .await?;
    let call_id = call_res.last_insert_rowid();

    let _ = crate::routes::webhooks::ingest_call_execution(
        &state,
        crate::routes::webhooks::CallExecutionInput {
            call_id,
            employee_id: body.employee_id,
            call_date: &today,
            status: "disconnected",
            provider_status: "call-disconnected",
            raw_transcript: None,
            duration_seconds: None,
            error: None,
            extracted_data: None,
        },
    )
    .await?;

    let (emp_name, roster) =
        standly_storage::webhooks::load_employee_and_roster(&state.pool, body.employee_id).await?;

    let extracted = match state
        .ai
        .extract_standup(&ExtractRequest {
            transcript: redacted.clone(),
            employee_name: emp_name.clone(),
            known_names: roster,
            roster: None,
            aliases: None,
            extracted_data: None,
            today: Some(today.clone()),
        })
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

    let update_id = standly_storage::webhooks::insert_update_from_extraction(
        &state.pool,
        body.employee_id,
        call_id,
        &today,
        extracted.as_ref().map(|e| (&e.update, e.method.as_str())),
        Some(&redacted),
        "simulated",
    )
    .await?;

    let ext_update_json = extracted
        .as_ref()
        .and_then(|e| serde_json::to_value(&e.update).ok())
        .unwrap_or_else(|| {
            serde_json::json!({
                "employee_name": emp_name,
                "yesterday_update": redacted,
                "previous_commitment_status": "unknown",
                "today_plan": null,
                "blockers": [],
                "dependencies": [],
                "uncertain_dependencies": [],
            })
        });
    crate::routes::webhooks::process_update_skills(
        &state,
        body.employee_id,
        &emp_name,
        update_id,
        &today,
        &ext_update_json,
    )
    .await?;

    sqlx::query(
        "UPDATE calls SET status = 'completed', provider_status = 'completed', processing_status = 'processed', updated_at = datetime('now') WHERE id = ?",
    )
    .bind(call_id)
    .execute(&state.pool)
    .await?;

    let dup_result = crate::routes::webhooks::ingest_call_execution(
        &state,
        crate::routes::webhooks::CallExecutionInput {
            call_id,
            employee_id: body.employee_id,
            call_date: &today,
            status: "completed",
            provider_status: "completed",
            raw_transcript: Some(&redacted),
            duration_seconds: Some(60.0),
            error: None,
            extracted_data: None,
        },
    )
    .await?;

    let update_row = sqlx::query(
        "SELECT u.*, e.name AS employee_name FROM updates u JOIN employees e ON e.id = u.employee_id WHERE u.id = ?",
    )
    .bind(update_id)
    .fetch_optional(&state.pool)
    .await?
    .map(|r| standly_storage::updates::row_to_update(&r));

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
        Json(SimulationResult {
            call_id,
            execution_id: exec_id,
            update_id,
            source: CallSource::Simulated,
            status: "completed".into(),
            context_sent: context_val,
            trace: vec![
                SimulationTraceStep {
                    step: "initiate".into(),
                    status: Some("dry_run".into()),
                    result: Some("ok".into()),
                    detail: "Dry-run call initiated with consent, skip-today, and window guards"
                        .into(),
                },
                SimulationTraceStep {
                    step: "webhook".into(),
                    status: Some("call-disconnected".into()),
                    result: Some("ignored".into()),
                    detail: "Intermediate disconnect webhook recorded".into(),
                },
                SimulationTraceStep {
                    step: "webhook".into(),
                    status: Some("completed".into()),
                    result: Some("processed".into()),
                    detail: "Completed transcript redacted, extracted, and skills executed".into(),
                },
                SimulationTraceStep {
                    step: "webhook".into(),
                    status: Some("completed (redelivery)".into()),
                    result: Some(dup_result.into()),
                    detail: "Duplicate webhook redelivery safely ignored".into(),
                },
            ],
            update: update_row,
        }),
    ))
}

async fn reset(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
) -> AppResult<Json<DemoResetResponse>> {
    user.require_permission("commitments:verify")?;
    if !state.config.is_demo() {
        return Err(AppError::NotFound("demo endpoints require STANDLY_MODE=demo".into()).into());
    }
    let (employees, updates) = reset_and_seed(
        &state.pool,
        &state.config.seeds_dir,
        state.config.is_production(),
    )
    .await?;
    Ok(Json(DemoResetResponse {
        reset: true,
        employees,
        updates,
        clock: state.config.now_ist().to_rfc3339(),
    }))
}
