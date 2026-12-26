use axum::{
    extract::{Path, Query, State},
    routing::{get, post},
    Json, Router,
};
use serde::Deserialize;
use standly_domain::{
    Action, ActionDecisionRequest, ActionDecisionResponse, BatchActionDecisionRequest,
    BatchActionDecisionResponse, BatchActionRevertRequest,
};

use crate::auth::rbac::ApiAuthUser;
use crate::error::AppResult;
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/actions", get(list_actions))
        .route("/api/actions/batch-decision", post(batch_decide_actions))
        .route("/api/actions/batch-revert", post(batch_revert_actions))
        .route("/api/actions/:action_id/decision", post(decide_action))
        .route("/api/actions/:action_id/revert", post(revert_action))
}

#[derive(Debug, Deserialize)]
struct ActionsQuery {
    state: Option<String>,
}

async fn list_actions(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Query(q): Query<ActionsQuery>,
) -> AppResult<Json<Vec<Action>>> {
    let rows =
        standly_storage::actions::list_actions(&state.pool, &user, q.state.as_deref()).await?;
    Ok(Json(rows))
}

async fn decide_action(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Path(action_id): Path<i64>,
    Json(body): Json<ActionDecisionRequest>,
) -> AppResult<Json<ActionDecisionResponse>> {
    let res = standly_storage::actions::decide_action(&state.pool, &user, action_id, body).await?;
    Ok(Json(res))
}

async fn batch_decide_actions(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Json(body): Json<BatchActionDecisionRequest>,
) -> AppResult<Json<BatchActionDecisionResponse>> {
    let res = standly_storage::actions::batch_decide_actions(&state.pool, &user, body).await?;
    Ok(Json(res))
}

async fn revert_action(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Path(action_id): Path<i64>,
) -> AppResult<Json<ActionDecisionResponse>> {
    let res = standly_storage::actions::revert_action(&state.pool, &user, action_id).await?;
    Ok(Json(res))
}

async fn batch_revert_actions(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Json(body): Json<BatchActionRevertRequest>,
) -> AppResult<Json<BatchActionDecisionResponse>> {
    let res = standly_storage::actions::batch_revert_actions(&state.pool, &user, body).await?;
    Ok(Json(res))
}
