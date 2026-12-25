use base64::{engine::general_purpose::STANDARD as B64, Engine};
use chacha20poly1305::{
    aead::{Aead, KeyInit},
    ChaCha20Poly1305, Nonce,
};
use rand::RngCore;
use sha2::{Digest, Sha256};
use std::collections::HashMap;

pub const MASKED_SECRET: &str = "••••••••";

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

/// Resolve `env:VAR_NAME` references at runtime while keeping literal values intact.
pub fn resolve_secret_value(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(var_name) = trimmed.strip_prefix("env:") {
        std::env::var(var_name.trim())
            .ok()
            .filter(|v| !v.is_empty())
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
