use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    routing::{get, post},
    Json, Router,
};
use serde::Deserialize;
use standly_domain::{
    AppError, CallContextPreviewResponse, CallDetail, CallInitiateRequest, CallInitiateResponse,
    CallRecord, CallsSyncResponse,
};

use crate::auth::rbac::{self, ApiAuthUser};
use crate::error::AppResult;
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/calls", get(history))
        .route("/api/calls/initiate", post(initiate))
        .route("/api/calls/sync", post(sync_calls))
        .route("/api/calls/context/:employee_id", get(context_preview))
        .route("/api/calls/:call_id", get(call_detail))
}

async fn initiate(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Json(body): Json<CallInitiateRequest>,
) -> AppResult<(StatusCode, Json<CallInitiateResponse>)> {
    let today = state.config.today_ist();
    let now_ist = state.config.now_ist();
    let res = standly_storage::calls::initiate_call(
        &state.pool,
        &user,
        body.employee_id,
        &today,
        now_ist,
    )
    .await?;
    Ok((StatusCode::CREATED, Json(res)))
}

#[derive(Debug, Deserialize)]
struct CallsQuery {
    date: Option<String>,
}

async fn history(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Query(q): Query<CallsQuery>,
) -> AppResult<Json<Vec<CallRecord>>> {
    let today = state.config.today_ist();
    let rows =
        standly_storage::calls::list_calls(&state.pool, &user, q.date.as_deref(), &today).await?;
    Ok(Json(rows))
}

async fn sync_calls(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
) -> AppResult<Json<CallsSyncResponse>> {
    let _ = standly_storage::calls::require_call_read(&user)?;
    Ok(Json(CallsSyncResponse {
        synced: 0,
        updated: 0,
        results: vec![],
        mode: if state.config.bolna_live() {
            "live"
        } else {
            "simulated"
        }
        .into(),
    }))
}

async fn context_preview(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Path(employee_id): Path<i64>,
) -> AppResult<Json<CallContextPreviewResponse>> {
    user.require_permission("calls:initiate")?;
    let dir = rbac::build_directory(&state.pool, &user).await?;
    if !dir.allowed_backend_ids.contains(&employee_id) {
        return Err(AppError::NotFound("employee not found".into()).into());
    }
    let user_data = standly_storage::calls::build_call_context(&state.pool, employee_id).await?;
    Ok(Json(CallContextPreviewResponse {
        as_of: state.config.today_ist(),
        live: state.config.bolna_live(),
        user_data,
    }))
}

async fn call_detail(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Path(call_id): Path<i64>,
) -> AppResult<Json<CallDetail>> {
    let detail = standly_storage::calls::get_call_detail(&state.pool, &user, call_id).await?;
    Ok(Json(detail))
}
