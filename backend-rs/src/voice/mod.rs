use regex::Regex;
use serde_json::{json, Value};
use std::sync::OnceLock;

use crate::config::Config;

static EMAIL_RE: OnceLock<Regex> = OnceLock::new();
static PHONE_RE: OnceLock<Regex> = OnceLock::new();
static LONG_DIGITS_RE: OnceLock<Regex> = OnceLock::new();

/// Redact PII (emails, phone numbers, long numeric IDs) from voice transcripts and prompts.
pub fn redact_pii(text: &str) -> String {
    let email_re = EMAIL_RE
        .get_or_init(|| Regex::new(r"[\w.+-]+@[\w-]+\.[\w.-]+").expect("valid email regex"));
    let phone_re =
        PHONE_RE.get_or_init(|| Regex::new(r"\+?\d[\d\s().-]{7,}\d").expect("valid phone regex"));
    let digits_re =
        LONG_DIGITS_RE.get_or_init(|| Regex::new(r"\b\d{9,}\b").expect("valid digits regex"));

    let s = email_re.replace_all(text, "[email]");
    let s = phone_re.replace_all(&s, "[phone]");
    digits_re.replace_all(&s, "[number]").into_owned()
}

/// Build fallback voice provider metadata when `ai-service` is unreachable.
pub fn fallback_providers_summary(config: &Config) -> Value {
    let bolna_configured = config.bolna_api_key.is_some() && config.bolna_agent_id.is_some();
    let telephony_mode = if config.bolna_live() && bolna_configured {
        "live"
    } else if config.is_demo() {
        "simulated"
    } else {
        "dry_run"
    };

    json!({
        "active_provider": "browser-local",
        "active_mode": "browser_fallback",
        "server_stt_available": false,
        "server_tts_available": false,
        "pii_redaction_enabled": true,
        "telephony": {
            "provider": "bolna",
            "mode": telephony_mode,
            "configured": bolna_configured,
            "calling_window": config.calling_window,
        },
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
