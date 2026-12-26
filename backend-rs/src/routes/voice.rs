use axum::{
    extract::State,
    routing::{get, post},
    Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Value};
use standly_domain::{AgentReply, SkillExecuteRequest, VoiceQueryRequest, VoiceStatusResponse};
use std::collections::{HashMap, HashSet};

use crate::auth::rbac::{self, ApiAuthUser};
use crate::db::audit_log;
use crate::error::AppResult;
use crate::routes::insights::compute_scoped_insights;
use crate::state::AppState;
use crate::voice::{fallback_providers_summary, redact_pii};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/voice/status", get(voice_status))
        .route("/api/voice/query", post(voice_query))
        .route("/api/voice/providers", get(voice_providers))
        .route("/api/voice/transcribe", post(voice_transcribe))
        .route("/api/voice/synthesize", post(voice_synthesize))
}

async fn voice_status(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
) -> Json<VoiceStatusResponse> {
    let resolved = crate::connectors::builtins::resolve_active_voice_provider(&state).await;
    Json(VoiceStatusResponse {
        provider: resolved.provider_name,
        mode: resolved.mode.into(),
        app_mode: state.config.mode.as_str().into(),
        configured: resolved.configured,
        config_source: Some(resolved.config_source.into()),
        base_url: resolved.base_url,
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
    let mut cited_update_ids: HashSet<i64> = HashSet::new();
    for ins in &insights {
        for ev in &ins.evidence {
            cited_update_ids.insert(ev.update_id);
        }
    }
    for c in &commits {
        if let Some(uid) = c.source_update_id {
            cited_update_ids.insert(uid);
        }
    }
    let updates = standly_storage::updates::list_scoped_updates_for_voice(
        &state.pool,
        &dir.allowed_backend_ids,
        &day,
        &cited_update_ids,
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
                context: None,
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

async fn voice_providers(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
) -> AppResult<Json<Value>> {
    user.require_permission("voice:use")?;
    let mut summary = match state.ai.voice_providers().await {
        Ok(v) => v,
        Err(err) => {
            super::log_ai_fallback("voice_providers", &err);
            fallback_providers_summary()
        }
    };
    let resolved = crate::connectors::builtins::resolve_active_voice_provider(&state).await;
    if let Some(obj) = summary.as_object_mut() {
        obj.insert(
            "telephony".into(),
            json!({
                "provider": resolved.provider_name,
                "mode": resolved.mode,
                "configured": resolved.configured,
                "config_source": resolved.config_source,
                "calling_window": state.config.calling_window,
            }),
        );
    }
    Ok(Json(summary))
}

#[derive(Debug, Deserialize)]
struct VoiceTranscribeIn {
    audio_base64: Option<String>,
    #[serde(default = "default_mime")]
    mime_type: String,
    #[serde(default = "default_lang")]
    language: String,
    fallback_text: Option<String>,
}

fn default_mime() -> String {
    "audio/webm".to_string()
}

fn default_lang() -> String {
    "en".to_string()
}

async fn voice_transcribe(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Json(body): Json<VoiceTranscribeIn>,
) -> AppResult<Json<Value>> {
    user.require_permission("voice:use")?;
    let safe_fallback = body.fallback_text.as_deref().map(redact_pii);
    let payload = json!({
        "audio_base64": body.audio_base64,
        "mime_type": body.mime_type,
        "language": body.language,
        "fallback_text": safe_fallback,
    });
    let res = match state.ai.voice_transcribe(payload).await {
        Ok(v) => v,
        Err(err) => {
            super::log_ai_fallback("voice_transcribe", &err);
            json!({
                "provider": "browser-local",
                "mode": "browser_fallback",
                "transcript": safe_fallback.unwrap_or_default(),
                "redacted": true,
                "fallback_required": true,
                "message": "AI voice service unavailable; using browser speech recognition or text input.",
            })
        }
    };
    audit_log(
        &state.pool,
        &user.name,
        "voice_transcribe",
        "voice",
        None,
        None,
    )
    .await;
    Ok(Json(res))
}

#[derive(Debug, Deserialize)]
struct VoiceSynthesizeIn {
    text: String,
    #[serde(default = "default_voice")]
    voice: String,
    #[serde(default = "default_speed")]
    speed: f32,
}

fn default_voice() -> String {
    "alloy".to_string()
}

fn default_speed() -> f32 {
    1.0
}

async fn voice_synthesize(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Json(body): Json<VoiceSynthesizeIn>,
) -> AppResult<Json<Value>> {
    user.require_permission("voice:use")?;
    let safe_text = redact_pii(&body.text);
    let payload = json!({
        "text": safe_text,
        "voice": body.voice,
        "speed": body.speed.clamp(0.5, 2.0),
        "format": "mp3",
    });
    let res = match state.ai.voice_synthesize(payload).await {
        Ok(v) => v,
        Err(err) => {
            super::log_ai_fallback("voice_synthesize", &err);
            json!({
                "provider": "browser-local",
                "mode": "browser_fallback",
                "text": safe_text,
                "audio_base64": null,
                "mime_type": null,
                "fallback_required": true,
                "message": "AI TTS service unavailable; speaking via browser SpeechSynthesis.",
            })
        }
    };
    audit_log(
        &state.pool,
        &user.name,
        "voice_synthesize",
        "voice",
        None,
        None,
    )
    .await;
    Ok(Json(res))
}
