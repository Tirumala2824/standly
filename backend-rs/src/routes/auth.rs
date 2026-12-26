use axum::{
    extract::{ConnectInfo, Extension, Path, State},
    http::{header, HeaderMap, HeaderValue},
    routing::{delete, get, post},
    Json, Router,
};
use sqlx::Row;
use standly_domain::{
    AppError, AuthUser, ChangePasscodeRequest, ChangePasscodeResponse, DemoAccountView,
    DemoAccountsResponse, DirectoryActorView, DirectoryResponse, LoginRequest, LoginResponse,
    OkResponse, RevokeAllSessionsRequest, SessionRevokedResponse, SessionsResponse,
    SessionsRevokedAllResponse, UserView,
};
use std::net::SocketAddr;

use crate::auth::{
    password::{self, VerifyOutcome},
    rbac::{self, ApiAuthUser, DEFAULT_DEMO_ACCOUNTS},
    sessions::{self, CSRF_COOKIE, SESSION_COOKIE},
};
use crate::db::audit_log;
use crate::error::AppResult;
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

async fn list_demo_accounts(
    State(state): State<AppState>,
) -> AppResult<Json<DemoAccountsResponse>> {
    if !state.config.is_demo() {
        return Err(
            AppError::NotFound("account listing is only available in demo mode".into()).into(),
        );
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

    let accounts: Vec<DemoAccountView> = rows
        .into_iter()
        .map(|r| {
            let email: String = r.get("email");
            let role_id: String = r.get("role_id");
            let role = role_map.get(&role_id);
            let demo_passcode = demo_passcodes.get(email.as_str()).map(|s| s.to_string());
            DemoAccountView {
                id: r.get("id"),
                name: r.get("name"),
                email,
                title: r.get("title"),
                team: r.get("team"),
                role_label: role
                    .map(|x| x.label.clone())
                    .unwrap_or_else(|| role_id.clone()),
                role_group: role.map(|x| x.group.clone()).unwrap_or_default(),
                role_tone: role
                    .map(|x| x.tone.clone())
                    .unwrap_or_else(|| "#e7e9df".into()),
                role_id,
                demo_passcode,
            }
        })
        .collect();

    let permissions = rbac::list_permissions(&state.pool).await?;
    Ok(Json(DemoAccountsResponse {
        accounts,
        roles,
        permissions,
    }))
}

async fn login(
    State(state): State<AppState>,
    peer: Option<Extension<ConnectInfo<SocketAddr>>>,
    headers: HeaderMap,
    Json(body): Json<LoginRequest>,
) -> AppResult<(HeaderMap, Json<LoginResponse>)> {
    let email = body.email.trim().to_lowercase();
    let passcode = body.passcode.trim();
    if email.is_empty() || passcode.is_empty() {
        return Err(AppError::Unauthorized("Invalid credentials".into()).into());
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
        return Err(AppError::Unauthorized("Account is deactivated".into()).into());
    }

    let account_id: String = row.get("id");
    let stored_hash: String = row.get("passcode_hash");
    let outcome = password::verify_passcode(passcode, &stored_hash);
    if outcome == VerifyOutcome::Invalid {
        return Err(AppError::Unauthorized("Invalid credentials".into()).into());
    }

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
    let peer_addr = peer.map(|Extension(ConnectInfo(addr))| addr);
    let ip = extract_client_ip(
        &headers,
        peer_addr,
        state.config.proxy_hops,
        &state.config.trusted_proxies,
    )
    .map(|ip| ip.to_string());

    let created = sessions::create_session(
        &state.pool,
        &account_id,
        ua.as_deref(),
        ip.as_deref(),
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
        ip.as_deref(),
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
        Json(LoginResponse {
            user: user.to_user_view(),
            csrf_token: created.csrf_token,
        }),
    ))
}

async fn logout(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> AppResult<(HeaderMap, Json<OkResponse>)> {
    if let Some(raw) = sessions::extract_cookie(&headers, SESSION_COOKIE)
        .or_else(|| sessions::extract_bearer_token(&headers))
    {
        sessions::revoke_by_token(&state.pool, &raw).await;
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
    Ok((resp_headers, Json(OkResponse { ok: true })))
}

async fn me(ApiAuthUser(user): ApiAuthUser) -> Json<UserView> {
    Json(user.to_user_view())
}

async fn directory(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
) -> AppResult<Json<DirectoryResponse>> {
    let dir = rbac::build_directory(&state.pool, &user).await?;
    Ok(Json(DirectoryResponse {
        actor: DirectoryActorView {
            name: user.name,
            email: user.email,
            team: user.team,
            role_id: user.role.id,
            role_label: user.role.label,
            role_tone: user.role.tone,
            scope: user.role.scope,
            permissions: user.role.effective_permissions,
            visible_role_ids: user.role.effective_visible_role_ids,
        },
        total_users_in_source: dir.total_users_in_source,
        visible_users: dir.visible_users,
        hidden_users_count: dir.hidden_users_count,
        hidden_roles: dir.hidden_roles,
        role_coverage: dir.role_coverage,
    }))
}

async fn list_sessions(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
) -> AppResult<Json<SessionsResponse>> {
    let sessions =
        sessions::list_active_sessions(&state.pool, &user.account_id, &user.session_id).await?;
    Ok(Json(SessionsResponse { sessions }))
}

async fn revoke_one_session(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Path(session_id): Path<String>,
) -> AppResult<Json<SessionRevokedResponse>> {
    let revoked = sessions::revoke_session(&state.pool, &session_id, &user.account_id).await?;
    if !revoked {
        return Err(AppError::NotFound("session not found".into()).into());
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
    Ok(Json(SessionRevokedResponse {
        revoked: session_id,
    }))
}

async fn revoke_all_sessions(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    body: Option<Json<RevokeAllSessionsRequest>>,
) -> AppResult<Json<SessionsRevokedAllResponse>> {
    let include_current = body.map(|b| b.include_current).unwrap_or(true);
    let keep = if include_current {
        None
    } else {
        Some(user.session_id.as_str())
    };
    let revoked_count =
        sessions::revoke_all_for_account(&state.pool, &user.account_id, keep).await?;
    audit_log(
        &state.pool,
        &user.name,
        "sessions_revoked_all",
        "account",
        Some(&user.account_id),
        Some(&format!("revoked={revoked_count}")),
    )
    .await;
    Ok(Json(SessionsRevokedAllResponse { revoked_count }))
}

async fn change_passcode(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Json(body): Json<ChangePasscodeRequest>,
) -> AppResult<Json<ChangePasscodeResponse>> {
    let new_pw = body.new_passcode.trim();
    if new_pw.len() < 8 {
        return Err(
            AppError::Unprocessable("New passcode must be at least 8 characters".into()).into(),
        );
    }
    let stored: String = sqlx::query_scalar("SELECT passcode_hash FROM auth_accounts WHERE id = ?")
        .bind(&user.account_id)
        .fetch_one(&state.pool)
        .await?;

    if password::verify_passcode(body.current_passcode.trim(), &stored) == VerifyOutcome::Invalid {
        return Err(AppError::Unauthorized("Current passcode is incorrect".into()).into());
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

    let other_sessions_revoked =
        sessions::revoke_all_for_account(&state.pool, &user.account_id, Some(&user.session_id))
            .await?;
    audit_log(
        &state.pool,
        &user.name,
        "passcode_changed",
        "account",
        Some(&user.account_id),
        Some(&format!("other_sessions_revoked={other_sessions_revoked}")),
    )
    .await;

    Ok(Json(ChangePasscodeResponse {
        ok: true,
        other_sessions_revoked,
    }))
}
