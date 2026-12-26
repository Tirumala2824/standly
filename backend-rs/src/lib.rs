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

    if let Some(ref legacy_key) = cfg.legacy_connector_encryption_key {
        match connectors::crypto::migrate_legacy_connector_secrets(
            &pool,
            &cfg.connector_encryption_key,
            legacy_key,
        )
        .await
        {
            Ok(migrated) if migrated > 0 => {
                tracing::info!(
                    migrated,
                    "re-encrypted legacy connector secrets with STANDLY_CONNECTOR_ENCRYPTION_KEY"
                );
            }
            Ok(_) => {}
            Err(err) => {
                tracing::error!(
                    error = %err,
                    "failed to migrate legacy connector secrets"
                );
                return Err(format!("legacy connector secret migration failed: {err}").into());
            }
        }
    }

    if cfg.is_demo() {
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM employees")
            .fetch_one(&pool)
            .await
            .unwrap_or(0);
        if count == 0 {
            let _ = seed::load_seed_if_exists(&pool, &cfg.seeds_dir, false).await;
        }
    }

    let ai = AiServiceClient::new(cfg.ai_service_url.clone(), cfg.internal_token.clone());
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
