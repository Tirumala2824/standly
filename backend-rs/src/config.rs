use chrono::{DateTime, FixedOffset, NaiveDate, Utc};
use rand::RngCore;
use std::env;
use std::path::PathBuf;

pub const DEFAULT_DEV_INTERNAL_TOKEN: &str = "standly-dev-internal-token";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunMode {
    Local,
    Demo,
    Production,
}

impl RunMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            RunMode::Local => "local",
            RunMode::Demo => "demo",
            RunMode::Production => "production",
        }
    }

    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_lowercase().as_str() {
            "demo" => RunMode::Demo,
            "production" | "prod" => RunMode::Production,
            _ => RunMode::Local,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Config {
    pub mode: RunMode,
    pub bind_addr: String,
    pub db_path: PathBuf,
    pub seeds_dir: PathBuf,
    pub ai_service_url: String,
    pub internal_token: String,
    pub session_secret: String,
    pub connector_encryption_key: String,
    pub bolna_webhook_secret: Option<String>,
    pub bolna_webhook_allowed_ips: Vec<String>,
    pub bolna_api_key: Option<String>,
    pub bolna_base_url: String,
    pub bolna_agent_id: Option<String>,
    pub bolna_from_number: Option<String>,
    pub calling_window: String,
    pub demo_now: Option<DateTime<FixedOffset>>,
    pub transcript_retention_days: i64,
    pub cors_origins: Vec<String>,
    pub proxy_hops: usize,
    pub session_ttl_seconds: i64,
    pub login_rate_limit_per_min: u32,
    pub webhook_rate_limit_per_min: u32,
    pub mcp_stdio_allowlist: Vec<String>,
    pub mcp_default_timeout_ms: u64,
    pub mcp_max_timeout_ms: u64,
    pub mcp_stdio_max_memory_mb: u64,
    pub mcp_require_approval_writes: bool,
    pub request_timeout_secs: u64,
    pub max_body_bytes: usize,
    pub max_large_body_bytes: usize,
    pub ai_connect_timeout_ms: u64,
    pub ai_request_timeout_ms: u64,
    pub ai_max_retries: u32,
    pub ai_cb_failure_threshold: u32,
    pub ai_cb_open_secs: u64,
}

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("production startup check failed: {0}")]
    InsecureProductionConfig(String),
}

