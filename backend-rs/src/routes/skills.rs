use axum::{
    extract::{Path, State},
    routing::{get, post},
    Json, Router,
};
use standly_domain::{SkillExecuteRequest, SkillListResponse, SkillMetadata, SkillRunResult};

use crate::auth::rbac::ApiAuthUser;
use crate::db::audit_log;
use crate::error::AppResult;
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/skills", get(list_skills))
        .route("/api/skills/:skill_id", get(describe_skill))
        .route("/api/skills/:skill_id/run", post(run_skill))
}

async fn list_skills(
    State(state): State<AppState>,
    _user: ApiAuthUser,
) -> AppResult<Json<SkillListResponse>> {
    let skills = state.ai.list_skills().await?;
    Ok(Json(SkillListResponse { skills }))
}

async fn describe_skill(
    State(state): State<AppState>,
    _user: ApiAuthUser,
    Path(skill_id): Path<String>,
) -> AppResult<Json<SkillMetadata>> {
    let skill = state.ai.describe_skill(&skill_id).await?;
    Ok(Json(skill))
}

async fn run_skill(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Path(skill_id): Path<String>,
    Json(body): Json<SkillExecuteRequest>,
) -> AppResult<Json<SkillRunResult>> {
    user.require_permission("skills:run")?;
    let result = state.ai.execute_skill(&skill_id, &body).await?;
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
