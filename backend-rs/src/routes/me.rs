use axum::{
    extract::State,
    http::StatusCode,
    routing::{get, patch, post, put},
    Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::Row;
use standly_domain::{
    AppError, ConsentRequest, ConsentResponse, DeletionRequestResponse, OooRangeResponse,
    SelfEmployeeProfile, SelfRecordResponse, SetOooRequest, SkipClearedResponse, SkipTodayResponse,
    UpdateSelfPreferencesRequest,
};

use crate::auth::rbac::ApiAuthUser;
use crate::db::audit_log;
use crate::error::AppResult;
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/me", get(my_record))
        .route("/api/me/check-in", post(my_check_in))
        .route("/api/me/consent", post(my_consent))
        .route("/api/me/preferences", patch(my_preferences))
        .route(
            "/api/me/skip-today",
            post(my_skip_today).delete(my_unskip_today),
        )
        .route("/api/me/ooo", put(my_set_ooo).delete(my_clear_ooo))
        .route("/api/me/export", get(my_export))
        .route("/api/me/deletion-request", post(my_deletion_request))
}

async fn my_record(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
) -> AppResult<Json<SelfRecordResponse>> {
    let now_utc = state.config.now_utc();
    Ok(Json(
        standly_storage::me::build_self_record(&state.pool, &user, now_utc, None).await?,
    ))
}

#[derive(Debug, Deserialize)]
struct CheckInIn {
    yesterday_update: String,
    today_plan: String,
    #[serde(default)]
    blockers: Vec<String>,
    call_id: Option<i64>,
    previous_commitment_status: Option<String>,
}

async fn my_check_in(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Json(body): Json<CheckInIn>,
) -> AppResult<(StatusCode, Json<Value>)> {
    let emp = sqlx::query("SELECT id, name, timezone FROM employees WHERE lower(name) = lower(?)")
        .bind(&user.name)
        .fetch_optional(&state.pool)
        .await?
        .ok_or_else(|| AppError::NotFound("No engineer record is linked to this account".into()))?;
    let emp_id: i64 = emp.get("id");
    let emp_name: String = emp.get("name");
    let emp_tz: String = emp.get("timezone");
    let today = state.config.today_in_tz(&emp_tz);

    let yesterday = body.yesterday_update.trim().to_string();
    let today_plan = body.today_plan.trim().to_string();
    if yesterday.is_empty() {
        return Err(AppError::Unprocessable("yesterday_update is required".into()).into());
    }
    if today_plan.is_empty() {
        return Err(AppError::Unprocessable("today_plan is required".into()).into());
    }

    let blockers: Vec<String> = body
        .blockers
        .into_iter()
        .map(|b| b.trim().to_string())
        .filter(|b| !b.is_empty())
        .collect();

    let prev_status = body
        .previous_commitment_status
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("unknown");
    if !matches!(
        prev_status,
        "completed" | "partially_completed" | "not_completed" | "unknown"
    ) {
        return Err(AppError::Unprocessable(
            "previous_commitment_status must be completed, partially_completed, not_completed, or unknown".into(),
        ).into());
    }

    let existing = sqlx::query(
        "SELECT id, extraction_method FROM updates WHERE employee_id = ? AND update_date = ? LIMIT 1",
    )
    .bind(emp_id)
    .bind(&today)
    .fetch_optional(&state.pool)
    .await?;
    if let Some(row) = existing {
        let existing_id: i64 = row.get("id");
        let method: String = row.get("extraction_method");
        let detail = if method == "text_checkin" {
            format!(
                "You already submitted a text check-in for today (update #{existing_id}). Edit it via PATCH /api/updates/{existing_id}."
            )
        } else {
            format!(
                "A completed voice standup update already exists for today (update #{existing_id}). Edit it via PATCH /api/updates/{existing_id}."
            )
        };
        return Err(AppError::Conflict(detail).into());
    }

    if let Some(cid) = body.call_id {
        let call_owner: Option<i64> =
            sqlx::query_scalar("SELECT employee_id FROM calls WHERE id = ?")
                .bind(cid)
                .fetch_optional(&state.pool)
                .await?;
        match call_owner {
            None => return Err(AppError::NotFound(format!("call #{cid} not found")).into()),
            Some(owner_id) if owner_id != emp_id => {
                return Err(AppError::Forbidden(format!(
                    "Forbidden: call #{cid} does not belong to you"
                ))
                .into());
            }
            Some(_) => {}
        }
    }

    let blockers_json = serde_json::to_string(&blockers).unwrap_or_else(|_| "[]".into());
    let res = sqlx::query(
        "INSERT INTO updates (
            employee_id, call_id, update_date, yesterday_update, previous_commitment_status,
            today_plan, blockers, dependencies, uncertain_dependencies, extraction_method
         ) VALUES (?, ?, ?, ?, ?, ?, ?, '[]', '[]', 'text_checkin')",
    )
    .bind(emp_id)
    .bind(body.call_id)
    .bind(&today)
    .bind(&yesterday)
    .bind(prev_status)
    .bind(&today_plan)
    .bind(&blockers_json)
    .execute(&state.pool)
    .await?;

    let update_id = res.last_insert_rowid();
    let uid_str = update_id.to_string();
    let detail = body
        .call_id
        .map(|cid| format!("self-service text check-in for call #{cid}"))
        .unwrap_or_else(|| "self-service text check-in".to_string());
    audit_log(
        &state.pool,
        &user.name,
        "text_checkin_submitted",
        "update",
        Some(&uid_str),
        Some(&detail),
    )
    .await;

    Ok((
        StatusCode::CREATED,
        Json(json!({
            "id": update_id,
            "employee_id": emp_id,
            "employee_name": emp_name,
            "call_id": body.call_id,
            "update_date": today,
            "yesterday_update": yesterday,
            "previous_commitment_status": prev_status,
            "today_plan": today_plan,
            "blockers": blockers,
            "dependencies": [],
            "uncertain_dependencies": [],
            "extraction_method": "text_checkin",
            "corrected": false,
        })),
    ))
}

