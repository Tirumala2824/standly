use axum::{
    extract::{Path, State},
    http::StatusCode,
    routing::{get, patch, post},
    Json, Router,
};
use standly_domain::{
    AccountDeactivatedResponse, AccountSingleResponse, AccountsListResponse,
    BulkAccountImportRequest, BulkAccountImportResponse, CreateAccountRequest,
    ResetPasscodeRequest, ResetPasscodeResponse, UpdateAccountRequest,
};

use crate::auth::rbac::ApiAuthUser;
use crate::error::AppResult;
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/accounts", get(list_accounts).post(create_account))
        .route("/api/accounts/import", post(bulk_import_accounts))
        .route(
            "/api/accounts/:account_id",
            patch(update_account).delete(deactivate_account),
        )
        .route(
            "/api/accounts/:account_id/reset-passcode",
            post(reset_passcode),
        )
}

async fn bulk_import_accounts(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Json(body): Json<BulkAccountImportRequest>,
) -> AppResult<(StatusCode, Json<BulkAccountImportResponse>)> {
    let res = standly_storage::accounts::bulk_import_accounts(&state.pool, &user, body).await?;
    let status = if res.dry_run {
        StatusCode::OK
    } else if res.invalid_count > 0 {
        StatusCode::UNPROCESSABLE_ENTITY
    } else {
        StatusCode::CREATED
    };
    Ok((status, Json(res)))
}

async fn list_accounts(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
) -> AppResult<Json<AccountsListResponse>> {
    let accounts = standly_storage::accounts::list_accounts(&state.pool, &user).await?;
    Ok(Json(AccountsListResponse { accounts }))
}

async fn create_account(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Json(body): Json<CreateAccountRequest>,
) -> AppResult<(StatusCode, Json<AccountSingleResponse>)> {
    let account = standly_storage::accounts::create_account(&state.pool, &user, body).await?;
    Ok((StatusCode::CREATED, Json(AccountSingleResponse { account })))
}

async fn update_account(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Path(account_id): Path<String>,
    Json(body): Json<UpdateAccountRequest>,
) -> AppResult<Json<AccountSingleResponse>> {
    let account =
        standly_storage::accounts::update_account(&state.pool, &user, &account_id, body).await?;
    Ok(Json(AccountSingleResponse { account }))
}

async fn deactivate_account(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Path(account_id): Path<String>,
) -> AppResult<Json<AccountDeactivatedResponse>> {
    let res =
        standly_storage::accounts::deactivate_account(&state.pool, &user, &account_id).await?;
    Ok(Json(res))
}

async fn reset_passcode(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Path(account_id): Path<String>,
    Json(body): Json<ResetPasscodeRequest>,
) -> AppResult<Json<ResetPasscodeResponse>> {
    let res = standly_storage::accounts::reset_passcode(
        &state.pool,
        &user,
        &account_id,
        &body.new_passcode,
    )
    .await?;
    Ok(Json(res))
}
