use axum::{
    extract::State,
    routing::{get, post},
    Json, Router,
};
use serde_json::Value;
use standly_domain::{AgentReply, SkillExecuteRequest, VoiceQueryRequest, VoiceStatusResponse};
use std::collections::HashMap;

use crate::auth::rbac::{self, ApiAuthUser};
use crate::error::AppResult;
use crate::routes::insights::compute_scoped_insights;
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/voice/status", get(voice_status))
        .route("/api/voice/query", post(voice_query))
}

async fn voice_status(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
) -> Json<VoiceStatusResponse> {
    let configured = state.config.bolna_api_key.is_some() && state.config.bolna_agent_id.is_some();
    let mode = if state.config.bolna_live() && configured {
        "live"
    } else if state.config.is_demo() {
        "simulated"
    } else {
        "dry_run"
    };
    Json(VoiceStatusResponse {
        provider: "bolna".into(),
        mode: mode.into(),
        app_mode: state.config.mode.as_str().into(),
        configured,
        base_url: state.config.bolna_base_url.clone(),
        calling_window_default: state.config.calling_window.clone(),
        can_initiate_calls: user.has_permission("calls:initiate"),
        can_use_voice: user.has_permission("voice:use"),
    })
}

async fn voice_query(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Json(body): Json<VoiceQueryRequest>,
) -> AppResult<Json<AgentReply>> {
    user.require_permission("voice:use")?;
    let day = body.date.unwrap_or_else(|| state.config.today_ist());
    let dir = rbac::build_directory(&state.pool, &user).await?;
    let insights =
        compute_scoped_insights(&state, &day, &dir.allowed_names, &dir.allowed_backend_ids).await?;
    let commits = standly_storage::commitments::fetch_commitments(
        &state.pool,
        &day,
        &dir.allowed_backend_ids,
        None,
        false,
    )
    .await?;
    let updates = standly_storage::updates::list_scoped_updates_for_voice(
        &state.pool,
        &dir.allowed_backend_ids,
    )
    .await?;

    let mut input = HashMap::new();
    input.insert("question".into(), Value::String(body.question.clone()));
    input.insert("date".into(), Value::String(day.clone()));
    input.insert("updates".into(), Value::Array(updates));
    input.insert(
        "insights".into(),
        serde_json::to_value(&insights).unwrap_or(Value::Array(vec![])),
    );
    input.insert(
        "commitments".into(),
        serde_json::to_value(&commits).unwrap_or(Value::Array(vec![])),
    );

    match state
        .ai
        .execute_skill(
            "ask-standly",
            &SkillExecuteRequest {
                input,
                config: None,
            },
        )
        .await
    {
        Ok(res) => {
            if let Ok(reply) = serde_json::from_value::<AgentReply>(Value::Object(
                res.output.into_iter().collect(),
            )) {
                return Ok(Json(reply));
            }
        }
        Err(err) => {
            tracing::warn!(
                route = "/api/voice/query",
                skill = "ask-standly",
                date = %day,
                error = %err,
                "ai-service skill execution failed; returning fallback voice query response"
            );
        }
    }

    Ok(Json(AgentReply {
        question: body.question,
        lead: "AI service unavailable".into(),
        spoken: "The Standly AI service is currently unreachable; no answer was guessed.".into(),
        items: vec![],
        sources: vec![],
        matched_insight_id: None,
        grounded: Some(false),
        intent: Some("none".into()),
        handled_by: Some("rust-fallback".into()),
        date: Some(day),
    }))
}
