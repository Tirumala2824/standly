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
        .route("/api/skills/:skill_id/run", post(run_skill))
}

async fn list_skills(State(state): State<AppState>, _user: AuthUser) -> AppResult<Json<Value>> {
    let skills = state.ai.list_skills().await?;
    Ok(Json(json!({ "skills": skills })))
}

async fn describe_skill(
    State(state): State<AppState>,
    _user: AuthUser,
    Path(skill_id): Path<String>,
) -> AppResult<Json<Value>> {
    let skill = state.ai.describe_skill(&skill_id).await?;
    Ok(Json(skill))
}

#[derive(Debug, Deserialize)]
struct RunSkillIn {
    #[serde(default)]
    input: Value,
    config: Option<Value>,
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
    let result = state
        .ai
        .execute_skill(&skill_id, input, body.config)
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
