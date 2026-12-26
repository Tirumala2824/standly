use axum::{
    extract::{Path, Query, State},
    routing::{get, post},
    Json, Router,
};
use serde::Deserialize;
use standly_domain::{PromiseRow, PromiseStateRequest, PromiseStateResponse};

use crate::auth::rbac::ApiAuthUser;
use crate::error::AppResult;
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/promises", get(list_promises))
        .route("/api/promises/:promise_id/state", post(set_promise_state))
}

#[derive(Debug, Deserialize)]
struct AsOfQuery {
    as_of: Option<String>,
}

async fn list_promises(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Query(q): Query<AsOfQuery>,
) -> AppResult<Json<Vec<PromiseRow>>> {
    let as_of = q.as_of.unwrap_or_else(|| state.config.today_ist());
    let rows = standly_storage::promises::list_promises(&state.pool, &user, &as_of).await?;
    Ok(Json(rows))
}

async fn set_promise_state(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Path(promise_id): Path<i64>,
    Json(body): Json<PromiseStateRequest>,
) -> AppResult<Json<PromiseStateResponse>> {
    let res =
        standly_storage::promises::set_promise_state(&state.pool, &user, promise_id, body).await?;
    Ok(Json(res))
}
