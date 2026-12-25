use axum::{
    extract::{Path, State},
    routing::{get, post},
    Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::auth::rbac::AuthUser;
use crate::db::audit_log;
use crate::error::AppResult;
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/skills", get(list_skills))
        .route("/api/skills/:skill_id", get(describe_skill))
        .route("/api/skills/:skill_id/health", get(skill_health))
        .route("/api/skills/:skill_id/toggle", post(toggle_skill))
        .route("/api/skills/:skill_id/run", post(run_skill))
}

async fn list_skills(State(state): State<AppState>, _user: AuthUser) -> AppResult<Json<Value>> {
    match state.ai.list_skills().await {
        Ok(skills) => Ok(Json(json!({ "skills": skills, "reachable": true }))),
        Err(_) => Ok(Json(json!({ "skills": [], "reachable": false }))),
    }
}

async fn describe_skill(
    State(state): State<AppState>,
    _user: AuthUser,
    Path(skill_id): Path<String>,
) -> AppResult<Json<Value>> {
    let skill = state.ai.describe_skill(&skill_id).await?;
    Ok(Json(skill))
}

async fn skill_health(
    State(state): State<AppState>,
    _user: AuthUser,
    Path(skill_id): Path<String>,
) -> AppResult<Json<Value>> {
    let health = state.ai.skill_health(&skill_id).await?;
    Ok(Json(health))
}

#[derive(Debug, Deserialize)]
struct ToggleSkillIn {
    enabled: bool,
}

async fn toggle_skill(
    State(state): State<AppState>,
    user: AuthUser,
    Path(skill_id): Path<String>,
    Json(body): Json<ToggleSkillIn>,
) -> AppResult<Json<Value>> {
    user.require_permission("connectors:manage")?;
    let updated = state.ai.toggle_skill(&skill_id, body.enabled).await?;
    audit_log(
        &state.pool,
        &user.name,
        if body.enabled {
            "skill_enabled"
        } else {
            "skill_disabled"
        },
        "skill",
        Some(&skill_id),
        None,
    )
    .await;
    Ok(Json(updated))
}

#[derive(Debug, Deserialize)]
struct RunSkillIn {
    #[serde(default)]
    input: Value,
    config: Option<Value>,
    approved_by: Option<String>,
    approval_note: Option<String>,
}

async fn run_skill(
    State(state): State<AppState>,
    user: AuthUser,
    Path(skill_id): Path<String>,
    Json(body): Json<RunSkillIn>,
) -> AppResult<Json<Value>> {
    user.require_permission("skills:run")?;
    let input = if body.input.is_null() {
        json!({})
    } else {
        body.input
    };
    let perms: Vec<String> = user.role.permissions.to_vec();
    let approved_by = body
        .approved_by
        .filter(|s| !s.trim().is_empty())
        .map(|_| user.name.clone());
    let ctx = json!({
        "actor": user.name,
        "permissions": perms,
        "approved_by": approved_by,
        "approval_note": body.approval_note,
    });
    let result = state
        .ai
        .execute_skill_with_context(&skill_id, input, body.config, Some(ctx))
        .await?;
    audit_log(
        &state.pool,
        &user.name,
        "skill_executed",
        "skill",
        Some(&skill_id),
        None,
    )
    .await;
    Ok(Json(result))
}
