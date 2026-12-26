use axum::{
    extract::{Extension, Path, State},
    routing::{get, post},
    Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Value};
use standly_domain::{SkillExecuteRequest, SkillListResponse, SkillMetadata, SkillRunResult};
use std::collections::HashMap;

use crate::ai_client::{validate_skill_id, ActorContext};
use crate::auth::rbac::ApiAuthUser;
use crate::db::audit_log;
use crate::error::AppResult;
use crate::middleware::RequestId;
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/skills", get(list_skills))
        .route("/api/skills/:skill_id", get(describe_skill))
        .route("/api/skills/:skill_id/health", get(skill_health))
        .route("/api/skills/:skill_id/toggle", post(toggle_skill))
        .route("/api/skills/:skill_id/run", post(run_skill))
}

async fn list_skills(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    request_id: Option<Extension<RequestId>>,
) -> AppResult<Json<SkillListResponse>> {
    let actor = ActorContext::from_user(&user);
    let rid = request_id.as_ref().map(|Extension(r)| r.0.as_str());
    match state.ai.list_skills_with_context(Some(&actor), rid).await {
        Ok(skills) => Ok(Json(SkillListResponse {
            skills,
            reachable: true,
        })),
        Err(err) => {
            super::log_ai_fallback("list_skills", &err);
            Ok(Json(SkillListResponse {
                skills: vec![],
                reachable: false,
            }))
        }
    }
}

async fn describe_skill(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    request_id: Option<Extension<RequestId>>,
    Path(skill_id): Path<String>,
) -> AppResult<Json<SkillMetadata>> {
    validate_skill_id(&skill_id)?;
    let actor = ActorContext::from_user(&user);
    let rid = request_id.as_ref().map(|Extension(r)| r.0.as_str());
    let skill = state
        .ai
        .describe_skill_with_context(&skill_id, Some(&actor), rid)
        .await?;
    Ok(Json(skill))
}

async fn skill_health(
    State(state): State<AppState>,
    _user: ApiAuthUser,
    Path(skill_id): Path<String>,
) -> AppResult<Json<Value>> {
    validate_skill_id(&skill_id)?;
    let health = state.ai.skill_health(&skill_id).await?;
    Ok(Json(health))
}

#[derive(Debug, Deserialize)]
struct ToggleSkillIn {
    enabled: bool,
}

async fn toggle_skill(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Path(skill_id): Path<String>,
    Json(body): Json<ToggleSkillIn>,
) -> AppResult<Json<Value>> {
    user.require_permission("connectors:manage")?;
    validate_skill_id(&skill_id)?;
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
    input: HashMap<String, Value>,
    config: Option<HashMap<String, Value>>,
    approved_by: Option<String>,
    approval_note: Option<String>,
}

async fn run_skill(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    request_id: Option<Extension<RequestId>>,
    Path(skill_id): Path<String>,
    Json(body): Json<RunSkillIn>,
) -> AppResult<Json<SkillRunResult>> {
    user.require_permission("skills:run")?;
    validate_skill_id(&skill_id)?;
    let actor = ActorContext::from_user(&user);
    let rid = request_id.as_ref().map(|Extension(r)| r.0.as_str());
    let approved_by = body
        .approved_by
        .filter(|s| !s.trim().is_empty())
        .map(|_| user.name.clone());
    let ctx = json!({
        "actor": user.name,
        "permissions": actor.permissions,
        "approved_by": approved_by,
        "approval_note": body.approval_note,
    });
    let req = SkillExecuteRequest {
        input: body.input,
        config: body.config,
        context: Some(ctx),
    };
    let result = state
        .ai
        .execute_skill_with_context(&skill_id, &req, Some(&actor), rid)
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
    Ok(Json(SkillRunResult::from(result)))
}
