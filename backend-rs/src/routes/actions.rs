use axum::{
    extract::{Path, Query, State},
    routing::{get, post},
    Json, Router,
};
use serde::Deserialize;
use standly_domain::{Action, ActionCounts, ActionDecisionRequest, ActionDecisionResponse};

use crate::auth::rbac::ApiAuthUser;
use crate::error::AppResult;
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/actions", get(list_actions))
        .route("/api/actions/counts", get(action_counts))
        .route("/api/actions/:action_id/decision", post(decide_action))
}

#[derive(Debug, Deserialize)]
struct ActionsQuery {
    state: Option<String>,
    exclude_state: Option<String>,
    limit: Option<usize>,
}

async fn list_actions(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Query(q): Query<ActionsQuery>,
) -> AppResult<Json<Vec<Action>>> {
    let filter = standly_storage::actions::ActionListFilter {
        state: q.state.as_deref(),
        exclude_state: q.exclude_state.as_deref(),
        limit: q.limit,
    };
    let rows = standly_storage::actions::list_actions_filtered(&state.pool, &user, &filter).await?;
    Ok(Json(rows))
}

async fn action_counts(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
) -> AppResult<Json<ActionCounts>> {
    let counts = standly_storage::actions::action_counts(&state.pool, &user).await?;
    Ok(Json(counts))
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
