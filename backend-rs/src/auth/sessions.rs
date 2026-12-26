use axum::http::HeaderMap;

pub use standly_storage::sessions::{
    authenticate_token, create_session, get_active_csrf_token, hash_token, list_active_sessions,
    revoke_all_for_account, revoke_by_token, revoke_session, CreatedSession,
};

pub const SESSION_COOKIE: &str = "standly_session";
pub const CSRF_COOKIE: &str = "standly_csrf";

pub fn extract_cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    let raw = headers.get(axum::http::header::COOKIE)?.to_str().ok()?;
    for part in raw.split(';') {
        let trimmed = part.trim();
        if let Some((k, v)) = trimmed.split_once('=') {
            if k.trim() == name {
                return Some(v.trim().to_string());
            }
        }
    }
    None
}

pub fn extract_bearer_token(headers: &HeaderMap) -> Option<String> {
    let raw = headers
        .get(axum::http::header::AUTHORIZATION)?
        .to_str()
        .ok()?;
    let lower = raw.to_lowercase();
    if lower.starts_with("bearer ") {
        Some(raw[7..].trim().to_string())
    } else {
        None
    }
}

pub fn build_session_cookie(token: &str, max_age: i64, secure: bool) -> String {
    let mut c =
        format!("{SESSION_COOKIE}={token}; HttpOnly; SameSite=Lax; Path=/; Max-Age={max_age}");
    if secure {
        c.push_str("; Secure");
    }
    c
}

pub fn build_csrf_cookie(csrf_token: &str, max_age: i64, secure: bool) -> String {
    let mut c = format!("{CSRF_COOKIE}={csrf_token}; SameSite=Lax; Path=/; Max-Age={max_age}");
    if secure {
        c.push_str("; Secure");
    }
    c
}

pub fn clear_cookie(name: &str, http_only: bool, secure: bool) -> String {
    let mut c = if http_only {
        format!("{name}=; HttpOnly; SameSite=Lax; Path=/; Max-Age=0")
    } else {
        format!("{name}=; SameSite=Lax; Path=/; Max-Age=0")
    };
    if secure {
        c.push_str("; Secure");
    }
    c
}
