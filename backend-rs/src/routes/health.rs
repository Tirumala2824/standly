use axum::{extract::State, http::StatusCode, response::IntoResponse, routing::get, Json, Router};
use serde_json::json;

use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/health", get(health))
        .route("/api/ready", get(ready))
}

async fn health(State(state): State<AppState>) -> impl IntoResponse {
    Json(json!({
        "status": "ok",
        "service": "standly-api",
        "mode": state.config.mode.as_str(),
    }))
}

async fn ready(State(state): State<AppState>) -> impl IntoResponse {
    let db_ok = sqlx::query_scalar::<_, i64>("SELECT 1")
        .fetch_one(&state.pool)
        .await
        .is_ok();
    let ai_ok = state.ai.health_check().await;

    let status = if db_ok && ai_ok {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    };

    (
        status,
        Json(json!({
            "status": if db_ok && ai_ok { "ready" } else { "degraded" },
            "checks": {
                "database": if db_ok { "ok" } else { "error" },
                "ai_service": if ai_ok { "ok" } else { "unreachable" },
            },
            "mode": state.config.mode.as_str(),
        })),
    )
}
