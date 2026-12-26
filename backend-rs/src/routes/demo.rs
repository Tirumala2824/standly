use axum::{
    extract::{Path, State},
    http::{HeaderMap, HeaderValue, StatusCode},
    routing::{get, post},
    Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Value};
use standly_domain::{
    AppError, AppMode, CallSource, DemoResetResponse, DemoScenario, DemoScenarioDetail, DemoStatus,
    SimulateCallRequest, SimulationResult, SimulationTraceStep,
};
use std::collections::HashMap;
use std::sync::OnceLock;

use crate::auth::rbac::{self, ApiAuthUser};
use crate::config::{random_hex_32, RunMode};
use crate::connectors::builtins::sign_hmac;
use crate::db::audit_log;
use crate::error::AppResult;
use crate::routes::webhooks;
use crate::seed::reset_and_seed;
use crate::state::AppState;

static SIM_SECRET: OnceLock<String> = OnceLock::new();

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

async fn deliver_signed(state: &AppState, secret: &str, payload: &Value) -> AppResult<String> {
    let body = serde_json::to_vec(payload)
        .map_err(|e| AppError::Internal(format!("failed serializing webhook payload: {e}")))?;
    let sig = sign_hmac(secret, &body);
    let mut headers = HeaderMap::new();
    headers.insert(
        "x-standly-signature",
        HeaderValue::from_str(&sig)
            .map_err(|e| AppError::Internal(format!("invalid signature header: {e}")))?,
    );
    webhooks::ingest_webhook_event(state, &headers, &body, Some(secret)).await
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

    let (lines, duration_seconds) = if let Some(ref sc_id) = body.scenario_id {
        let sc = load_scenarios(&state)
            .into_iter()
            .find(|s| s.id == *sc_id)
            .ok_or_else(|| AppError::NotFound("scenario not found".into()))?;
        let dur = body.duration_seconds.unwrap_or(sc.duration_seconds);
        (sc.transcript, dur)
    } else {
        (
            body.transcript.unwrap_or_default(),
            body.duration_seconds.unwrap_or(60.0),
        )
    };

    if lines.is_empty() {
        return Err(
            AppError::Unprocessable("give a scenario_id or transcript lines".into()).into(),
        );
    }

    let today = state.config.today_ist();
    let now_ist = state.config.now_ist();
    let mut trace: Vec<SimulationTraceStep> = Vec::with_capacity(4);

    // Step 1: Exercise call guards (consent, calling window, skip-today) & create dry-run call.
    let call = standly_storage::calls::initiate_dry_run_call(
        &state.pool,
        body.employee_id,
        &today,
        now_ist,
    )
    .await?;
    let exec_id = call.execution_id.clone();
    trace.push(SimulationTraceStep {
        step: "initiate".into(),
        status: None,
        result: None,
        detail: "Guards passed (consent, window, skip-today). Dry-run call created.".into(),
        call_id: Some(call.call_id),
        execution_id: Some(exec_id.clone()),
        source: Some(call.source),
    });

    let secret = state
        .config
        .bolna_webhook_secret
        .clone()
        .unwrap_or_else(|| SIM_SECRET.get_or_init(random_hex_32).clone());

    // Step 2: Signed non-terminal `call-disconnected` webhook.
    let r1 = deliver_signed(
        &state,
        &secret,
        &json!({ "id": exec_id, "status": "call-disconnected" }),
    )
    .await?;
    trace.push(SimulationTraceStep {
        step: "webhook".into(),
        status: Some("call-disconnected".into()),
        result: Some(r1),
        detail: "Signed webhook accepted; not terminal, so nothing is extracted yet.".into(),
        call_id: None,
        execution_id: None,
        source: None,
    });

    // Step 3: Signed terminal `completed` webhook with scripted transcript.
    let completed = json!({
        "id": exec_id,
        "status": "completed",
        "conversation_duration": duration_seconds,
        "transcript": format!("{}\n", lines.join("\n")),
        "extracted_data": {},
        "telephony_data": {
            "duration": duration_seconds,
            "call_type": "outbound",
            "provider": "simulated",
        },
        "context_details": {
            "recipient_data": { "timezone": "Asia/Kolkata" },
        },
    });
    let r2 = deliver_signed(&state, &secret, &completed).await?;
    trace.push(SimulationTraceStep {
        step: "webhook".into(),
        status: Some("completed".into()),
        result: Some(r2),
        detail:
            "Transcript stored (PII-redacted), structured update extracted, commitments matched."
                .into(),
        call_id: None,
        execution_id: None,
        source: None,
    });

    // Step 4: Duplicate redelivery of the exact same `completed` webhook.
    let r3 = deliver_signed(&state, &secret, &completed).await?;
    trace.push(SimulationTraceStep {
        step: "webhook".into(),
        status: Some("completed (redelivery)".into()),
        result: Some(r3),
        detail: "Same execution and status again: deduplicated, no second update.".into(),
        call_id: None,
        execution_id: None,
        source: None,
    });

    let update = standly_storage::calls::get_update_for_call(&state.pool, call.call_id).await?;
    let update_id = update.as_ref().map(|u| u.id);
    let status = if update.is_some() {
        "completed"
    } else {
        "no_response"
    }
    .to_string();

    let context_sent: HashMap<String, Value> = serde_json::to_value(&call.context)
        .ok()
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default();

    let cid_str = call.call_id.to_string();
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
            call_id: call.call_id,
            execution_id: exec_id,
            update_id,
            source: CallSource::Simulated,
            status,
            context_sent,
            trace,
            update,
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
