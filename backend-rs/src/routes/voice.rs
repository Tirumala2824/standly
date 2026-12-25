use axum::{
    extract::State,
    routing::{get, post},
    Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::auth::rbac::AuthUser;
use crate::db::audit_log;
use crate::error::AppResult;
use crate::state::AppState;
use crate::voice::{fallback_providers_summary, redact_pii};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/voice/providers", get(voice_providers))
        .route("/api/voice/transcribe", post(voice_transcribe))
        .route("/api/voice/synthesize", post(voice_synthesize))
}

async fn voice_providers(State(state): State<AppState>, user: AuthUser) -> AppResult<Json<Value>> {
    user.require_permission("voice:use")?;
    let mut summary = match state.ai.voice_providers().await {
        Ok(v) => v,
        Err(_) => fallback_providers_summary(&state.config),
    };
    let bolna_configured =
        state.config.bolna_api_key.is_some() && state.config.bolna_agent_id.is_some();
    let telephony_mode = if state.config.bolna_live() && bolna_configured {
        "live"
    } else if state.config.is_demo() {
        "simulated"
    } else {
        "dry_run"
    };
    if let Some(obj) = summary.as_object_mut() {
        obj.insert(
            "telephony".into(),
            json!({
                "provider": "bolna",
                "mode": telephony_mode,
                "configured": bolna_configured,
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
    user: AuthUser,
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
        Err(_) => json!({
            "provider": "browser-local",
            "mode": "browser_fallback",
            "transcript": safe_fallback.unwrap_or_default(),
            "redacted": true,
            "fallback_required": true,
            "message": "AI voice service unavailable; using browser speech recognition or text input.",
        }),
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
    user: AuthUser,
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
        Err(_) => json!({
            "provider": "browser-local",
            "mode": "browser_fallback",
            "text": safe_text,
            "audio_base64": null,
            "mime_type": null,
            "fallback_required": true,
            "message": "AI TTS service unavailable; speaking via browser SpeechSynthesis.",
        }),
    };
    Ok(Json(res))
}
