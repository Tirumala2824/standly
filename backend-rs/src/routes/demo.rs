use axum::{
    extract::{Path, State},
    http::{HeaderMap, HeaderValue, StatusCode},
    routing::{get, post},
    Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::Row;
use std::sync::OnceLock;

use crate::auth::rbac::{self, AuthUser};
use crate::config::random_hex_32;
use crate::connectors::builtins::sign_hmac;
use crate::db::audit_log;
use crate::error::{AppError, AppResult};
use crate::routes::{calls, webhooks};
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
    duration_seconds: Option<i64>,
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

    let (lines, duration_seconds) = if let Some(ref sc_id) = body.scenario_id {
        let sc = load_scenarios(&state)
            .into_iter()
            .find(|s| s.get("id").and_then(|v| v.as_str()) == Some(sc_id.as_str()))
            .ok_or_else(|| AppError::NotFound("scenario not found".into()))?;
        let sc_lines = sc
            .get("transcript")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(|s| s.to_string()))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let sc_dur = body
            .duration_seconds
            .or_else(|| sc.get("duration_seconds").and_then(|v| v.as_i64()))
            .unwrap_or(60);
        (sc_lines, sc_dur)
    } else {
        (
            body.transcript.unwrap_or_default(),
            body.duration_seconds.unwrap_or(60),
        )
    };

    if lines.is_empty() {
        return Err(AppError::Unprocessable(
            "give a scenario_id or transcript lines".into(),
        ));
    }

    let mut trace: Vec<Value> = Vec::with_capacity(4);

    // Step 1: Exercise call guards (consent, calling window, skip-today) & create dry-run call.
    let call = calls::initiate_dry_run_call(&state, body.employee_id).await?;
    let exec_id = call.execution_id.clone();
    trace.push(json!({
        "step": "initiate",
        "detail": "Guards passed (consent, window, skip-today). Dry-run call created.",
        "call_id": call.call_id,
        "execution_id": exec_id,
        "source": call.source,
    }));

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
    trace.push(json!({
        "step": "webhook",
        "status": "call-disconnected",
        "result": r1,
        "detail": "Signed webhook accepted; not terminal, so nothing is extracted yet.",
    }));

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
    trace.push(json!({
        "step": "webhook",
        "status": "completed",
        "result": r2,
        "detail": "Transcript stored (PII-redacted), structured update extracted, commitments matched.",
    }));

    // Step 4: Duplicate redelivery of the exact same `completed` webhook.
    let r3 = deliver_signed(&state, &secret, &completed).await?;
    trace.push(json!({
        "step": "webhook",
        "status": "completed (redelivery)",
        "result": r3,
        "detail": "Same execution and status again: deduplicated, no second update.",
    }));

    let update_row = sqlx::query("SELECT * FROM updates WHERE call_id = ? LIMIT 1")
        .bind(call.call_id)
        .fetch_optional(&state.pool)
        .await?;
    let extracted = update_row.map(|u| {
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
            "created_at": u.get::<String, _>("created_at"),
        })
    });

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
        Json(json!({
            "call_id": call.call_id,
            "execution_id": exec_id,
            "source": "simulated",
            "context_sent": call.context,
            "trace": trace,
            "update": extracted,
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
