use axum::{
    extract::{Path, State},
    http::{header, HeaderMap, HeaderValue},
    response::IntoResponse,
    routing::{delete, get, post},
    Json, Router,
};
use serde::Deserialize;
use serde_json::json;
use sqlx::Row;

use crate::auth::{
    password::{self, VerifyOutcome},
    rbac::{self, AuthUser, DEFAULT_DEMO_ACCOUNTS},
    sessions::{self, CSRF_COOKIE, SESSION_COOKIE},
};
use crate::db::audit_log;
use crate::error::{AppError, AppResult};
use crate::middleware::extract_client_ip;
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/auth/accounts", get(list_demo_accounts))
        .route("/api/auth/login", post(login))
        .route("/api/auth/logout", post(logout))
        .route("/api/auth/me", get(me))
        .route("/api/auth/directory", get(directory))
        .route("/api/auth/sessions", get(list_sessions))
        .route("/api/auth/sessions/:session_id", delete(revoke_one_session))
        .route("/api/auth/sessions/revoke-all", post(revoke_all_sessions))
        .route("/api/auth/change-passcode", post(change_passcode))
}

async fn list_demo_accounts(State(state): State<AppState>) -> AppResult<Json<serde_json::Value>> {
    if !state.config.is_demo() {
        return Err(AppError::NotFound(
            "account listing is only available in demo mode".into(),
        ));
    }
    let roles = rbac::resolve_all_roles(&state.pool).await?;
    let role_map: std::collections::HashMap<String, &rbac::ResolvedRole> =
        roles.iter().map(|r| (r.id.clone(), r)).collect();
    let demo_passcodes: std::collections::HashMap<&str, &str> = DEFAULT_DEMO_ACCOUNTS
        .iter()
        .map(|(_, _, email, _, _, _, code)| (*email, *code))
        .collect();

    let rows = sqlx::query(
        "SELECT id, name, email, title, team, role_id FROM auth_accounts WHERE active = 1 ORDER BY rowid",
    )
    .fetch_all(&state.pool)
    .await?;

    let accounts: Vec<serde_json::Value> = rows
        .into_iter()
        .map(|r| {
            let email: String = r.get("email");
            let role_id: String = r.get("role_id");
            let role = role_map.get(&role_id);
            json!({
                "id": r.get::<String, _>("id"),
                "name": r.get::<String, _>("name"),
                "email": email,
                "title": r.get::<String, _>("title"),
                "team": r.get::<String, _>("team"),
                "roleId": role_id,
                "roleLabel": role.map(|x| x.label.as_str()).unwrap_or(&role_id),
                "roleGroup": role.map(|x| x.group.as_str()).unwrap_or(""),
                "roleTone": role.map(|x| x.tone.as_str()).unwrap_or("#e7e9df"),
                "demoPasscode": demo_passcodes.get(email.as_str()).copied(),
            })
        })
        .collect();

    Ok(Json(json!({
        "accounts": accounts,
        "roles": roles,
        "permissions": rbac::list_permissions(&state.pool).await?,
    })))
}

#[derive(Debug, Deserialize)]
struct LoginIn {
    email: String,
    passcode: String,
}

