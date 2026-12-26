use axum::{
    extract::{Path, Query, State},
    routing::{get, post},
    Json, Router,
};
use serde::Deserialize;
use standly_domain::{Action, ActionDecisionRequest, ActionDecisionResponse};

use crate::auth::rbac::ApiAuthUser;
use crate::error::AppResult;
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/actions", get(list_actions))
        .route("/api/actions/:action_id/decision", post(decide_action))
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
