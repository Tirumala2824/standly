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

/// One-time migration helper that re-encrypts any connector rows currently encrypted with
/// `legacy_secret` (e.g., an old `STANDLY_SESSION_SECRET`) under `primary_secret`
/// (`STANDLY_CONNECTOR_ENCRYPTION_KEY`). Leaves rows already encrypted under `primary_secret`
/// or rows that fail decryption with both keys untouched. Never logs secret values.
pub async fn migrate_legacy_connector_secrets(
    pool: &sqlx::SqlitePool,
    primary_secret: &str,
    legacy_secret: &str,
) -> Result<usize, String> {
    use sqlx::Row;

    if legacy_secret.is_empty() || legacy_secret == primary_secret {
        return Ok(0);
    }

    let rows = sqlx::query(
        "SELECT id, secrets_encrypted FROM connectors WHERE secrets_encrypted IS NOT NULL AND TRIM(secrets_encrypted) != ''",
    )
    .fetch_all(pool)
    .await
    .map_err(|e| e.to_string())?;

    let mut migrated = 0usize;
    for row in rows {
        let id: String = row.get("id");
        let enc_s: String = row.get("secrets_encrypted");
        match decrypt_secrets_with_fallback(primary_secret, Some(legacy_secret), &enc_s) {
            Ok((secrets, true)) => {
                let re_encrypted = encrypt_secrets(primary_secret, &secrets)?;
                sqlx::query(
                    "UPDATE connectors SET secrets_encrypted = ?, updated_at = datetime('now') WHERE id = ?",
                )
                .bind(re_encrypted)
                .bind(&id)
                .execute(pool)
                .await
                .map_err(|e| e.to_string())?;
                migrated += 1;
            }
            Ok((_, false)) => {}
            Err(err) => {
                tracing::warn!(
                    connector_id = %id,
                    error = %err,
                    "skipping connector during legacy key migration: unable to decrypt with primary or legacy key"
                );
            }
        }
    }

    Ok(migrated)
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
