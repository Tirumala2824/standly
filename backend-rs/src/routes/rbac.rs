use axum::{
    extract::{Path, State},
    http::StatusCode,
    routing::{delete, get},
    Json, Router,
};
use serde::Deserialize;
use serde_json::json;

use crate::auth::rbac::{self, AuthUser};
use crate::db::audit_log;
use crate::error::{AppError, AppResult};
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/rbac/roles", get(get_roles).post(create_role))
        .route("/api/rbac/roles/:role_id", delete(delete_role))
        .route("/api/rbac/audit", get(role_audit))
}

async fn get_roles(
    State(state): State<AppState>,
    _user: AuthUser,
) -> AppResult<Json<serde_json::Value>> {
    Ok(Json(json!({
        "permissions": rbac::list_permissions(&state.pool).await?,
        "roles": rbac::resolve_all_roles(&state.pool).await?,
    })))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RoleIn {
    id: String,
    label: String,
    #[serde(default = "default_group")]
    group: String,
    #[serde(default = "default_tier")]
    tier: i64,
    #[serde(default)]
    inherits: Vec<String>,
    #[serde(default = "default_scope")]
    scope: String,
    #[serde(default)]
    visible_role_ids: Vec<String>,
    #[serde(default = "default_tone")]
    tone: String,
    #[serde(default)]
    permissions: Vec<String>,
}

fn default_group() -> String {
    "custom".into()
}
fn default_tier() -> i64 {
    50
}
fn default_scope() -> String {
    "team".into()
}
fn default_tone() -> String {
    "#c8ff3e".into()
}

async fn create_role(
    State(state): State<AppState>,
    user: AuthUser,
    Json(body): Json<RoleIn>,
) -> AppResult<(StatusCode, Json<serde_json::Value>)> {
    user.require_permission("roles:manage")?;
    let role_id: String = body
        .id
        .trim()
        .to_lowercase()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect::<String>()
        .trim_matches('_')
        .to_string();
    let label = body.label.trim();
    if role_id.is_empty() || label.is_empty() {
        return Err(AppError::BadRequest(
            "Role id and label are required".into(),
        ));
    }
    if !matches!(body.scope.as_str(), "all" | "team" | "self") {
        return Err(AppError::Unprocessable(
            "scope must be all, team, or self".into(),
        ));
    }
    let exists: Option<(i64,)> = sqlx::query_as("SELECT 1 FROM roles WHERE id = ?")
        .bind(&role_id)
        .fetch_optional(&state.pool)
        .await?;
    if exists.is_some() {
        return Err(AppError::Conflict(format!(
            "Role \"{role_id}\" already exists"
        )));
    }

    let vis = if body.visible_role_ids.is_empty() {
        vec![role_id.clone()]
    } else {
        body.visible_role_ids
    };
    let perms = if body.permissions.is_empty() {
        vec!["dashboard:view".into(), "brief:read".into()]
    } else {
        body.permissions
    };

    sqlx::query(
        "INSERT INTO roles (id, label, role_group, tier, inherits, scope, visible_role_ids, tone, permissions)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&role_id)
    .bind(label)
    .bind(if body.group.trim().is_empty() { "custom" } else { body.group.trim() })
    .bind(body.tier)
    .bind(serde_json::to_string(&body.inherits).unwrap_or_else(|_| "[]".into()))
    .bind(&body.scope)
    .bind(serde_json::to_string(&vis).unwrap_or_else(|_| "[]".into()))
    .bind(if body.tone.trim().is_empty() { "#c8ff3e" } else { body.tone.trim() })
    .bind(serde_json::to_string(&perms).unwrap_or_else(|_| "[]".into()))
    .execute(&state.pool)
    .await?;

    audit_log(
        &state.pool,
        &user.name,
        "role_created",
        "role",
        Some(&role_id),
        None,
    )
    .await;
    let created = rbac::resolve_role(&state.pool, &role_id).await?;
    let roles = rbac::resolve_all_roles(&state.pool).await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({ "role": created, "roles": roles })),
    ))
}

async fn delete_role(
    State(state): State<AppState>,
    user: AuthUser,
    Path(role_id): Path<String>,
) -> AppResult<Json<serde_json::Value>> {
    user.require_permission("roles:manage")?;
    let exists: Option<(i64,)> = sqlx::query_as("SELECT 1 FROM roles WHERE id = ?")
        .bind(&role_id)
        .fetch_optional(&state.pool)
        .await?;
    if exists.is_none() {
        return Err(AppError::NotFound(format!("Role \"{role_id}\" not found")));
    }
    let in_use: Option<(i64,)> = sqlx::query_as("SELECT 1 FROM auth_accounts WHERE role_id = ?")
        .bind(&role_id)
        .fetch_optional(&state.pool)
        .await?;
    if in_use.is_some() {
        return Err(AppError::Conflict(format!(
            "Cannot delete role \"{role_id}\" while accounts still reference it"
        )));
    }
    sqlx::query("DELETE FROM roles WHERE id = ?")
        .bind(&role_id)
        .execute(&state.pool)
        .await?;
    audit_log(
        &state.pool,
        &user.name,
        "role_deleted",
        "role",
        Some(&role_id),
        None,
    )
    .await;
    Ok(Json(json!({
        "deleted": role_id,
        "roles": rbac::resolve_all_roles(&state.pool).await?,
    })))
}

async fn role_audit(
    State(state): State<AppState>,
    user: AuthUser,
) -> AppResult<Json<serde_json::Value>> {
    user.require_permission("audit:read")?;
    let dir = rbac::build_directory(&state.pool, &user).await?;
    let missing: Vec<serde_json::Value> = dir
        .role_coverage
        .iter()
        .filter(|r| !r.visible)
        .map(|r| json!({ "roleId": r.role_id, "roleLabel": r.role_label, "reason": r.reason }))
        .collect();
    let visible_role_count = dir.role_coverage.iter().filter(|r| r.visible).count();
    Ok(Json(json!({
        "actor": {
            "name": user.name,
            "roleId": user.role.id,
            "roleLabel": user.role.label,
            "scope": user.role.scope,
        },
        "definedRoleCount": dir.role_coverage.len(),
        "visibleRoleCount": visible_role_count,
        "missingRoles": missing,
        "roleCoverage": dir.role_coverage,
        "totalUsersInSource": dir.total_users_in_source,
        "visibleUsersCount": dir.visible_users.len(),
    })))
}
