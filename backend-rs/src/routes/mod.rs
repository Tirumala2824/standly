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
    extract::DefaultBodyLimit,
    http::{header, HeaderValue, Method, StatusCode},
    middleware as axum_mw,
    response::{IntoResponse, Response},
    Json, Router,
};
use std::any::Any;
use std::time::Duration;
use tower_http::{
    catch_panic::CatchPanicLayer, cors::CorsLayer, limit::RequestBodyLimitLayer,
    timeout::TimeoutLayer,
};

use crate::error::ErrorEnvelope;
use crate::middleware::{
    csrf_middleware, observability_and_security_headers, rate_limit_middleware,
};
use crate::state::AppState;

fn log_ai_fallback(operation: &str, error: &standly_domain::AppError) {
    let code = error.status_code_and_name().1;
    tracing::warn!(operation, code, "AI service fallback");
}

fn handle_panic(err: Box<dyn Any + Send + 'static>) -> Response {
    let detail = if let Some(s) = err.downcast_ref::<String>() {
        s.as_str()
    } else if let Some(s) = err.downcast_ref::<&str>() {
        s
    } else {
        "unknown panic payload"
    };
    tracing::error!(panic = %detail, "handler panicked");
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(ErrorEnvelope {
            detail: "Internal server error".into(),
            code: "internal_error".into(),
        }),
    )
        .into_response()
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

    let standard_body_limit = state.config.max_body_bytes;
    let large_body_limit = state.config.max_large_body_bytes;
    let request_timeout = Duration::from_secs(state.config.request_timeout_secs.max(1));

    let standard_routes = Router::new()
        .merge(health::router())
        .merge(auth::router())
        .merge(accounts::router())
        .merge(rbac::router())
        .merge(connectors::router())
        .merge(employees::router())
        .merge(calls::router())
        .merge(me::router())
        .merge(demo::router())
        .merge(updates::router())
        .merge(commitments::router())
        .merge(insights::router())
        .merge(actions::router())
        .merge(promises::router())
        .merge(reports::router())
        .layer(DefaultBodyLimit::max(standard_body_limit))
        .layer(RequestBodyLimitLayer::new(standard_body_limit));

    let large_payload_routes = Router::new()
        .merge(webhooks::router())
        .merge(voice::router())
        .merge(skills::router())
        .merge(plugins::router())
        .merge(mcp::router())
        .layer(DefaultBodyLimit::max(large_body_limit))
        .layer(RequestBodyLimitLayer::new(large_body_limit));

    Router::new()
        .merge(standard_routes)
        .merge(large_payload_routes)
        .layer(axum_mw::from_fn(csrf_middleware))
        .layer(axum_mw::from_fn_with_state(
            state.clone(),
            rate_limit_middleware,
        ))
        .layer(TimeoutLayer::new(request_timeout))
        .layer(CatchPanicLayer::custom(handle_panic))
        .layer(cors)
        .layer(axum_mw::from_fn(observability_and_security_headers))
        .with_state(state)
}
