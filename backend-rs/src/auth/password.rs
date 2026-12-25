use argon2::{
    password_hash::{rand_core::OsRng, PasswordHash, PasswordHasher, PasswordVerifier, SaltString},
    Argon2,
};
use scrypt::{scrypt, Params};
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
        // Python hashlib.scrypt(..., n=16384, r=8, p=1, dklen=32) => log_n = 14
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
