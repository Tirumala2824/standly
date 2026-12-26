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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encrypt_decrypt_round_trip() {
        let master = "unit-test-master-key-for-crypto";
        let mut secrets = HashMap::new();
        secrets.insert(
            "webhook_url".into(),
            "https://hooks.example.test/abc".into(),
        );
        secrets.insert("signing_key".into(), "demo-val-123".into());

        let ciphertext = encrypt_secrets(master, &secrets).expect("encryption succeeds");
        assert!(!ciphertext.is_empty());
        assert!(!ciphertext.contains("demo-val-123"));

        let decrypted = decrypt_secrets(master, &ciphertext).expect("decryption succeeds");
        assert_eq!(decrypted, secrets);
    }

    #[test]
    fn empty_secrets_round_trip() {
        let master = "unit-test-master-key-for-crypto";
        let empty = HashMap::new();
        let encoded = encrypt_secrets(master, &empty).expect("empty encryption succeeds");
        assert!(encoded.is_empty());
        let decoded = decrypt_secrets(master, &encoded).expect("empty decryption succeeds");
        assert!(decoded.is_empty());
        let decoded_ws = decrypt_secrets(master, "   ").expect("whitespace decryption succeeds");
        assert!(decoded_ws.is_empty());
    }

    #[test]
    fn decrypt_fails_on_key_mismatch_and_corrupt_ciphertext() {
        let mut secrets = HashMap::new();
        secrets.insert("k".into(), "v".into());
        let ciphertext = encrypt_secrets("master-key-a", &secrets).unwrap();

        assert!(
            decrypt_secrets("master-key-b", &ciphertext).is_err(),
            "wrong key must fail decryption"
        );
        assert!(
            decrypt_secrets("master-key-a", "not-valid-base64!!!").is_err(),
            "invalid base64 must fail decryption"
        );
        assert!(
            decrypt_secrets("master-key-a", &B64.encode(b"short")).is_err(),
            "truncated ciphertext must fail decryption"
        );
    }

    #[test]
    fn mask_and_resolve_secret_values() {
        let mut secrets = HashMap::new();
        secrets.insert("literal".into(), "my-val".into());
        secrets.insert("env_ref".into(), "env:STANDLY_UNIT_TEST_SECRET_VAR".into());
        secrets.insert("blank".into(), String::new());

        let masked = mask_secrets(&secrets);
        assert_eq!(
            masked.get("literal").map(String::as_str),
            Some(MASKED_SECRET)
        );
        assert_eq!(
            masked.get("env_ref").map(String::as_str),
            Some("env:STANDLY_UNIT_TEST_SECRET_VAR")
        );
        assert_eq!(masked.get("blank").map(String::as_str), Some(""));

        assert_eq!(
            resolve_secret_value("  plain-val  ").as_deref(),
            Some("plain-val")
        );
        assert_eq!(resolve_secret_value("   "), None);
        std::env::set_var("STANDLY_UNIT_TEST_SECRET_VAR", "from-env");
        assert_eq!(
            resolve_secret_value("env:STANDLY_UNIT_TEST_SECRET_VAR").as_deref(),
            Some("from-env")
        );
        std::env::remove_var("STANDLY_UNIT_TEST_SECRET_VAR");
        assert_eq!(
            resolve_secret_value("env:STANDLY_UNIT_TEST_SECRET_VAR"),
            None
        );
    }
}
