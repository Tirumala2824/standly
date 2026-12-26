use chrono::{Duration, Utc};
use rand::RngCore;
use sha2::{Digest, Sha256};
use sqlx::{Row, SqlitePool};
use standly_domain::{AppError, AppResult, AuthUser, SessionView};
use uuid::Uuid;

use crate::{map_sqlx_err, rbac};

#[derive(Debug, Clone)]
pub struct CreatedSession {
    pub id: String,
    pub raw_token: String,
    pub csrf_token: String,
    pub expires_at: String,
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
    .await
    .map_err(map_sqlx_err)?;

    Ok(CreatedSession {
        id,
        raw_token,
        csrf_token,
        expires_at,
    })
}

pub async fn authenticate_token(pool: &SqlitePool, raw_token: &str) -> AppResult<AuthUser> {
    let token_hash = hash_token(raw_token);
    let row = sqlx::query(
        "SELECT s.id AS session_id, a.id AS account_id, a.email, a.name, a.title, a.team, a.role_id, a.active
         FROM sessions s
         JOIN auth_accounts a ON a.id = s.account_id
         WHERE s.token_hash = ? AND s.revoked_at IS NULL AND s.expires_at > datetime('now')",
    )
    .bind(&token_hash)
    .fetch_optional(pool)
    .await
    .map_err(map_sqlx_err)?
    .ok_or_else(|| AppError::Unauthorized("Session expired or revoked".into()))?;

    let active: i64 = row.get("active");
    if active == 0 {
        return Err(AppError::Unauthorized("Account is deactivated".into()));
    }

    let session_id: String = row.get("session_id");
    let role_id: String = row.get("role_id");
    let role = rbac::resolve_role(pool, &role_id)
        .await?
        .ok_or_else(|| AppError::Unauthorized("Role no longer exists".into()))?;

    let _ = sqlx::query("UPDATE sessions SET last_seen_at = datetime('now') WHERE id = ?")
        .bind(&session_id)
        .execute(pool)
        .await;

    Ok(AuthUser {
        session_id,
        account_id: row.get("account_id"),
        email: row.get("email"),
        name: row.get("name"),
        title: row.get("title"),
        team: row.get("team"),
        role,
    })
}

pub async fn get_active_csrf_token(
    pool: &SqlitePool,
    raw_token: &str,
) -> AppResult<Option<String>> {
    let token_hash = hash_token(raw_token);
    let csrf: Option<String> = sqlx::query_scalar(
        "SELECT s.csrf_token
         FROM sessions s
         JOIN auth_accounts a ON a.id = s.account_id
         WHERE s.token_hash = ? AND s.revoked_at IS NULL AND s.expires_at > datetime('now') AND a.active = 1",
    )
    .bind(&token_hash)
    .fetch_optional(pool)
    .await
    .map_err(map_sqlx_err)?;
    Ok(csrf)
}

pub async fn revoke_by_token(pool: &SqlitePool, raw_token: &str) {
    let token_hash = hash_token(raw_token);
    let _ = sqlx::query(
        "UPDATE sessions SET revoked_at = datetime('now') WHERE token_hash = ? AND revoked_at IS NULL",
    )
    .bind(&token_hash)
    .execute(pool)
    .await;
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
    .await
    .map_err(map_sqlx_err)?;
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
        .await
        .map_err(map_sqlx_err)?
    } else {
        sqlx::query(
            "UPDATE sessions SET revoked_at = datetime('now')
             WHERE account_id = ? AND revoked_at IS NULL",
        )
        .bind(account_id)
        .execute(pool)
        .await
        .map_err(map_sqlx_err)?
    };
    Ok(res.rows_affected())
}

pub async fn list_active_sessions(
    pool: &SqlitePool,
    account_id: &str,
    current_session_id: &str,
) -> AppResult<Vec<SessionView>> {
    let rows = sqlx::query(
        "SELECT id, user_agent, ip_address, created_at, last_seen_at, expires_at
         FROM sessions
         WHERE account_id = ? AND revoked_at IS NULL AND expires_at > datetime('now')
         ORDER BY created_at DESC",
    )
    .bind(account_id)
    .fetch_all(pool)
    .await
    .map_err(map_sqlx_err)?;

    Ok(rows
        .into_iter()
        .map(|r| {
            let id: String = r.get("id");
            SessionView {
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
