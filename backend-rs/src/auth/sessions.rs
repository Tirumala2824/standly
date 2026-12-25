use axum::http::HeaderMap;
use chrono::{Duration, Utc};
use rand::RngCore;
use serde::Serialize;
use sha2::{Digest, Sha256};
use sqlx::{Row, SqlitePool};
use uuid::Uuid;

use crate::error::AppResult;

pub const SESSION_COOKIE: &str = "standly_session";
pub const CSRF_COOKIE: &str = "standly_csrf";

#[derive(Debug, Clone)]
pub struct CreatedSession {
    pub id: String,
    pub raw_token: String,
    pub csrf_token: String,
    pub expires_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct SessionInfo {
    pub id: String,
    pub user_agent: Option<String>,
    pub ip_address: Option<String>,
    pub created_at: String,
    pub last_seen_at: String,
    pub expires_at: String,
    pub is_current: bool,
}

pub fn hash_token(raw: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(raw.as_bytes());
    hex::encode(hasher.finalize())
}

fn random_token() -> String {
    let mut bytes = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut bytes);
    hex::encode(bytes)
}

pub async fn create_session(
    pool: &SqlitePool,
    account_id: &str,
    user_agent: Option<&str>,
    ip_address: Option<&str>,
    ttl_seconds: i64,
) -> AppResult<CreatedSession> {
    let id = Uuid::new_v4().to_string();
    let raw_token = random_token();
    let csrf_token = random_token();
    let token_hash = hash_token(&raw_token);
    let expires_at = (Utc::now() + Duration::seconds(ttl_seconds))
        .format("%Y-%m-%d %H:%M:%S")
        .to_string();

    sqlx::query(
        "INSERT INTO sessions (id, account_id, token_hash, csrf_token, user_agent, ip_address, expires_at)
         VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(account_id)
    .bind(&token_hash)
    .bind(&csrf_token)
    .bind(user_agent)
    .bind(ip_address)
    .bind(&expires_at)
    .execute(pool)
    .await?;

    Ok(CreatedSession {
        id,
        raw_token,
        csrf_token,
        expires_at,
    })
}

pub async fn revoke_session(
    pool: &SqlitePool,
    session_id: &str,
    account_id: &str,
) -> AppResult<bool> {
    let res = sqlx::query(
        "UPDATE sessions SET revoked_at = datetime('now')
         WHERE id = ? AND account_id = ? AND revoked_at IS NULL",
    )
    .bind(session_id)
    .bind(account_id)
    .execute(pool)
    .await?;
    Ok(res.rows_affected() > 0)
}

pub async fn revoke_all_for_account(
    pool: &SqlitePool,
    account_id: &str,
    except_session_id: Option<&str>,
) -> AppResult<u64> {
    let res = if let Some(keep) = except_session_id {
        sqlx::query(
            "UPDATE sessions SET revoked_at = datetime('now')
             WHERE account_id = ? AND id != ? AND revoked_at IS NULL",
        )
        .bind(account_id)
        .bind(keep)
        .execute(pool)
        .await?
    } else {
        sqlx::query(
            "UPDATE sessions SET revoked_at = datetime('now')
             WHERE account_id = ? AND revoked_at IS NULL",
        )
        .bind(account_id)
        .execute(pool)
        .await?
    };
    Ok(res.rows_affected())
}

pub async fn list_active_sessions(
    pool: &SqlitePool,
    account_id: &str,
    current_session_id: &str,
) -> AppResult<Vec<SessionInfo>> {
    let rows = sqlx::query(
        "SELECT id, user_agent, ip_address, created_at, last_seen_at, expires_at
         FROM sessions
         WHERE account_id = ? AND revoked_at IS NULL AND expires_at > datetime('now')
         ORDER BY created_at DESC",
    )
    .bind(account_id)
    .fetch_all(pool)
    .await?;

    Ok(rows
        .into_iter()
        .map(|r| {
            let id: String = r.get("id");
            SessionInfo {
                is_current: id == current_session_id,
                id,
                user_agent: r.get("user_agent"),
                ip_address: r.get("ip_address"),
                created_at: r.get("created_at"),
                last_seen_at: r.get("last_seen_at"),
                expires_at: r.get("expires_at"),
            }
        })
        .collect())
}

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

pub fn clear_cookie(name: &str, http_only: bool) -> String {
    if http_only {
        format!("{name}=; HttpOnly; SameSite=Lax; Path=/; Max-Age=0")
    } else {
        format!("{name}=; SameSite=Lax; Path=/; Max-Age=0")
    }
}
