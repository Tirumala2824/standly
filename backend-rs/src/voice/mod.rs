use serde_json::{json, Value};

pub use standly_storage::seed::redact_pii;

/// Build fallback voice provider metadata when `ai-service` is unreachable.
pub fn fallback_providers_summary() -> Value {
    json!({
        "active_provider": "browser-local",
        "active_mode": "browser_fallback",
        "server_stt_available": false,
        "server_tts_available": false,
        "pii_redaction_enabled": true,
        "providers": [
            {
                "id": "browser-local",
                "name": "Browser Web Speech (Local Fallback)",
                "stt_supported": true,
                "tts_supported": true,
                "configured": true,
                "mode": "browser_fallback",
                "description": "Browser-native Web Speech Recognition and SpeechSynthesis with zero external keys.",
            }
        ],
    })
}
