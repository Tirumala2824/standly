use base64::{engine::general_purpose::STANDARD as B64, Engine};
use chacha20poly1305::{
    aead::{Aead, KeyInit},
    ChaCha20Poly1305, Nonce,
};
use rand::RngCore;
use sha2::{Digest, Sha256};
use std::collections::HashMap;

pub const MASKED_SECRET: &str = "••••••••";

/// Explicit allowlist of environment variable names that connectors may reference via `env:VAR`.
pub const ALLOWED_CONNECTOR_ENV_VARS: &[&str] = &[
    "BOLNA_API_KEY",
    "BOLNA_WEBHOOK_SECRET",
    "SLACK_WEBHOOK_URL",
    "SLACK_BOT_TOKEN",
    "GITHUB_TOKEN",
    "ISSUE_TRACKER_TOKEN",
    "LINEAR_API_KEY",
    "JIRA_API_TOKEN",
    "OUTBOUND_WEBHOOK_SECRET",
];

pub fn is_allowed_connector_env_var(var_name: &str) -> bool {
    ALLOWED_CONNECTOR_ENV_VARS.contains(&var_name)
}

/// Validate a single secret value. Rejects any `env:` reference not in `ALLOWED_CONNECTOR_ENV_VARS`.
/// Never reads or echoes environment variable values.
pub fn validate_secret_reference(raw: &str) -> Result<(), String> {
    let trimmed = raw.trim();
    if let Some(var_name) = trimmed.strip_prefix("env:") {
        let var = var_name.trim();
        if var.is_empty() || !is_allowed_connector_env_var(var) {
            return Err(format!(
                "Environment variable reference 'env:{var}' is not permitted for connector secrets"
            ));
        }
    }
    Ok(())
}

/// Validate all secret values in a connector secrets map.
pub fn validate_secret_map(secrets: &HashMap<String, String>) -> Result<(), String> {
    for raw in secrets.values() {
        validate_secret_reference(raw)?;
    }
    Ok(())
}

fn derive_key(master_secret: &str) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(b"standly-connector-secrets-v1:");
    hasher.update(master_secret.as_bytes());
    hasher.finalize().into()
}

pub fn encrypt_secrets(
    master_secret: &str,
    secrets: &HashMap<String, String>,
) -> Result<String, String> {
    if secrets.is_empty() {
        return Ok(String::new());
    }
    let key = derive_key(master_secret);
    let cipher = ChaCha20Poly1305::new((&key).into());
    let mut nonce_bytes = [0u8; 12];
    rand::thread_rng().fill_bytes(&mut nonce_bytes);
    let nonce = Nonce::from_slice(&nonce_bytes);
    let plaintext = serde_json::to_vec(secrets).map_err(|e| e.to_string())?;
    let ciphertext = cipher
        .encrypt(nonce, plaintext.as_ref())
        .map_err(|e| e.to_string())?;
    let mut combined = Vec::with_capacity(12 + ciphertext.len());
    combined.extend_from_slice(&nonce_bytes);
    combined.extend_from_slice(&ciphertext);
    Ok(B64.encode(combined))
}

pub fn decrypt_secrets(
    master_secret: &str,
    encoded: &str,
) -> Result<HashMap<String, String>, String> {
    if encoded.trim().is_empty() {
        return Ok(HashMap::new());
    }
    let combined = B64.decode(encoded.trim()).map_err(|e| e.to_string())?;
    if combined.len() < 13 {
        return Err("corrupted ciphertext".into());
    }
    let key = derive_key(master_secret);
    let cipher = ChaCha20Poly1305::new((&key).into());
    let nonce = Nonce::from_slice(&combined[..12]);
    let plaintext = cipher
        .decrypt(nonce, &combined[12..])
        .map_err(|e| e.to_string())?;
    serde_json::from_slice(&plaintext).map_err(|e| e.to_string())
}

/// Decrypt connector secrets with the dedicated primary key, falling back once to a legacy key
/// (e.g., `STANDLY_SESSION_SECRET`) for pre-migration rows. Returns `(secrets, used_fallback)`.
pub fn decrypt_secrets_with_fallback(
    primary_secret: &str,
    fallback_secret: Option<&str>,
    encoded: &str,
) -> Result<(HashMap<String, String>, bool), String> {
    if encoded.trim().is_empty() {
        return Ok((HashMap::new(), false));
    }
    match decrypt_secrets(primary_secret, encoded) {
        Ok(secrets) => Ok((secrets, false)),
        Err(primary_err) => {
            if let Some(fb) = fallback_secret {
                if !fb.is_empty() && fb != primary_secret {
                    if let Ok(secrets) = decrypt_secrets(fb, encoded) {
                        return Ok((secrets, true));
                    }
                }
            }
            Err(primary_err)
        }
    }
}

