use chrono::{DateTime, FixedOffset, NaiveDate, Utc};
use rand::RngCore;
use std::env;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::path::PathBuf;

pub const DEFAULT_DEV_INTERNAL_TOKEN: &str = "standly-dev-internal-token";

/// Canonicalize an IP address by unwrapping IPv4-mapped IPv6 addresses (`::ffff:a.b.c.d`)
/// into their IPv4 representation.
pub fn canonicalize_ip(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v6) => v6
            .to_ipv4_mapped()
            .map(IpAddr::V4)
            .unwrap_or(IpAddr::V6(v6)),
        IpAddr::V4(v4) => IpAddr::V4(v4),
    }
}

/// An IPv4 or IPv6 CIDR range (or single host address when `/prefix` is omitted).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IpCidr {
    network: IpAddr,
    prefix_len: u8,
}

impl IpCidr {
    pub fn parse(raw: &str) -> Result<Self, String> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err("empty CIDR entry".into());
        }
        let (addr_str, prefix_opt) = match trimmed.split_once('/') {
            Some((a, p)) => (a.trim(), Some(p.trim())),
            None => (trimmed, None),
        };
        let ip: IpAddr = addr_str
            .parse()
            .map_err(|_| format!("invalid IP address in CIDR '{trimmed}'"))?;

        match ip {
            IpAddr::V4(v4) => {
                let prefix_len = match prefix_opt {
                    Some(p) => p
                        .parse::<u8>()
                        .ok()
                        .filter(|&n| n <= 32)
                        .ok_or_else(|| format!("invalid IPv4 prefix length in '{trimmed}'"))?,
                    None => 32,
                };
                let mask = if prefix_len == 0 {
                    0u32
                } else {
                    !0u32 << (32 - prefix_len)
                };
                let masked = Ipv4Addr::from(u32::from(v4) & mask);
                Ok(Self {
                    network: IpAddr::V4(masked),
                    prefix_len,
                })
            }
            IpAddr::V6(v6) => {
                if prefix_opt.is_none() {
                    if let Some(v4) = v6.to_ipv4_mapped() {
                        return Ok(Self {
                            network: IpAddr::V4(v4),
                            prefix_len: 32,
                        });
                    }
                }
                let prefix_len = match prefix_opt {
                    Some(p) => p
                        .parse::<u8>()
                        .ok()
                        .filter(|&n| n <= 128)
                        .ok_or_else(|| format!("invalid IPv6 prefix length in '{trimmed}'"))?,
                    None => 128,
                };
                let mask = if prefix_len == 0 {
                    0u128
                } else {
                    !0u128 << (128 - prefix_len)
                };
                let masked = Ipv6Addr::from(u128::from(v6) & mask);
                Ok(Self {
                    network: IpAddr::V6(masked),
                    prefix_len,
                })
            }
        }
    }

    pub fn contains(&self, ip: IpAddr) -> bool {
        let candidate = canonicalize_ip(ip);
        match (self.network, candidate) {
            (IpAddr::V4(net), IpAddr::V4(addr)) => {
                let mask = if self.prefix_len == 0 {
                    0u32
                } else {
                    !0u32 << (32 - self.prefix_len)
                };
                (u32::from(addr) & mask) == u32::from(net)
            }
            (IpAddr::V6(net), IpAddr::V6(addr)) => {
                let mask = if self.prefix_len == 0 {
                    0u128
                } else {
                    !0u128 << (128 - self.prefix_len)
                };
                (u128::from(addr) & mask) == u128::from(net)
            }
            _ => false,
        }
    }
}

pub fn parse_trusted_proxies(raw: &str) -> Result<Vec<IpCidr>, ConfigError> {
    let mut cidrs = Vec::new();
    for entry in raw.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let cidr = IpCidr::parse(entry).map_err(|e| {
            ConfigError::InvalidConfig(format!("invalid STANDLY_TRUSTED_PROXIES entry: {e}"))
        })?;
        cidrs.push(cidr);
    }
    Ok(cidrs)
}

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
    pub trusted_proxies: Vec<IpCidr>,
    pub session_ttl_seconds: i64,
    pub login_rate_limit_per_min: u32,
    pub webhook_rate_limit_per_min: u32,
    pub mcp_stdio_allowlist: Vec<String>,
    pub mcp_default_timeout_ms: u64,
    pub mcp_max_timeout_ms: u64,
    pub mcp_stdio_max_memory_mb: u64,
    pub mcp_require_approval_writes: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("invalid configuration: {0}")]
    InvalidConfig(String),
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

        let trusted_proxies =
            parse_trusted_proxies(&env::var("STANDLY_TRUSTED_PROXIES").unwrap_or_default())?;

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
            trusted_proxies,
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
        if self.proxy_hops > 0 && self.trusted_proxies.is_empty() {
            issues.push("STANDLY_TRUSTED_PROXIES must be configured when STANDLY_PROXY_HOPS > 0");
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ip_cidr_parse_and_contains() {
        let v4_net = IpCidr::parse("10.0.0.0/8").unwrap();
        assert!(v4_net.contains("10.1.2.3".parse().unwrap()));
        assert!(v4_net.contains("::ffff:10.1.2.3".parse().unwrap()));
        assert!(!v4_net.contains("192.168.1.1".parse().unwrap()));

        let v4_host = IpCidr::parse("127.0.0.1").unwrap();
        assert!(v4_host.contains("127.0.0.1".parse().unwrap()));
        assert!(!v4_host.contains("127.0.0.2".parse().unwrap()));

        let v6_net = IpCidr::parse("2001:db8::/32").unwrap();
        assert!(v6_net.contains("2001:db8::1".parse().unwrap()));
        assert!(!v6_net.contains("2001:db9::1".parse().unwrap()));

        let all_v4 = IpCidr::parse("0.0.0.0/0").unwrap();
        assert!(all_v4.contains("203.0.113.5".parse().unwrap()));

        assert!(IpCidr::parse("not-an-ip/24").is_err());
        assert!(IpCidr::parse("10.0.0.0/33").is_err());
        assert!(IpCidr::parse("2001:db8::/129").is_err());
    }

    #[test]
    fn test_parse_trusted_proxies() {
        let parsed = parse_trusted_proxies("10.0.0.0/8, 172.16.0.1, ::1/128").unwrap();
        assert_eq!(parsed.len(), 3);
        assert!(parse_trusted_proxies("").unwrap().is_empty());
        assert!(parse_trusted_proxies("10.0.0.0/8, bad-cidr").is_err());
    }
}
