pub mod accounts;
pub mod actions;
pub mod auth;
pub mod calls;
pub mod commitments;
pub mod connectors;
pub mod demo;
pub mod employees;
pub mod health;
pub mod insights;
pub mod mcp;
pub mod me;
pub mod plugins;
pub mod promises;
pub mod rbac;
pub mod reports;
pub mod skills;
pub mod updates;
pub mod voice;
pub mod webhooks;

use axum::{
    http::{header, HeaderValue, Method},
    middleware as axum_mw, Router,
};
use tower_http::cors::CorsLayer;

use crate::middleware::{
    csrf_middleware, observability_and_security_headers, rate_limit_middleware,
};
use crate::state::AppState;

fn log_ai_fallback(operation: &str, error: &standly_domain::AppError) {
    let code = error.status_code_and_name().1;
    tracing::warn!(operation, code, "AI service fallback");
}

pub fn build_router(state: AppState) -> Router {
    let allowed_origins: Vec<HeaderValue> = state
        .config
        .cors_origins
        .iter()
        .filter_map(|o| HeaderValue::from_str(o).ok())
        .collect();

    let cors = CorsLayer::new()
        .allow_origin(allowed_origins)
        .allow_credentials(true)
        .allow_methods([
            Method::GET,
            Method::POST,
            Method::PATCH,
            Method::PUT,
            Method::DELETE,
            Method::OPTIONS,
        ])
        .allow_headers([
            header::CONTENT_TYPE,
            header::AUTHORIZATION,
            header::ACCEPT,
            header::HeaderName::from_static("x-csrf-token"),
            header::HeaderName::from_static("x-request-id"),
            header::HeaderName::from_static("mcp-session-id"),
        ]);

    Router::new()
        .merge(health::router())
        .merge(auth::router())
        .merge(accounts::router())
        .merge(rbac::router())
        .merge(connectors::router())
        .merge(plugins::router())
        .merge(mcp::router())
        .merge(skills::router())
        .merge(employees::router())
        .merge(calls::router())
        .merge(webhooks::router())
        .merge(me::router())
        .merge(demo::router())
        .merge(updates::router())
        .merge(commitments::router())
        .merge(insights::router())
        .merge(actions::router())
        .merge(promises::router())
        .merge(reports::router())
        .merge(voice::router())
        .layer(axum_mw::from_fn_with_state(state.clone(), csrf_middleware))
        .layer(axum_mw::from_fn_with_state(
            state.clone(),
            rate_limit_middleware,
        ))
        .layer(cors)
        .layer(axum_mw::from_fn(observability_and_security_headers))
        .with_state(state)
}
