use axum::{
    extract::{Path, State},
    http::StatusCode,
    routing::{get, patch, post},
    Json, Router,
};
use standly_domain::{CreateEmployeeRequest, Employee, EmployeeCallSummary, UpdateEmployeeRequest};

use crate::auth::rbac::ApiAuthUser;
use crate::error::AppResult;
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/employees", get(list_employees).post(create_employee))
        .route("/api/employees/:emp_id", patch(edit_employee))
        .route("/api/employees/:emp_id/calls", get(employee_calls))
        .route("/api/employees/:emp_id/skip-today", post(skip_today))
}

async fn create_employee(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Json(body): Json<CreateEmployeeRequest>,
) -> AppResult<(StatusCode, Json<Employee>)> {
    let now_utc = state.config.now_utc();
    let emp =
        standly_storage::employees::create_employee(&state.pool, &user, body, now_utc).await?;
    Ok((StatusCode::CREATED, Json(emp)))
}

async fn list_employees(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
) -> AppResult<Json<Vec<Employee>>> {
    let now_utc = state.config.now_utc();
    let list = standly_storage::employees::list_employees(&state.pool, &user, now_utc).await?;
    Ok(Json(list))
}

async fn employee_calls(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Path(emp_id): Path<i64>,
) -> AppResult<Json<Vec<EmployeeCallSummary>>> {
    let calls = standly_storage::employees::employee_calls(&state.pool, &user, emp_id).await?;
    Ok(Json(calls))
}

async fn edit_employee(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Path(emp_id): Path<i64>,
    Json(body): Json<UpdateEmployeeRequest>,
) -> AppResult<Json<Employee>> {
    let now_utc = state.config.now_utc();
    let emp = standly_storage::employees::edit_employee(&state.pool, &user, emp_id, body, now_utc)
        .await?;
    Ok(Json(emp))
}

async fn skip_today(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Path(emp_id): Path<i64>,
) -> AppResult<Json<Employee>> {
    let now_utc = state.config.now_utc();
    let emp = standly_storage::employees::skip_today(&state.pool, &user, emp_id, now_utc).await?;
    Ok(Json(emp))
}
