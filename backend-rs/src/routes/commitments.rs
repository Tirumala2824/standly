use axum::{
    extract::{Path, Query, State},
    routing::{get, post},
    Json, Router,
};
use serde::Deserialize;
use standly_domain::{
    Commitment, CommitmentEvent, CommitmentStatusRequest, CommitmentStatusResponse,
    CommitmentVerifiedResponse,
};

use crate::auth::rbac::ApiAuthUser;
use crate::error::AppResult;
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/commitments", get(list_commitments))
        .route(
            "/api/commitments/:commitment_id/events",
            get(commitment_events),
        )
        .route(
            "/api/commitments/:commitment_id/verify",
            post(verify_commitment),
        )
        .route(
            "/api/commitments/:commitment_id/status",
            post(correct_commitment_status),
        )
}

#[derive(Debug, Deserialize)]
struct CommitmentsQuery {
    as_of: Option<String>,
    employee_id: Option<i64>,
    #[serde(default)]
    include_events: bool,
}

async fn list_commitments(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Query(q): Query<CommitmentsQuery>,
) -> AppResult<Json<Vec<Commitment>>> {
    let as_of = q.as_of.unwrap_or_else(|| state.config.today_ist());
    let rows = standly_storage::commitments::list_commitments(
        &state.pool,
        &user,
        &as_of,
        q.employee_id,
        q.include_events,
    )
    .await?;
    Ok(Json(rows))
}

async fn commitment_events(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Path(commitment_id): Path<i64>,
) -> AppResult<Json<Vec<CommitmentEvent>>> {
    let rows =
        standly_storage::commitments::commitment_events(&state.pool, &user, commitment_id).await?;
    Ok(Json(rows))
}

async fn verify_commitment(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Path(commitment_id): Path<i64>,
) -> AppResult<Json<CommitmentVerifiedResponse>> {
    let today = state.config.today_ist();
    let res =
        standly_storage::commitments::verify_commitment(&state.pool, &user, commitment_id, &today)
            .await?;
    Ok(Json(res))
}

async fn correct_commitment_status(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Path(commitment_id): Path<i64>,
    Json(body): Json<CommitmentStatusRequest>,
) -> AppResult<Json<CommitmentStatusResponse>> {
    let today = state.config.today_ist();
    let res = standly_storage::commitments::correct_commitment_status(
        &state.pool,
        &user,
        commitment_id,
        &today,
        body,
    )
    .await?;
    Ok(Json(res))
}