async fn my_consent(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Json(body): Json<ConsentRequest>,
) -> AppResult<Json<ConsentResponse>> {
    let consent = standly_storage::me::set_self_consent(&state.pool, &user, body.consent).await?;
    Ok(Json(ConsentResponse { consent }))
}

async fn my_preferences(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Json(body): Json<UpdateSelfPreferencesRequest>,
) -> AppResult<Json<SelfEmployeeProfile>> {
    let now_utc = state.config.now_utc();
    let profile =
        standly_storage::me::update_self_preferences(&state.pool, &user, body, now_utc).await?;
    Ok(Json(profile))
}

async fn my_skip_today(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
) -> AppResult<Json<SkipTodayResponse>> {
    let now_utc = state.config.now_utc();
    let skip_date = standly_storage::me::self_skip_today(&state.pool, &user, now_utc).await?;
    Ok(Json(SkipTodayResponse { skip_date }))
}

async fn my_unskip_today(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
) -> AppResult<Json<SkipClearedResponse>> {
    let res = standly_storage::me::self_unskip_today(&state.pool, &user).await?;
    Ok(Json(res))
}

async fn my_set_ooo(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Json(body): Json<SetOooRequest>,
) -> AppResult<Json<OooRangeResponse>> {
    let now_utc = state.config.now_utc();
    let res = standly_storage::me::set_self_ooo(&state.pool, &user, body, now_utc).await?;
    Ok(Json(res))
}

async fn my_clear_ooo(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
) -> AppResult<Json<OooRangeResponse>> {
    let res = standly_storage::me::clear_self_ooo(&state.pool, &user).await?;
    Ok(Json(res))
}

async fn my_export(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
) -> AppResult<Json<SelfRecordResponse>> {
    let now_utc = state.config.now_utc();
    let exported_at = Some(now_utc.to_rfc3339());
    Ok(Json(
        standly_storage::me::build_self_record(&state.pool, &user, now_utc, exported_at).await?,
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
