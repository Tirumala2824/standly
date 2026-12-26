use axum::{
    extract::{Path, Query, State},
    routing::get,
    Json, Router,
};
use serde::Deserialize;
use standly_domain::{UpdateCorrection, UpdateCorrectionRequest, UpdateRow};

use crate::auth::rbac::ApiAuthUser;
use crate::error::AppResult;
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/updates", get(list_updates))
        .route(
            "/api/updates/:update_id",
            axum::routing::patch(correct_update),
        )
        .route(
            "/api/updates/:update_id/corrections",
            get(update_corrections),
        )
}

#[derive(Debug, Deserialize)]
struct UpdatesQuery {
    employee_id: Option<i64>,
    date: Option<String>,
}

async fn list_updates(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Query(q): Query<UpdatesQuery>,
) -> AppResult<Json<Vec<UpdateRow>>> {
    let rows = standly_storage::updates::list_updates(
        &state.pool,
        &user,
        q.employee_id,
        q.date.as_deref(),
    )
    .await?;
    Ok(Json(rows))
}

async fn correct_update(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Path(update_id): Path<i64>,
    Json(body): Json<UpdateCorrectionRequest>,
) -> AppResult<Json<UpdateRow>> {
    let updated =
        standly_storage::updates::correct_update(&state.pool, &user, update_id, body).await?;
    Ok(Json(updated))
}

async fn update_corrections(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Path(update_id): Path<i64>,
) -> AppResult<Json<Vec<UpdateCorrection>>> {
    let rows = standly_storage::updates::update_corrections(&state.pool, &user, update_id).await?;
    Ok(Json(rows))
}
