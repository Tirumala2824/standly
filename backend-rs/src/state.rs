use sqlx::SqlitePool;
use std::sync::Arc;

use crate::ai_client::AiServiceClient;
use crate::config::Config;
use crate::connectors::ConnectorRegistry;
use crate::mcp::McpGateway;
use crate::middleware::RateLimiter;

#[derive(Clone)]
pub struct AppState {
    pub pool: SqlitePool,
    pub config: Arc<Config>,
    pub ai: AiServiceClient,
    pub connectors: Arc<ConnectorRegistry>,
    pub mcp: Arc<McpGateway>,
    pub rate_limiter: RateLimiter,
}
