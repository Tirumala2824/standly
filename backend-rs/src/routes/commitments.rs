use axum::{
    extract::{Path, Query, State},
    routing::{get, post},
    Json, Router,
};
use serde::Deserialize;
use standly_domain::{
    Commitment, CommitmentCounts, CommitmentEvent, CommitmentStatusRequest,
    CommitmentStatusResponse, CommitmentVerifiedResponse,
};

use crate::auth::rbac::ApiAuthUser;
use crate::error::AppResult;
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/commitments", get(list_commitments))
        .route("/api/commitments/counts", get(commitment_counts))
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
    view: Option<String>,
    q: Option<String>,
    employee_names: Option<String>,
    done_on: Option<String>,
    #[serde(default)]
    blocked_only: bool,
    status: Option<String>,
    sort: Option<String>,
    limit: Option<usize>,
}

#[derive(Debug, Deserialize)]
struct CommitmentCountsQuery {
    as_of: Option<String>,
    q: Option<String>,
    view: Option<String>,
}

fn parse_csv(raw: Option<&str>) -> Option<Vec<String>> {
    let vals: Vec<String> = raw?
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect();
    if vals.is_empty() {
        None
    } else {
        Some(vals)
    }
}

async fn list_commitments(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Query(q): Query<CommitmentsQuery>,
) -> AppResult<Json<Vec<Commitment>>> {
    let as_of = q.as_of.unwrap_or_else(|| state.config.today_ist());
    let employee_names = parse_csv(q.employee_names.as_deref());
    let statuses = parse_csv(q.status.as_deref())
        .map(|v| v.into_iter().map(|s| s.to_lowercase()).collect::<Vec<_>>());
    let filter = standly_storage::commitments::CommitmentListFilter {
        employee_id: q.employee_id,
        view: q.view.as_deref(),
        q: q.q.as_deref(),
        employee_names: employee_names.as_deref(),
        done_on: q.done_on.as_deref(),
        blocked_only: q.blocked_only,
        statuses: statuses.as_deref(),
        sort: q.sort.as_deref(),
        limit: q.limit,
    };
    let rows = standly_storage::commitments::list_commitments_filtered(
        &state.pool,
        &user,
        &as_of,
        &filter,
        q.include_events,
    )
    .await?;
    Ok(Json(rows))
}

async fn commitment_counts(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Query(q): Query<CommitmentCountsQuery>,
) -> AppResult<Json<CommitmentCounts>> {
    let as_of = q.as_of.unwrap_or_else(|| state.config.today_ist());
    let counts = standly_storage::commitments::commitment_counts(
        &state.pool,
        &user,
        &as_of,
        q.q.as_deref(),
        q.view.as_deref(),
    )
    .await?;
    Ok(Json(counts))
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
