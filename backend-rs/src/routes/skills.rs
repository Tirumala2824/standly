use axum::{
    extract::{Extension, Path, State},
    routing::{get, post},
    Json, Router,
};
use standly_domain::{SkillExecuteRequest, SkillListResponse, SkillMetadata, SkillRunResult};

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
        .route("/api/skills/:skill_id/run", post(run_skill))
}

async fn list_skills(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    request_id: Option<Extension<RequestId>>,
) -> AppResult<Json<SkillListResponse>> {
    let actor = ActorContext::from_user(&user);
    let rid = request_id.as_ref().map(|Extension(r)| r.0.as_str());
    let skills = state
        .ai
        .list_skills_with_context(Some(&actor), rid)
        .await?;
    Ok(Json(SkillListResponse { skills }))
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

async fn run_skill(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    request_id: Option<Extension<RequestId>>,
    Path(skill_id): Path<String>,
    Json(body): Json<SkillExecuteRequest>,
) -> AppResult<Json<SkillRunResult>> {
    user.require_permission("skills:run")?;
    validate_skill_id(&skill_id)?;
    let actor = ActorContext::from_user(&user);
    let rid = request_id.as_ref().map(|Extension(r)| r.0.as_str());
    let result = state
        .ai
        .execute_skill_with_context(&skill_id, &body, Some(&actor), rid)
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