async fn login(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<LoginIn>,
) -> AppResult<impl IntoResponse> {
    let email = body.email.trim().to_lowercase();
    let passcode = body.passcode.trim();
    if email.is_empty() || passcode.is_empty() {
        return Err(AppError::Unauthorized("Invalid credentials".into()));
    }

    let row = sqlx::query(
        "SELECT id, name, email, title, team, role_id, passcode_hash, active FROM auth_accounts WHERE email = ?",
    )
    .bind(&email)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(|| AppError::Unauthorized("Invalid credentials".into()))?;

    let active: i64 = row.get("active");
    if active == 0 {
        return Err(AppError::Unauthorized("Account is deactivated".into()));
    }

    let account_id: String = row.get("id");
    let stored_hash: String = row.get("passcode_hash");
    let outcome = password::verify_passcode(passcode, &stored_hash);
    if outcome == VerifyOutcome::Invalid {
        return Err(AppError::Unauthorized("Invalid credentials".into()));
    }

    // Transparently migrate legacy scrypt hashes to Argon2id on login.
    if outcome == VerifyOutcome::ValidNeedsRehash {
        if let Ok(new_hash) = password::hash_passcode(passcode) {
            let _ = sqlx::query(
                "UPDATE auth_accounts SET passcode_hash = ?, updated_at = datetime('now') WHERE id = ?",
            )
            .bind(new_hash)
            .bind(&account_id)
            .execute(&state.pool)
            .await;
        }
    }

    let role_id: String = row.get("role_id");
    let role = rbac::resolve_role(&state.pool, &role_id)
        .await?
        .ok_or_else(|| AppError::Internal(format!("Role '{role_id}' missing from policy")))?;

    let ua = headers
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.chars().take(240).collect::<String>());
    let ip = extract_client_ip(&headers, state.config.proxy_hops);

    let created = sessions::create_session(
        &state.pool,
        &account_id,
        ua.as_deref(),
        Some(&ip),
        state.config.session_ttl_seconds,
    )
    .await?;

    let is_https = state.config.is_production()
        || headers
            .get("x-forwarded-proto")
            .and_then(|v| v.to_str().ok())
            .map(|v| v.eq_ignore_ascii_case("https"))
            .unwrap_or(false);

    let mut resp_headers = HeaderMap::new();
    let sess_cookie = sessions::build_session_cookie(
        &created.raw_token,
        state.config.session_ttl_seconds,
        is_https,
    );
    let csrf_cookie = sessions::build_csrf_cookie(
        &created.csrf_token,
        state.config.session_ttl_seconds,
        is_https,
    );
    resp_headers.append(
        header::SET_COOKIE,
        HeaderValue::from_str(&sess_cookie).map_err(|e| AppError::Internal(e.to_string()))?,
    );
    resp_headers.append(
        header::SET_COOKIE,
        HeaderValue::from_str(&csrf_cookie).map_err(|e| AppError::Internal(e.to_string()))?,
    );

    let name: String = row.get("name");
    audit_log(
        &state.pool,
        &name,
        "login",
        "session",
        Some(&created.id),
        Some(&ip),
    )
    .await;

    let user = AuthUser {
        session_id: created.id,
        account_id,
        email,
        name,
        title: row.get("title"),
        team: row.get("team"),
        role,
    };

    Ok((
        resp_headers,
        Json(json!({
            "user": user.to_user_json(),
            "csrfToken": created.csrf_token,
        })),
    ))
}

async fn logout(State(state): State<AppState>, headers: HeaderMap) -> AppResult<impl IntoResponse> {
    if let Some(raw) = sessions::extract_cookie(&headers, SESSION_COOKIE)
        .or_else(|| sessions::extract_bearer_token(&headers))
    {
        let token_hash = sessions::hash_token(&raw);
        let _ = sqlx::query(
            "UPDATE sessions SET revoked_at = datetime('now') WHERE token_hash = ? AND revoked_at IS NULL",
        )
        .bind(&token_hash)
        .execute(&state.pool)
        .await;
    }

    let mut resp_headers = HeaderMap::new();
    resp_headers.append(
        header::SET_COOKIE,
        HeaderValue::from_str(&sessions::clear_cookie(SESSION_COOKIE, true))
            .map_err(|e| AppError::Internal(e.to_string()))?,
    );
    resp_headers.append(
        header::SET_COOKIE,
        HeaderValue::from_str(&sessions::clear_cookie(CSRF_COOKIE, false))
            .map_err(|e| AppError::Internal(e.to_string()))?,
    );
    Ok((resp_headers, Json(json!({ "ok": true }))))
}

async fn me(user: AuthUser) -> Json<serde_json::Value> {
    Json(user.to_user_json())
}

