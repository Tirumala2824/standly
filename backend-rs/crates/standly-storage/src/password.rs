use argon2::{
    password_hash::{rand_core::OsRng, PasswordHash, PasswordHasher, PasswordVerifier, SaltString},
    Argon2,
};
use scrypt::{scrypt, Params};
use standly_domain::{AppError, AppResult};
use subtle::ConstantTimeEq;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VerifyOutcome {
    Valid,
    ValidNeedsRehash,
    Invalid,
}

/// Hash a passcode using Argon2id with a random salt.
pub fn hash_passcode(passcode: &str) -> Result<String, String> {
    let salt = SaltString::generate(&mut OsRng);
    Argon2::default()
        .hash_password(passcode.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| e.to_string())
}

/// Hash a passcode using Argon2id on a Tokio blocking worker thread.
pub async fn hash_passcode_async(passcode: impl Into<String>) -> AppResult<String> {
    let passcode = passcode.into();
    tokio::task::spawn_blocking(move || hash_passcode(&passcode))
        .await
        .map_err(|e| AppError::Internal(format!("password hashing task failed: {e}")))?
        .map_err(|e| AppError::Internal(format!("password hash failed: {e}")))
}

/// Verify a passcode against either an Argon2id PHC string or a legacy Python `salt:hex` scrypt hash.
pub fn verify_passcode(passcode: &str, stored: &str) -> VerifyOutcome {
    if stored.starts_with("$argon2") {
        let parsed = match PasswordHash::new(stored) {
            Ok(p) => p,
            Err(_) => return VerifyOutcome::Invalid,
        };
        if Argon2::default()
            .verify_password(passcode.as_bytes(), &parsed)
            .is_ok()
        {
            VerifyOutcome::Valid
        } else {
            VerifyOutcome::Invalid
        }
    } else if let Some((salt, expected_hex)) = stored.split_once(':') {
        if salt.is_empty() || expected_hex.is_empty() {
            return VerifyOutcome::Invalid;
        }
        let expected_bytes = match hex::decode(expected_hex) {
            Ok(b) if b.len() == 32 => b,
            _ => return VerifyOutcome::Invalid,
        };
        let params = match Params::new(14, 8, 1, 32) {
            Ok(p) => p,
            Err(_) => return VerifyOutcome::Invalid,
        };
        let mut derived = [0u8; 32];
        if scrypt(passcode.as_bytes(), salt.as_bytes(), &params, &mut derived).is_err() {
            return VerifyOutcome::Invalid;
        }
        if derived.ct_eq(&expected_bytes).into() {
            VerifyOutcome::ValidNeedsRehash
        } else {
            VerifyOutcome::Invalid
        }
    } else {
        VerifyOutcome::Invalid
    }
}

/// Verify a passcode on a Tokio blocking worker thread.
pub async fn verify_passcode_async(
    passcode: impl Into<String>,
    stored: impl Into<String>,
) -> AppResult<VerifyOutcome> {
    let passcode = passcode.into();
    let stored = stored.into();
    tokio::task::spawn_blocking(move || verify_passcode(&passcode, &stored))
        .await
        .map_err(|e| AppError::Internal(format!("password verification task failed: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };
    use std::time::Duration;

    #[tokio::test]
    async fn test_async_hash_and_verify_argon2id_and_legacy_scrypt() {
        let hashed = hash_passcode_async("StandlyAsync99!").await.unwrap();
        assert!(hashed.starts_with("$argon2id$"));
        assert_eq!(
            verify_passcode_async("StandlyAsync99!", &hashed)
                .await
                .unwrap(),
            VerifyOutcome::Valid
        );
        assert_eq!(
            verify_passcode_async("wrong-pass", &hashed).await.unwrap(),
            VerifyOutcome::Invalid
        );

        let salt = "0123456789abcdef0123456789abcdef";
        let params = Params::new(14, 8, 1, 32).unwrap();
        let mut derived = [0u8; 32];
        scrypt(b"legacy-async-pass", salt.as_bytes(), &params, &mut derived).unwrap();
        let legacy_hash = format!("{salt}:{}", hex::encode(derived));

        assert_eq!(
            verify_passcode_async("legacy-async-pass", &legacy_hash)
                .await
                .unwrap(),
            VerifyOutcome::ValidNeedsRehash
        );
        assert_eq!(
            verify_passcode_async("wrong-legacy", &legacy_hash)
                .await
                .unwrap(),
            VerifyOutcome::Invalid
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 1)]
    async fn test_async_password_helpers_do_not_stall_single_tokio_worker() {
        let hash_done = Arc::new(AtomicUsize::new(0));
        let ticks_while_hashing = Arc::new(AtomicUsize::new(0));

        let hash_tasks: Vec<_> = (0..4)
            .map(|i| {
                let hash_done = Arc::clone(&hash_done);
                tokio::spawn(async move {
                    let h = hash_passcode_async(format!("passcode-{i}")).await.unwrap();
                    let outcome = verify_passcode_async(format!("passcode-{i}"), h)
                        .await
                        .unwrap();
                    assert_eq!(outcome, VerifyOutcome::Valid);
                    hash_done.fetch_add(1, Ordering::SeqCst);
                })
            })
            .collect();

        let probe_done = Arc::clone(&hash_done);
        let probe_ticks = Arc::clone(&ticks_while_hashing);
        let probe = tokio::spawn(async move {
            while probe_done.load(Ordering::SeqCst) < 4 {
                tokio::time::sleep(Duration::from_millis(5)).await;
                probe_ticks.fetch_add(1, Ordering::SeqCst);
            }
        });

        for task in hash_tasks {
            task.await.unwrap();
        }
        probe.await.unwrap();

        assert!(
            ticks_while_hashing.load(Ordering::SeqCst) > 0,
            "lightweight async task must make progress on a 1-worker Tokio runtime while password hashing runs"
        );
    }
}
