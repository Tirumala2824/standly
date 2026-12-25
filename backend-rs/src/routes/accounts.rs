use axum::{
    extract::{Path, State},
    http::StatusCode,
    routing::{get, patch, post},
    Json, Router,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::Row;
use uuid::Uuid;

use crate::auth::{password, rbac::AuthUser, sessions};
use crate::db::audit_log;
use crate::error::{AppError, AppResult};
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/accounts", get(list_accounts).post(create_account))
        .route(
            "/api/accounts/:account_id",
            patch(update_account).delete(deactivate_account),
        )
        .route(
            "/api/accounts/:account_id/reset-passcode",
            post(reset_passcode),
        )
}

fn require_account_admin(user: &AuthUser) -> AppResult<()> {
    if user.has_permission("accounts:manage") || user.has_permission("roles:manage") {
        Ok(())
    } else {
        Err(AppError::Forbidden(format!(
            "Forbidden: role \"{}\" lacks permission \"accounts:manage\"",
            user.role.label
        )))
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct AccountView {
    id: String,
    name: String,
    email: String,
    title: String,
    team: String,
    role_id: String,
    active: bool,
    source: String,
    created_at: String,
    updated_at: String,
}

async fn fetch_account(pool: &sqlx::SqlitePool, id: &str) -> AppResult<AccountView> {
    let r = sqlx::query(
        "SELECT id, name, email, title, team, role_id, active, source, created_at, updated_at
         FROM auth_accounts WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(pool)
    .await?
    .ok_or_else(|| AppError::NotFound("account not found".into()))?;
    Ok(AccountView {
        id: r.get("id"),
        name: r.get("name"),
        email: r.get("email"),
        title: r.get("title"),
        team: r.get("team"),
        role_id: r.get("role_id"),
        active: r.get::<i64, _>("active") != 0,
        source: r.get("source"),
        created_at: r.get("created_at"),
        updated_at: r.get("updated_at"),
    })
}

async fn list_accounts(
    State(state): State<AppState>,
    user: AuthUser,
) -> AppResult<Json<serde_json::Value>> {
    require_account_admin(&user)?;
    let rows = sqlx::query(
        "SELECT id, name, email, title, team, role_id, active, source, created_at, updated_at
         FROM auth_accounts ORDER BY active DESC, created_at DESC",
    )
    .fetch_all(&state.pool)
    .await?;

    let accounts: Vec<AccountView> = rows
        .into_iter()
        .map(|r| AccountView {
            id: r.get("id"),
            name: r.get("name"),
            email: r.get("email"),
            title: r.get("title"),
            team: r.get("team"),
            role_id: r.get("role_id"),
            active: r.get::<i64, _>("active") != 0,
            source: r.get("source"),
            created_at: r.get("created_at"),
            updated_at: r.get("updated_at"),
        })
        .collect();

    Ok(Json(json!({ "accounts": accounts })))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreateAccountIn {
    name: String,
    email: String,
    title: String,
    #[serde(default)]
    team: String,
    role_id: String,
    passcode: String,
}

async fn create_account(
    State(state): State<AppState>,
    user: AuthUser,
    Json(body): Json<CreateAccountIn>,
) -> AppResult<(StatusCode, Json<serde_json::Value>)> {
    require_account_admin(&user)?;
    let name = body.name.trim();
    let email = body.email.trim().to_lowercase();
    let title = body.title.trim();
    let passcode = body.passcode.trim();
    if name.is_empty() || !email.contains('@') || title.is_empty() {
        return Err(AppError::Unprocessable(
            "name, valid email, and title are required".into(),
        ));
    }
    if passcode.len() < 8 {
        return Err(AppError::Unprocessable(
            "passcode must be at least 8 characters".into(),
        ));
    }
    let role_exists: Option<(i64,)> = sqlx::query_as("SELECT 1 FROM roles WHERE id = ?")
        .bind(&body.role_id)
        .fetch_optional(&state.pool)
        .await?;
    if role_exists.is_none() {
        return Err(AppError::Unprocessable(format!(
            "Role '{}' does not exist",
            body.role_id
        )));
    }

    let id = format!("acc-{}", &Uuid::new_v4().to_string()[..8]);
    let hash = password::hash_passcode(passcode)
        .map_err(|e| AppError::Internal(format!("password hash failed: {e}")))?;

    sqlx::query(
        "INSERT INTO auth_accounts (id, name, email, title, team, role_id, passcode_hash, active, source)
         VALUES (?, ?, ?, ?, ?, ?, ?, 1, 'admin_created')",
    )
    .bind(&id)
    .bind(name)
    .bind(&email)
    .bind(title)
    .bind(body.team.trim())
    .bind(&body.role_id)
    .bind(hash)
    .execute(&state.pool)
    .await?;

    audit_log(
        &state.pool,
        &user.name,
        "account_created",
        "account",
        Some(&id),
        Some(&format!("role={}", body.role_id)),
    )
    .await;

    let created = fetch_account(&state.pool, &id).await?;
    Ok((StatusCode::CREATED, Json(json!({ "account": created }))))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpdateAccountIn {
    name: Option<String>,
    title: Option<String>,
    team: Option<String>,
    role_id: Option<String>,
    active: Option<bool>,
}

async fn update_account(
    State(state): State<AppState>,
    user: AuthUser,
    Path(account_id): Path<String>,
    Json(body): Json<UpdateAccountIn>,
) -> AppResult<Json<serde_json::Value>> {
    require_account_admin(&user)?;
    let existing = fetch_account(&state.pool, &account_id).await?;

    let new_name = body
        .name
        .as_deref()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .unwrap_or(&existing.name);
    let new_title = body
        .title
        .as_deref()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .unwrap_or(&existing.title);
    let new_team = body
        .team
        .as_deref()
        .map(|s| s.trim())
        .unwrap_or(&existing.team);
    let new_role = body.role_id.as_deref().unwrap_or(&existing.role_id);
    let new_active = body.active.unwrap_or(existing.active);

    if let Some(ref rid) = body.role_id {
        let role_exists: Option<(i64,)> = sqlx::query_as("SELECT 1 FROM roles WHERE id = ?")
            .bind(rid)
            .fetch_optional(&state.pool)
            .await?;
        if role_exists.is_none() {
            return Err(AppError::Unprocessable(format!(
                "Role '{rid}' does not exist"
            )));
        }
    }

    if !new_active && account_id == user.account_id {
        return Err(AppError::Conflict(
            "You cannot deactivate your own active account".into(),
        ));
    }

    sqlx::query(
        "UPDATE auth_accounts
         SET name = ?, title = ?, team = ?, role_id = ?, active = ?, updated_at = datetime('now')
         WHERE id = ?",
    )
    .bind(new_name)
    .bind(new_title)
    .bind(new_team)
    .bind(new_role)
    .bind(if new_active { 1 } else { 0 })
    .bind(&account_id)
    .execute(&state.pool)
    .await?;

    if !new_active {
        let _ = sessions::revoke_all_for_account(&state.pool, &account_id, None).await;
    }

    audit_log(
        &state.pool,
        &user.name,
        "account_updated",
        "account",
        Some(&account_id),
        Some(&format!("role={new_role},active={new_active}")),
    )
    .await;

    let updated = fetch_account(&state.pool, &account_id).await?;
    Ok(Json(json!({ "account": updated })))
}

async fn deactivate_account(
    State(state): State<AppState>,
    user: AuthUser,
    Path(account_id): Path<String>,
) -> AppResult<Json<serde_json::Value>> {
    require_account_admin(&user)?;
    if account_id == user.account_id {
        return Err(AppError::Conflict(
            "You cannot deactivate your own active account".into(),
        ));
    }
    let _ = fetch_account(&state.pool, &account_id).await?;
    sqlx::query("UPDATE auth_accounts SET active = 0, updated_at = datetime('now') WHERE id = ?")
        .bind(&account_id)
        .execute(&state.pool)
        .await?;
    let revoked = sessions::revoke_all_for_account(&state.pool, &account_id, None).await?;
    audit_log(
        &state.pool,
        &user.name,
        "account_deactivated",
        "account",
        Some(&account_id),
        Some(&format!("sessions_revoked={revoked}")),
    )
    .await;
    Ok(Json(
        json!({ "deactivated": account_id, "sessions_revoked": revoked }),
    ))
}

#[derive(Debug, Deserialize)]
struct ResetPasscodeIn {
    new_passcode: String,
}

async fn reset_passcode(
    State(state): State<AppState>,
    user: AuthUser,
    Path(account_id): Path<String>,
    Json(body): Json<ResetPasscodeIn>,
) -> AppResult<Json<serde_json::Value>> {
    require_account_admin(&user)?;
    let _ = fetch_account(&state.pool, &account_id).await?;
    let new_pw = body.new_passcode.trim();
    if new_pw.len() < 8 {
        return Err(AppError::Unprocessable(
            "New passcode must be at least 8 characters".into(),
        ));
    }
    let hash = password::hash_passcode(new_pw)
        .map_err(|e| AppError::Internal(format!("password hash failed: {e}")))?;
    sqlx::query(
        "UPDATE auth_accounts SET passcode_hash = ?, updated_at = datetime('now') WHERE id = ?",
    )
    .bind(hash)
    .bind(&account_id)
    .execute(&state.pool)
    .await?;
    let revoked = sessions::revoke_all_for_account(&state.pool, &account_id, None).await?;
    audit_log(
        &state.pool,
        &user.name,
        "account_passcode_reset",
        "account",
        Some(&account_id),
        Some(&format!("sessions_revoked={revoked}")),
    )
    .await;
    Ok(Json(
        json!({ "ok": true, "account_id": account_id, "sessions_revoked": revoked }),
    ))
}
