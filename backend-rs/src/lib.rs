pub mod ai_client;
pub mod auth;
pub mod config;
pub mod connectors;
pub mod db;
pub mod error;
pub mod mcp;
pub mod middleware;
pub mod openapi;
pub mod routes;
pub mod seed;
pub mod state;
pub mod voice;

use std::sync::Arc;

use ai_client::AiServiceClient;
use config::Config;
use connectors::ConnectorRegistry;
use mcp::McpGateway;
use middleware::RateLimiter;
use state::AppState;

pub async fn build_app(
    cfg: Config,
) -> Result<(axum::Router, AppState), Box<dyn std::error::Error>> {
    let pool = db::init_pool(&cfg.db_path).await?;
    auth::rbac::seed_rbac_defaults(&pool, cfg.is_production()).await?;

    if cfg.is_demo() {
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM employees")
            .fetch_one(&pool)
            .await
            .unwrap_or(0);
        if count == 0 {
            let _ = seed::load_seed_if_exists(&pool, &cfg.seeds_dir, false).await;
        }
    }

    let ai = AiServiceClient::with_config(
        cfg.ai_service_url.clone(),
        cfg.internal_token.clone(),
        ai_client::AiClientConfig {
            connect_timeout: std::time::Duration::from_millis(cfg.ai_connect_timeout_ms),
            request_timeout: std::time::Duration::from_millis(cfg.ai_request_timeout_ms),
            max_retries: cfg.ai_max_retries,
            cb_failure_threshold: cfg.ai_cb_failure_threshold,
            cb_open_duration: std::time::Duration::from_secs(cfg.ai_cb_open_secs),
        },
    );
    let state = AppState {
        pool,
        config: Arc::new(cfg),
        ai,
        connectors: Arc::new(ConnectorRegistry::with_builtins()),
        mcp: Arc::new(McpGateway::new()),
        rate_limiter: RateLimiter::new(),
    };

    let router = routes::build_router(state.clone());
    Ok((router, state))
}