impl Config {
    pub fn from_env() -> Result<Self, ConfigError> {
        let mode = RunMode::parse(&env::var("STANDLY_MODE").unwrap_or_else(|_| "local".into()));
        let bind_addr = env::var("STANDLY_BIND_ADDR").unwrap_or_else(|_| "0.0.0.0:8000".into());
        let db_path =
            PathBuf::from(env::var("STANDLY_DB_PATH").unwrap_or_else(|_| "data/standly.db".into()));
        let seeds_dir =
            PathBuf::from(env::var("STANDLY_SEEDS_DIR").unwrap_or_else(|_| "../seeds".into()));
        let ai_service_url =
            env::var("STANDLY_AI_SERVICE_URL").unwrap_or_else(|_| "http://localhost:8001".into());
        let internal_token_env = env::var("STANDLY_INTERNAL_TOKEN")
            .ok()
            .filter(|s| !s.is_empty());
        let session_secret_env = env::var("STANDLY_SESSION_SECRET")
            .ok()
            .filter(|s| !s.is_empty());
        let connector_encryption_key_env = env::var("STANDLY_CONNECTOR_ENCRYPTION_KEY")
            .ok()
            .filter(|s| !s.is_empty());
        let bolna_webhook_secret = env::var("BOLNA_WEBHOOK_SECRET")
            .ok()
            .filter(|s| !s.is_empty());

        let demo_now = env::var("STANDLY_DEMO_NOW")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .and_then(|s| DateTime::parse_from_rfc3339(s.trim()).ok());

        let cors_origins = env::var("CORS_ORIGINS")
            .unwrap_or_else(|_| "http://localhost:3000,http://localhost:3010".into())
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();

        let bolna_webhook_allowed_ips = env::var("BOLNA_WEBHOOK_ALLOWED_IPS")
            .unwrap_or_default()
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();

        let mcp_stdio_allowlist = env::var("STANDLY_MCP_STDIO_ALLOWLIST")
            .unwrap_or_default()
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();

        let mcp_default_timeout_ms = env::var("STANDLY_MCP_DEFAULT_TIMEOUT_MS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(15_000);
        let mcp_max_timeout_ms = env::var("STANDLY_MCP_MAX_TIMEOUT_MS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(60_000);
        let mcp_stdio_max_memory_mb = env::var("STANDLY_MCP_STDIO_MAX_MEMORY_MB")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(256);
        let mcp_require_approval_writes = env::var("STANDLY_MCP_REQUIRE_APPROVAL_WRITES")
            .ok()
            .map(|v| !matches!(v.trim().to_lowercase().as_str(), "0" | "false" | "no"))
            .unwrap_or(true);

        let request_timeout_secs = env::var("STANDLY_REQUEST_TIMEOUT_SECS")
            .ok()
            .and_then(|v| v.parse().ok())
            .filter(|&v| v > 0)
            .unwrap_or(25);
        let max_body_bytes = env::var("STANDLY_MAX_BODY_BYTES")
            .ok()
            .and_then(|v| v.parse().ok())
            .filter(|&v| v > 0)
            .unwrap_or(256 * 1024);
        let max_large_body_bytes = env::var("STANDLY_MAX_LARGE_BODY_BYTES")
            .ok()
            .and_then(|v| v.parse().ok())
            .filter(|&v| v > 0)
            .unwrap_or(2 * 1024 * 1024);
        let ai_connect_timeout_ms = env::var("STANDLY_AI_CONNECT_TIMEOUT_MS")
            .ok()
            .and_then(|v| v.parse().ok())
            .filter(|&v| v > 0)
            .unwrap_or(2_000);
        let ai_request_timeout_ms = env::var("STANDLY_AI_REQUEST_TIMEOUT_MS")
            .ok()
            .and_then(|v| v.parse().ok())
            .filter(|&v| v > 0)
            .unwrap_or(10_000);
        let ai_max_retries = env::var("STANDLY_AI_MAX_RETRIES")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(2);
        let ai_cb_failure_threshold = env::var("STANDLY_AI_CB_FAILURE_THRESHOLD")
            .ok()
            .and_then(|v| v.parse().ok())
            .filter(|&v| v > 0)
            .unwrap_or(3);
        let ai_cb_open_secs = env::var("STANDLY_AI_CB_OPEN_SECS")
            .ok()
            .and_then(|v| v.parse().ok())
            .filter(|&v| v > 0)
            .unwrap_or(30);

        let cfg = Self {
            mode: mode.clone(),
            bind_addr,
            db_path,
            seeds_dir,
            ai_service_url,
            internal_token: internal_token_env
                .clone()
                .unwrap_or_else(|| DEFAULT_DEV_INTERNAL_TOKEN.to_string()),
            session_secret: session_secret_env.clone().unwrap_or_else(random_hex_32),
            connector_encryption_key: connector_encryption_key_env
                .clone()
                .unwrap_or_else(random_hex_32),
            bolna_webhook_secret: bolna_webhook_secret.clone(),
            bolna_webhook_allowed_ips,
            bolna_api_key: env::var("BOLNA_API_KEY").ok().filter(|s| !s.is_empty()),
            bolna_base_url: env::var("BOLNA_BASE_URL")
                .unwrap_or_else(|_| "https://api.bolna.ai".into()),
            bolna_agent_id: env::var("BOLNA_AGENT_ID").ok().filter(|s| !s.is_empty()),
            bolna_from_number: env::var("BOLNA_FROM_NUMBER").ok().filter(|s| !s.is_empty()),
            calling_window: env::var("CALLING_WINDOW").unwrap_or_else(|_| "10:00-18:00".into()),
            demo_now,
            transcript_retention_days: env::var("STANDLY_TRANSCRIPT_RETENTION_DAYS")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(30),
            cors_origins,
            proxy_hops: env::var("STANDLY_PROXY_HOPS")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(0),
            session_ttl_seconds: env::var("STANDLY_SESSION_TTL_SECONDS")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(60 * 60 * 12),
            login_rate_limit_per_min: env::var("STANDLY_LOGIN_RATE_LIMIT")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(20),
            webhook_rate_limit_per_min: env::var("STANDLY_WEBHOOK_RATE_LIMIT")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(120),
            mcp_stdio_allowlist,
            mcp_default_timeout_ms,
            mcp_max_timeout_ms,
            mcp_stdio_max_memory_mb,
            mcp_require_approval_writes,
            request_timeout_secs,
            max_body_bytes,
            max_large_body_bytes,
            ai_connect_timeout_ms,
            ai_request_timeout_ms,
            ai_max_retries,
            ai_cb_failure_threshold,
            ai_cb_open_secs,
        };

        cfg.validate_production(
            session_secret_env.as_deref(),
            bolna_webhook_secret.as_deref(),
            internal_token_env.as_deref(),
            connector_encryption_key_env.as_deref(),
        )?;
        Ok(cfg)
    }

    pub fn validate_production(
        &self,
        session_secret: Option<&str>,
        webhook_secret: Option<&str>,
        internal_token: Option<&str>,
        connector_encryption_key: Option<&str>,
    ) -> Result<(), ConfigError> {
        if self.mode != RunMode::Production {
            return Ok(());
        }
        let mut issues = Vec::new();
        if session_secret.map(|s| s.len() < 32).unwrap_or(true) {
            issues.push("STANDLY_SESSION_SECRET must be set (>= 32 chars)");
        }
        if connector_encryption_key
            .map(|s| s.len() < 32)
            .unwrap_or(true)
        {
            issues.push("STANDLY_CONNECTOR_ENCRYPTION_KEY must be set (>= 32 chars)");
        }
        if webhook_secret.map(|s| s.len() < 16).unwrap_or(true) {
            issues.push("BOLNA_WEBHOOK_SECRET must be set (>= 16 chars)");
        }
        if internal_token
            .map(|s| s.len() < 16 || s == DEFAULT_DEV_INTERNAL_TOKEN)
            .unwrap_or(true)
        {
            issues.push("STANDLY_INTERNAL_TOKEN must be set (>= 16 chars, non-default)");
        }
        if !issues.is_empty() {
            return Err(ConfigError::InsecureProductionConfig(issues.join("; ")));
        }
        Ok(())
    }

    pub fn is_demo(&self) -> bool {
        self.mode == RunMode::Demo
    }

    pub fn is_production(&self) -> bool {
        self.mode == RunMode::Production
    }

    pub fn bolna_live(&self) -> bool {
        self.bolna_api_key.is_some() && !self.is_demo()
    }

    pub fn now_ist(&self) -> DateTime<FixedOffset> {
        let ist = FixedOffset::east_opt(5 * 3600 + 30 * 60).expect("valid IST offset");
        if self.is_demo() {
            if let Some(pinned) = self.demo_now {
                return pinned.with_timezone(&ist);
            }
        }
        Utc::now().with_timezone(&ist)
    }

    pub fn today_ist(&self) -> String {
        self.now_ist().date_naive().format("%Y-%m-%d").to_string()
    }

    pub fn today_naive(&self) -> NaiveDate {
        self.now_ist().date_naive()
    }
}

pub fn random_hex_32() -> String {
    let mut bytes = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut bytes);
    hex::encode(bytes)
}