async fn directory(
    State(state): State<AppState>,
    user: AuthUser,
) -> AppResult<Json<serde_json::Value>> {
    let dir = rbac::build_directory(&state.pool, &user).await?;
    Ok(Json(json!({
        "actor": {
            "name": user.name,
            "email": user.email,
            "team": user.team,
            "roleId": user.role.id,
            "roleLabel": user.role.label,
            "roleTone": user.role.tone,
            "scope": user.role.scope,
            "permissions": user.role.effective_permissions,
            "visibleRoleIds": user.role.effective_visible_role_ids,
        },
        "totalUsersInSource": dir.total_users_in_source,
        "visibleUsers": dir.visible_users,
        "hiddenUsersCount": dir.hidden_users_count,
        "hiddenRoles": dir.hidden_roles,
        "roleCoverage": dir.role_coverage,
    })))
}

async fn list_sessions(
    State(state): State<AppState>,
    user: AuthUser,
) -> AppResult<Json<serde_json::Value>> {
    let list =
        sessions::list_active_sessions(&state.pool, &user.account_id, &user.session_id).await?;
    Ok(Json(json!({ "sessions": list })))
}

async fn revoke_one_session(
    State(state): State<AppState>,
    user: AuthUser,
    Path(session_id): Path<String>,
) -> AppResult<Json<serde_json::Value>> {
    let revoked = sessions::revoke_session(&state.pool, &session_id, &user.account_id).await?;
    if !revoked {
        return Err(AppError::NotFound("session not found".into()));
    }
    audit_log(
        &state.pool,
        &user.name,
        "session_revoked",
        "session",
        Some(&session_id),
        None,
    )
    .await;
    Ok(Json(json!({ "revoked": session_id })))
}

#[derive(Debug, Deserialize, Default)]
struct RevokeAllIn {
    #[serde(default)]
    include_current: bool,
}

async fn revoke_all_sessions(
    State(state): State<AppState>,
    user: AuthUser,
    body: Option<Json<RevokeAllIn>>,
) -> AppResult<Json<serde_json::Value>> {
    let include_current = body.map(|b| b.include_current).unwrap_or(true);
    let keep = if include_current {
        None
    } else {
        Some(user.session_id.as_str())
    };
    let count = sessions::revoke_all_for_account(&state.pool, &user.account_id, keep).await?;
    audit_log(
        &state.pool,
        &user.name,
        "sessions_revoked_all",
        "account",
        Some(&user.account_id),
        Some(&format!("revoked={count}")),
    )
    .await;
    Ok(Json(json!({ "revoked_count": count })))
}

#[derive(Debug, Deserialize)]
struct ChangePasscodeIn {
    current_passcode: String,
    new_passcode: String,
}

async fn change_passcode(
    State(state): State<AppState>,
    user: AuthUser,
    Json(body): Json<ChangePasscodeIn>,
) -> AppResult<Json<serde_json::Value>> {
    let new_pw = body.new_passcode.trim();
    if new_pw.len() < 8 {
        return Err(AppError::Unprocessable(
            "New passcode must be at least 8 characters".into(),
        ));
    }
    let stored: String = sqlx::query_scalar("SELECT passcode_hash FROM auth_accounts WHERE id = ?")
        .bind(&user.account_id)
        .fetch_one(&state.pool)
        .await?;

    if password::verify_passcode(body.current_passcode.trim(), &stored) == VerifyOutcome::Invalid {
        return Err(AppError::Unauthorized(
            "Current passcode is incorrect".into(),
        ));
    }

    let new_hash = password::hash_passcode(new_pw)
        .map_err(|e| AppError::Internal(format!("hashing failed: {e}")))?;

    sqlx::query(
        "UPDATE auth_accounts SET passcode_hash = ?, updated_at = datetime('now') WHERE id = ?",
    )
    .bind(new_hash)
    .bind(&user.account_id)
    .execute(&state.pool)
    .await?;

    let revoked =
        sessions::revoke_all_for_account(&state.pool, &user.account_id, Some(&user.session_id))
            .await?;
    audit_log(
        &state.pool,
        &user.name,
        "passcode_changed",
        "account",
        Some(&user.account_id),
        Some(&format!("other_sessions_revoked={revoked}")),
    )
    .await;

    Ok(Json(
        json!({ "ok": true, "other_sessions_revoked": revoked }),
    ))
}
