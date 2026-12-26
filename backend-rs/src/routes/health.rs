use axum::{extract::State, http::StatusCode, routing::get, Json, Router};
use standly_domain::{HealthResponse, ReadinessChecks, ReadyResponse};

use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/health", get(health))
        .route("/api/ready", get(ready))
}

async fn health(State(state): State<AppState>) -> Json<HealthResponse> {
    Json(HealthResponse {
        status: "ok".into(),
        service: "standly-api".into(),
        mode: state.config.mode.as_str().into(),
    })
}

async fn ready(State(state): State<AppState>) -> (StatusCode, Json<ReadyResponse>) {
    let db_ok = standly_storage::db::health_check(&state.pool).await;
    let ai_ok = state.ai.health_check().await;

    let status = if db_ok && ai_ok {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    };

    (
        status,
        Json(ReadyResponse {
            status: if db_ok && ai_ok { "ready" } else { "degraded" }.into(),
            checks: ReadinessChecks {
                database: if db_ok { "ok" } else { "error" }.into(),
                ai_service: if ai_ok { "ok" } else { "unreachable" }.into(),
            },
            mode: state.config.mode.as_str().into(),
        }),
    )
}