/// Resolve allowlisted `env:VAR_NAME` references at runtime while keeping literal values intact.
/// Unlisted `env:` references are rejected and never read from the process environment.
pub fn resolve_secret_value(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(var_name) = trimmed.strip_prefix("env:") {
        let var = var_name.trim();
        if !is_allowed_connector_env_var(var) {
            return None;
        }
        std::env::var(var).ok().filter(|v| !v.is_empty())
    } else {
        Some(trimmed.to_string())
    }
}

/// Produce a safe view of secret keys for API responses (never returns plaintext secrets).
pub fn mask_secrets(secrets: &HashMap<String, String>) -> HashMap<String, String> {
    secrets
        .iter()
        .map(|(k, v)| {
            let masked = if v.trim().starts_with("env:") {
                v.trim().to_string()
            } else if v.is_empty() {
                String::new()
            } else {
                MASKED_SECRET.to_string()
            };
            (k.clone(), masked)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allowlist_accepts_documented_connector_vars_and_rejects_server_secrets() {
        for allowed in [
            "BOLNA_API_KEY",
            "BOLNA_WEBHOOK_SECRET",
            "SLACK_WEBHOOK_URL",
            "SLACK_BOT_TOKEN",
            "GITHUB_TOKEN",
            "ISSUE_TRACKER_TOKEN",
            "LINEAR_API_KEY",
            "JIRA_API_TOKEN",
            "OUTBOUND_WEBHOOK_SECRET",
        ] {
            assert!(
                is_allowed_connector_env_var(allowed),
                "expected {allowed} to be allowlisted"
            );
            assert!(validate_secret_reference(&format!("env:{allowed}")).is_ok());
            assert!(validate_secret_reference(&format!("  env: {allowed}  ")).is_ok());
        }

        for disallowed in [
            "",
            "STANDLY_SESSION_SECRET",
            "STANDLY_INTERNAL_TOKEN",
            "STANDLY_CONNECTOR_ENCRYPTION_KEY",
            "STANDLY_TEST_MARKER",
            "PATH",
        ] {
            assert!(
                !is_allowed_connector_env_var(disallowed),
                "expected {disallowed} to be rejected"
            );
        }

        for bad_ref in [
            "env:",
            " env:    ",
            "env:STANDLY_SESSION_SECRET",
            "env:STANDLY_INTERNAL_TOKEN",
            "env:STANDLY_CONNECTOR_ENCRYPTION_KEY",
            "env:STANDLY_TEST_MARKER",
            "  env: STANDLY_TEST_MARKER  ",
        ] {
            assert!(
                validate_secret_reference(bad_ref).is_err(),
                "expected validate_secret_reference({bad_ref:?}) to fail"
            );
        }

        // Literal values remain valid.
        assert!(validate_secret_reference("literal-val").is_ok());
        assert!(validate_secret_reference("mock://ok").is_ok());

        let mut bad_map = HashMap::new();
        bad_map.insert("a".into(), "env:OUTBOUND_WEBHOOK_SECRET".into());
        bad_map.insert("b".into(), "env:STANDLY_TEST_MARKER".into());
        assert!(validate_secret_map(&bad_map).is_err());

        let mut ok_map = HashMap::new();
        ok_map.insert("a".into(), "env:OUTBOUND_WEBHOOK_SECRET".into());
        ok_map.insert("b".into(), "literal-val".into());
        assert!(validate_secret_map(&ok_map).is_ok());
    }

    #[test]
    fn resolve_secret_value_enforces_allowlist_and_resolves_literals() {
        std::env::set_var("OUTBOUND_WEBHOOK_SECRET", "allowed-wh-val");
        std::env::set_var("STANDLY_TEST_MARKER", "marker-val");
        std::env::set_var("STANDLY_CONNECTOR_ENCRYPTION_KEY", "enc-key-val");

        assert_eq!(
            resolve_secret_value("env:OUTBOUND_WEBHOOK_SECRET"),
            Some("allowed-wh-val".into())
        );
        assert_eq!(
            resolve_secret_value("  env: OUTBOUND_WEBHOOK_SECRET  "),
            Some("allowed-wh-val".into())
        );
        assert_eq!(
            resolve_secret_value("  literal-val  "),
            Some("literal-val".into())
        );

        assert_eq!(resolve_secret_value(""), None);
        assert_eq!(resolve_secret_value("   "), None);
        assert_eq!(resolve_secret_value("env:"), None);
        assert_eq!(resolve_secret_value(" env:    "), None);
        assert_eq!(resolve_secret_value("env:STANDLY_TEST_MARKER"), None);
        assert_eq!(
            resolve_secret_value("env:STANDLY_CONNECTOR_ENCRYPTION_KEY"),
            None
        );
        assert_eq!(resolve_secret_value("env:STANDLY_SESSION_SECRET"), None);
        assert_eq!(resolve_secret_value("env:STANDLY_INTERNAL_TOKEN"), None);

        std::env::remove_var("OUTBOUND_WEBHOOK_SECRET");
        std::env::remove_var("STANDLY_TEST_MARKER");
        std::env::remove_var("STANDLY_CONNECTOR_ENCRYPTION_KEY");
    }
}
