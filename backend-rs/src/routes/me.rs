use axum::{
    extract::State,
    http::StatusCode,
    routing::{get, post},
    Json, Router,
};
use standly_domain::{
    CheckInRequest, ConsentRequest, ConsentResponse, DeletionRequestResponse, SelfRecordResponse,
    SkipTodayResponse, UpdateRow,
};

use crate::auth::rbac::ApiAuthUser;
use crate::error::AppResult;
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/me", get(my_record))
        .route("/api/me/check-in", post(my_check_in))
        .route("/api/me/consent", post(my_consent))
        .route("/api/me/skip-today", post(my_skip_today))
        .route("/api/me/export", get(my_export))
        .route("/api/me/deletion-request", post(my_deletion_request))
}

async fn my_record(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
) -> AppResult<Json<SelfRecordResponse>> {
    let today = state.config.today_ist();
    Ok(Json(
        standly_storage::me::build_self_record(&state.pool, &user, &today, None).await?,
    ))
}

async fn my_check_in(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Json(body): Json<CheckInRequest>,
) -> AppResult<(StatusCode, Json<UpdateRow>)> {
    let today = state.config.today_ist();
    let created =
        standly_storage::me::submit_text_checkin(&state.pool, &user, &today, body).await?;
    Ok((StatusCode::CREATED, Json(created)))
}

async fn my_consent(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Json(body): Json<ConsentRequest>,
) -> AppResult<Json<ConsentResponse>> {
    let consent = standly_storage::me::set_self_consent(&state.pool, &user, body.consent).await?;
    Ok(Json(ConsentResponse { consent }))
}

async fn my_skip_today(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
) -> AppResult<Json<SkipTodayResponse>> {
    let today = state.config.today_ist();
    let skip_date = standly_storage::me::self_skip_today(&state.pool, &user, &today).await?;
    Ok(Json(SkipTodayResponse { skip_date }))
}

async fn my_export(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
) -> AppResult<Json<SelfRecordResponse>> {
    let today = state.config.today_ist();
    let exported_at = Some(state.config.now_ist().to_rfc3339());
    Ok(Json(
        standly_storage::me::build_self_record(&state.pool, &user, &today, exported_at).await?,
    ))
}

async fn my_deletion_request(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
) -> AppResult<(StatusCode, Json<DeletionRequestResponse>)> {
    standly_storage::me::request_self_deletion(&state.pool, &user).await?;
    Ok((
        StatusCode::ACCEPTED,
        Json(DeletionRequestResponse {
            status: "requested".into(),
            detail: "An administrator will action this request. Nothing has been deleted yet."
                .into(),
        }),
    ))
}
