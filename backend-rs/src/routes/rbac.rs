use axum::{
    extract::{Path, State},
    http::StatusCode,
    routing::{delete, get},
    Json, Router,
};
use standly_domain::{
    CreateRoleRequest, MissingRoleSummary, RbacRolesResponse, RoleAuditActor, RoleAuditResponse,
    RoleCreatedResponse, RoleDeletedResponse,
};

use crate::auth::rbac::{self, ApiAuthUser};
use crate::error::AppResult;
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/rbac/roles", get(get_roles).post(create_role))
        .route("/api/rbac/roles/:role_id", delete(delete_role))
        .route("/api/rbac/audit", get(role_audit))
}

async fn get_roles(
    State(state): State<AppState>,
    _user: ApiAuthUser,
) -> AppResult<Json<RbacRolesResponse>> {
    Ok(Json(RbacRolesResponse {
        permissions: rbac::list_permissions(&state.pool).await?,
        roles: rbac::resolve_all_roles(&state.pool).await?,
    }))
}

async fn create_role(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Json(body): Json<CreateRoleRequest>,
) -> AppResult<(StatusCode, Json<RoleCreatedResponse>)> {
    let (role, roles) = rbac::create_role(&state.pool, &user, body).await?;
    Ok((
        StatusCode::CREATED,
        Json(RoleCreatedResponse { role, roles }),
    ))
}

async fn delete_role(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Path(role_id): Path<String>,
) -> AppResult<Json<RoleDeletedResponse>> {
    let roles = rbac::delete_role(&state.pool, &user, &role_id).await?;
    Ok(Json(RoleDeletedResponse {
        deleted: role_id,
        roles,
    }))
}

async fn role_audit(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
) -> AppResult<Json<RoleAuditResponse>> {
    user.require_permission("audit:read")?;
    let dir = rbac::build_directory(&state.pool, &user).await?;
    let missing_roles = dir
        .role_coverage
        .iter()
        .filter(|r| !r.visible)
        .map(|r| MissingRoleSummary {
            role_id: r.role_id.clone(),
            role_label: r.role_label.clone(),
            reason: r.reason.clone(),
        })
        .collect();
    let visible_role_count = dir.role_coverage.iter().filter(|r| r.visible).count();
    let defined_role_count = dir.role_coverage.len();
    let visible_users_count = dir.visible_users.len();
    Ok(Json(RoleAuditResponse {
        actor: RoleAuditActor {
            name: user.name,
            role_id: user.role.id,
            role_label: user.role.label,
            scope: user.role.scope,
        },
        defined_role_count,
        visible_role_count,
        missing_roles,
        role_coverage: dir.role_coverage,
        total_users_in_source: dir.total_users_in_source,
        visible_users_count,
    }))
}
