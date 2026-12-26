use axum::{
    extract::{Path, State},
    http::StatusCode,
    routing::{get, post},
    Json, Router,
};
use serde::Deserialize;
use standly_domain::{
    AppError, AppMode, CallSource, DemoResetResponse, DemoScenario, DemoScenarioDetail, DemoStatus,
    ExtractRequest, SimulateCallRequest, SimulationResult, SimulationTraceStep,
};
use std::collections::HashMap;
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

    let (emp_name, roster) =
        standly_storage::webhooks::load_employee_and_roster(&state.pool, body.employee_id).await?;

    let extracted = match state
        .ai
        .extract_standup(&ExtractRequest {
            transcript: redacted.clone(),
            employee_name: emp_name,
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
            context_sent: HashMap::new(),
            trace: vec![SimulationTraceStep {
                step: "simulated_call".into(),
                status: Some("completed".into()),
                result: Some("processed".into()),
                detail: "Simulated standup transcript ingested".into(),
            }],
            update: None,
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
