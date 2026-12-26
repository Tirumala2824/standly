use async_trait::async_trait;
use hmac::{Hmac, Mac};
use serde_json::Value;
use sha2::Sha256;
use std::collections::HashMap;
use std::time::Instant;

use crate::config::RunMode;

use super::crypto::{resolve_secret_value, validate_secret_map};
use super::ssrf::{resolve_and_build_client, validate_url_static};
use super::{
    Connector, ConnectorDispatchResult, ConnectorFieldSpec, ConnectorManifest, ConnectorTestResult,
};

type HmacSha256 = Hmac<Sha256>;

fn field(
    key: &str,
    label: &str,
    required: bool,
    placeholder: &str,
    desc: &str,
) -> ConnectorFieldSpec {
    ConnectorFieldSpec {
        key: key.into(),
        label: label.into(),
        required,
        placeholder: placeholder.into(),
        description: desc.into(),
    }
}

fn str_cfg<'a>(config: &'a Value, key: &str) -> Option<&'a str> {
    config
        .get(key)
        .and_then(|v| v.as_str())
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
}

fn secret_val(secrets: &HashMap<String, String>, key: &str) -> Option<String> {
    secrets.get(key).and_then(|raw| resolve_secret_value(raw))
}

fn sanitize_http_error(err: &reqwest::Error) -> String {
    if err.is_timeout() {
        "request timed out".into()
    } else if err.is_connect() {
        "connection refused or unreachable".into()
    } else if err.is_redirect() {
        "redirect blocked by outbound policy".into()
    } else {
        "outbound HTTP request failed".into()
    }
}

// 1. Bolna Voice Connector
pub struct BolnaConnector;

impl Default for BolnaConnector {
    fn default() -> Self {
        Self::new()
    }
}

impl BolnaConnector {
    pub fn new() -> Self {
        Self
    }
}

#[async_trait]
impl Connector for BolnaConnector {
    fn kind(&self) -> &'static str {
        "bolna"
    }
    fn display_name(&self) -> &'static str {
        "Bolna Voice AI"
    }
    fn description(&self) -> &'static str {
        "Outbound standup voice calls and authenticated webhook ingestion via Bolna AI."
    }
    fn manifest(&self) -> ConnectorManifest {
        ConnectorManifest {
            allowed_operations: vec!["health_check".into(), "dispatch".into()],
            allowed_hosts: vec!["api.bolna.ai".into()],
            require_https_in_prod: true,
            default_require_approval: true,
            allowed_env_vars: vec!["BOLNA_API_KEY".into(), "BOLNA_WEBHOOK_SECRET".into()],
        }
    }
    fn config_fields(&self) -> Vec<ConnectorFieldSpec> {
        vec![
            field(
                "base_url",
                "API Base URL",
                false,
                "https://api.bolna.ai",
                "Bolna API endpoint",
            ),
            field(
                "agent_id",
                "Agent ID",
                true,
                "agent-uuid",
                "Configured Bolna standup agent ID",
            ),
            field(
                "from_number",
                "Caller ID (E.164)",
                false,
                "+911234567890",
                "Optional outbound caller number",
            ),
        ]
    }
    fn secret_fields(&self) -> Vec<ConnectorFieldSpec> {
        vec![
            field(
                "api_key",
                "API Key",
                true,
                "env:BOLNA_API_KEY",
                "Bolna Bearer API key or env:BOLNA_API_KEY",
            ),
            field(
                "webhook_secret",
                "Webhook Secret",
                false,
                "env:BOLNA_WEBHOOK_SECRET",
                "Shared secret header for webhook verification",
            ),
        ]
    }
    fn validate(
        &self,
        config: &Value,
        secrets: &HashMap<String, String>,
        mode: &RunMode,
    ) -> Result<(), String> {
        validate_secret_map(secrets)?;
        if str_cfg(config, "agent_id").is_none() {
            return Err("agent_id is required".into());
        }
        let base = str_cfg(config, "base_url").unwrap_or("https://api.bolna.ai");
        let manifest = self.manifest();
        validate_url_static(base, mode, &manifest.allowed_hosts)?;
        Ok(())
    }
    async fn health_check(
        &self,
        config: &Value,
        secrets: &HashMap<String, String>,
        mode: &RunMode,
    ) -> ConnectorTestResult {
        let started = Instant::now();
        let Some(api_key) = secret_val(secrets, "api_key") else {
            return ConnectorTestResult {
                ok: false,
                message: "Missing api_key secret (or env var not set)".into(),
                latency_ms: started.elapsed().as_millis() as u64,
            };
        };
        let base = str_cfg(config, "base_url")
            .unwrap_or("https://api.bolna.ai")
            .trim_end_matches('/');
        let agent_id = str_cfg(config, "agent_id").unwrap_or("");
        let manifest = self.manifest();
        let client = match resolve_and_build_client(base, mode, &manifest.allowed_hosts).await {
            Ok(None) => {
                return ConnectorTestResult {
                    ok: true,
                    message: format!("Bolna mock connection verified for agent {agent_id}"),
                    latency_ms: started.elapsed().as_millis() as u64,
                };
            }
            Ok(Some(c)) => c,
            Err(msg) => {
                return ConnectorTestResult {
                    ok: false,
                    message: msg,
                    latency_ms: started.elapsed().as_millis() as u64,
                };
            }
        };
        let url = format!("{base}/agent/{agent_id}");
        match client.get(&url).bearer_auth(&api_key).send().await {
            Ok(resp) if resp.status().is_success() => ConnectorTestResult {
                ok: true,
                message: format!(
                    "Connected to Bolna agent {agent_id} (HTTP {})",
                    resp.status().as_u16()
                ),
                latency_ms: started.elapsed().as_millis() as u64,
            },
            Ok(resp) => ConnectorTestResult {
                ok: false,
                message: format!("Bolna returned HTTP {}", resp.status().as_u16()),
                latency_ms: started.elapsed().as_millis() as u64,
            },
            Err(e) => ConnectorTestResult {
                ok: false,
                message: format!("Bolna connection failed: {}", sanitize_http_error(&e)),
                latency_ms: started.elapsed().as_millis() as u64,
            },
        }
    }
    async fn dispatch(
        &self,
        config: &Value,
        secrets: &HashMap<String, String>,
        event: &str,
        payload: &Value,
        mode: &RunMode,
    ) -> ConnectorDispatchResult {
        let base = str_cfg(config, "base_url").unwrap_or("https://api.bolna.ai");
        let manifest = self.manifest();
        let client = match resolve_and_build_client(base, mode, &manifest.allowed_hosts).await {
            Ok(None) => {
                return ConnectorDispatchResult {
                    delivered: true,
                    status_code: Some(200),
                    message: format!("Mock Bolna dispatch succeeded for event '{event}'"),
                };
            }
            Ok(Some(c)) => c,
            Err(msg) => {
                return ConnectorDispatchResult {
                    delivered: false,
                    status_code: None,
                    message: msg,
                };
            }
        };
        let Some(api_key) = secret_val(secrets, "api_key") else {
            return ConnectorDispatchResult {
                delivered: false,
                status_code: None,
                message: "Bolna api_key not configured".into(),
            };
        };
        let url = format!("{}/call", base.trim_end_matches('/'));
        match client
            .post(&url)
            .bearer_auth(api_key)
            .json(payload)
            .send()
            .await
        {
            Ok(r) => ConnectorDispatchResult {
                delivered: r.status().is_success(),
                status_code: Some(r.status().as_u16()),
                message: format!("Bolna responded HTTP {}", r.status().as_u16()),
            },
            Err(e) => ConnectorDispatchResult {
                delivered: false,
                status_code: None,
                message: format!("Bolna dispatch failed: {}", sanitize_http_error(&e)),
            },
        }
    }
}

// 2. Slack Connector
pub struct SlackConnector;

impl Default for SlackConnector {
    fn default() -> Self {
        Self::new()
    }
}

impl SlackConnector {
    pub fn new() -> Self {
        Self
    }
}

#[async_trait]
impl Connector for SlackConnector {
    fn kind(&self) -> &'static str {
        "slack"
    }
    fn display_name(&self) -> &'static str {
        "Slack"
    }
    fn description(&self) -> &'static str {
        "Deliver approved daily briefs and high-severity blocker alerts to Slack via Incoming Webhook or Bot Token."
    }
    fn manifest(&self) -> ConnectorManifest {
        ConnectorManifest {
            allowed_operations: vec!["health_check".into(), "dispatch".into()],
            allowed_hosts: vec!["hooks.slack.com".into(), "slack.com".into()],
            require_https_in_prod: true,
            default_require_approval: true,
            allowed_env_vars: vec!["SLACK_WEBHOOK_URL".into(), "SLACK_BOT_TOKEN".into()],
        }
    }
    fn config_fields(&self) -> Vec<ConnectorFieldSpec> {
        vec![
            field(
                "channel",
                "Default Channel",
                false,
                "#eng-standup",
                "Slack channel name or ID",
            ),
            field(
                "mode",
                "Delivery Mode",
                false,
                "webhook",
                "webhook or bot_token",
            ),
        ]
    }
    fn secret_fields(&self) -> Vec<ConnectorFieldSpec> {
        vec![
            field(
                "webhook_url",
                "Incoming Webhook URL",
                false,
                "env:SLACK_WEBHOOK_URL",
                "Slack Incoming Webhook URL",
            ),
            field(
                "bot_token",
                "Bot Token",
                false,
                "env:SLACK_BOT_TOKEN",
                "Slack xoxb bot token",
            ),
        ]
    }
    fn validate(
        &self,
        _config: &Value,
        secrets: &HashMap<String, String>,
        mode: &RunMode,
    ) -> Result<(), String> {
        validate_secret_map(secrets)?;
        let wh_raw = secrets
            .get("webhook_url")
            .map(|s| s.trim())
            .filter(|s| !s.is_empty());
        let bot_raw = secrets
            .get("bot_token")
            .map(|s| s.trim())
            .filter(|s| !s.is_empty());
        if wh_raw.is_none() && bot_raw.is_none() {
            return Err("Provide either webhook_url or bot_token secret".into());
        }
        if let Some(wh) = wh_raw {
            if !wh.starts_with("env:") {
                validate_url_static(wh, mode, &["hooks.slack.com".into()])?;
            }
        }
        if let Some(tok) = bot_raw {
            if tok.starts_with("mock:") && *mode == RunMode::Production {
                return Err("mock: Slack bot tokens are not permitted in production mode".into());
            }
        }
        Ok(())
    }
    async fn health_check(
        &self,
        _config: &Value,
        secrets: &HashMap<String, String>,
        mode: &RunMode,
    ) -> ConnectorTestResult {
        let started = Instant::now();
        if let Some(wh) = secret_val(secrets, "webhook_url") {
            return match resolve_and_build_client(&wh, mode, &["hooks.slack.com".into()]).await {
                Ok(None) => ConnectorTestResult {
                    ok: true,
                    message: "Slack mock incoming webhook verified".into(),
                    latency_ms: started.elapsed().as_millis() as u64,
                },
                Ok(Some(_)) => ConnectorTestResult {
                    ok: true,
                    message: "Slack incoming webhook URL verified".into(),
                    latency_ms: started.elapsed().as_millis() as u64,
                },
                Err(msg) => ConnectorTestResult {
                    ok: false,
                    message: msg,
                    latency_ms: started.elapsed().as_millis() as u64,
                },
            };
        }
        if let Some(token) = secret_val(secrets, "bot_token") {
            if token.starts_with("mock:") {
                if *mode == RunMode::Production {
                    return ConnectorTestResult {
                        ok: false,
                        message: "SSRF blocked: mock: Slack bot tokens are not permitted in production mode".into(),
                        latency_ms: started.elapsed().as_millis() as u64,
                    };
                }
                return ConnectorTestResult {
                    ok: true,
                    message: "Slack mock bot token verified".into(),
                    latency_ms: started.elapsed().as_millis() as u64,
                };
            }
            let api_url = "https://slack.com/api/auth.test";
            let client = match resolve_and_build_client(api_url, mode, &["slack.com".into()]).await
            {
                Ok(Some(c)) => c,
                Ok(None) => unreachable!("https URL cannot resolve to mock"),
                Err(msg) => {
                    return ConnectorTestResult {
                        ok: false,
                        message: msg,
                        latency_ms: started.elapsed().as_millis() as u64,
                    };
                }
            };
            match client.post(api_url).bearer_auth(token).send().await {
                Ok(r) if r.status().is_success() => ConnectorTestResult {
                    ok: true,
                    message: "Slack bot token verified via auth.test".into(),
                    latency_ms: started.elapsed().as_millis() as u64,
                },
                Ok(r) => ConnectorTestResult {
                    ok: false,
                    message: format!("Slack auth.test returned HTTP {}", r.status().as_u16()),
                    latency_ms: started.elapsed().as_millis() as u64,
                },
                Err(e) => ConnectorTestResult {
                    ok: false,
                    message: format!("Slack request failed: {}", sanitize_http_error(&e)),
                    latency_ms: started.elapsed().as_millis() as u64,
                },
            }
        } else {
            ConnectorTestResult {
                ok: false,
                message: "No Slack webhook_url or bot_token resolved".into(),
                latency_ms: started.elapsed().as_millis() as u64,
            }
        }
    }
    async fn dispatch(
        &self,
        config: &Value,
        secrets: &HashMap<String, String>,
        event: &str,
        payload: &Value,
        mode: &RunMode,
    ) -> ConnectorDispatchResult {
        let text = payload
            .get("text")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .unwrap_or_else(|| format!("[Standly: {event}] {}", payload));
        if let Some(wh) = secret_val(secrets, "webhook_url") {
            let client =
                match resolve_and_build_client(&wh, mode, &["hooks.slack.com".into()]).await {
                    Ok(None) => {
                        return ConnectorDispatchResult {
                            delivered: true,
                            status_code: Some(200),
                            message: "Mock Slack webhook delivered".into(),
                        };
                    }
                    Ok(Some(c)) => c,
                    Err(msg) => {
                        return ConnectorDispatchResult {
                            delivered: false,
                            status_code: None,
                            message: msg,
                        };
                    }
                };
            match client
                .post(&wh)
                .json(&serde_json::json!({ "text": text }))
                .send()
                .await
            {
                Ok(r) => ConnectorDispatchResult {
                    delivered: r.status().is_success(),
                    status_code: Some(r.status().as_u16()),
                    message: format!("Slack webhook HTTP {}", r.status().as_u16()),
                },
                Err(e) => ConnectorDispatchResult {
                    delivered: false,
                    status_code: None,
                    message: format!("Slack webhook failed: {}", sanitize_http_error(&e)),
                },
            }
        } else if let Some(tok) = secret_val(secrets, "bot_token") {
            if tok.starts_with("mock:") {
                if *mode == RunMode::Production {
                    return ConnectorDispatchResult {
                        delivered: false,
                        status_code: None,
                        message: "SSRF blocked: mock: Slack bot tokens are not permitted in production mode".into(),
                    };
                }
                return ConnectorDispatchResult {
                    delivered: true,
                    status_code: Some(200),
                    message: "Mock Slack bot message delivered".into(),
                };
            }
            let api_url = "https://slack.com/api/chat.postMessage";
            let client = match resolve_and_build_client(api_url, mode, &["slack.com".into()]).await
            {
                Ok(Some(c)) => c,
                Ok(None) => unreachable!("https URL cannot resolve to mock"),
                Err(msg) => {
                    return ConnectorDispatchResult {
                        delivered: false,
                        status_code: None,
                        message: msg,
                    };
                }
            };
            let channel = str_cfg(config, "channel").unwrap_or("#general");
            match client
                .post(api_url)
                .bearer_auth(tok)
                .json(&serde_json::json!({ "channel": channel, "text": text }))
                .send()
                .await
            {
                Ok(r) => ConnectorDispatchResult {
                    delivered: r.status().is_success(),
                    status_code: Some(r.status().as_u16()),
                    message: format!("Slack chat.postMessage HTTP {}", r.status().as_u16()),
                },
                Err(e) => ConnectorDispatchResult {
                    delivered: false,
                    status_code: None,
                    message: format!("Slack postMessage failed: {}", sanitize_http_error(&e)),
                },
            }
        } else {
            ConnectorDispatchResult {
                delivered: false,
                status_code: None,
                message: "Slack credentials missing".into(),
            }
        }
    }
}

// 3. GitHub Connector
pub struct GitHubConnector;

impl Default for GitHubConnector {
    fn default() -> Self {
        Self::new()
    }
}

impl GitHubConnector {
    pub fn new() -> Self {
        Self
    }
}

#[async_trait]
impl Connector for GitHubConnector {
    fn kind(&self) -> &'static str {
        "github"
    }
    fn display_name(&self) -> &'static str {
        "GitHub"
    }
    fn description(&self) -> &'static str {
        "Verify reported commitment completions against GitHub PRs and issues (read-only artifact checks)."
    }
    fn manifest(&self) -> ConnectorManifest {
        ConnectorManifest {
            allowed_operations: vec!["health_check".into()],
            allowed_hosts: vec!["*".into()],
            require_https_in_prod: true,
            default_require_approval: false,
            allowed_env_vars: vec!["GITHUB_TOKEN".into()],
        }
    }
    fn config_fields(&self) -> Vec<ConnectorFieldSpec> {
        vec![
            field(
                "repo",
                "Repository (owner/repo)",
                true,
                "acme/platform",
                "Target GitHub repository",
            ),
            field(
                "api_base",
                "API Base URL",
                false,
                "https://api.github.com",
                "GitHub API URL (supports GHES)",
            ),
        ]
    }
    fn secret_fields(&self) -> Vec<ConnectorFieldSpec> {
        vec![field(
            "token",
            "Personal Access Token",
            true,
            "env:GITHUB_TOKEN",
            "Read-only GitHub token",
        )]
    }
    fn validate(
        &self,
        config: &Value,
        secrets: &HashMap<String, String>,
        mode: &RunMode,
    ) -> Result<(), String> {
        validate_secret_map(secrets)?;
        match str_cfg(config, "repo") {
            Some(r) if r.contains('/') => {}
            _ => return Err("repo must be in 'owner/repo' format".into()),
        }
        let api_base = str_cfg(config, "api_base").unwrap_or("https://api.github.com");
        let manifest = self.manifest();
        validate_url_static(api_base, mode, &manifest.allowed_hosts)?;
        Ok(())
    }
    async fn health_check(
        &self,
        config: &Value,
        secrets: &HashMap<String, String>,
        mode: &RunMode,
    ) -> ConnectorTestResult {
        let started = Instant::now();
        let repo = str_cfg(config, "repo").unwrap_or("");
        let api_base = str_cfg(config, "api_base")
            .unwrap_or("https://api.github.com")
            .trim_end_matches('/');
        let manifest = self.manifest();
        let client = match resolve_and_build_client(api_base, mode, &manifest.allowed_hosts).await {
            Ok(None) => {
                return ConnectorTestResult {
                    ok: true,
                    message: format!("Mock GitHub connection verified for {repo}"),
                    latency_ms: started.elapsed().as_millis() as u64,
                };
            }
            Ok(Some(c)) => c,
            Err(msg) => {
                return ConnectorTestResult {
                    ok: false,
                    message: msg,
                    latency_ms: started.elapsed().as_millis() as u64,
                };
            }
        };
        let Some(token) = secret_val(secrets, "token") else {
            return ConnectorTestResult {
                ok: false,
                message: "Missing GitHub token secret".into(),
                latency_ms: started.elapsed().as_millis() as u64,
            };
        };
        let url = format!("{api_base}/repos/{repo}");
        match client.get(&url).bearer_auth(token).send().await {
            Ok(r) if r.status().is_success() => ConnectorTestResult {
                ok: true,
                message: format!("Connected to GitHub repo {repo}"),
                latency_ms: started.elapsed().as_millis() as u64,
            },
            Ok(r) => ConnectorTestResult {
                ok: false,
                message: format!("GitHub returned HTTP {}", r.status().as_u16()),
                latency_ms: started.elapsed().as_millis() as u64,
            },
            Err(e) => ConnectorTestResult {
                ok: false,
                message: format!("GitHub connection failed: {}", sanitize_http_error(&e)),
                latency_ms: started.elapsed().as_millis() as u64,
            },
        }
    }
    async fn dispatch(
        &self,
        config: &Value,
        _secrets: &HashMap<String, String>,
        event: &str,
        _payload: &Value,
        _mode: &RunMode,
    ) -> ConnectorDispatchResult {
        let repo = str_cfg(config, "repo").unwrap_or("unknown");
        ConnectorDispatchResult {
            delivered: false,
            status_code: Some(501),
            message: format!(
                "Unsupported operation: GitHub connector for {repo} is read-only and does not implement outbound dispatch for '{event}'"
            ),
        }
    }
}

// 4. Linear / Jira Connector
pub struct LinearJiraConnector;

impl Default for LinearJiraConnector {
    fn default() -> Self {
        Self::new()
    }
}

impl LinearJiraConnector {
    pub fn new() -> Self {
        Self
    }
}

#[async_trait]
impl Connector for LinearJiraConnector {
    fn kind(&self) -> &'static str {
        "linear_jira"
    }
    fn display_name(&self) -> &'static str {
        "Linear / Jira"
    }
    fn description(&self) -> &'static str {
        "Sync standup commitments and blockers with Linear or Jira tickets."
    }
    fn manifest(&self) -> ConnectorManifest {
        ConnectorManifest {
            allowed_operations: vec!["health_check".into()],
            allowed_hosts: vec!["*".into()],
            require_https_in_prod: true,
            default_require_approval: true,
            allowed_env_vars: vec![
                "ISSUE_TRACKER_TOKEN".into(),
                "LINEAR_API_KEY".into(),
                "JIRA_API_TOKEN".into(),
            ],
        }
    }
    fn config_fields(&self) -> Vec<ConnectorFieldSpec> {
        vec![
            field("provider", "Provider", true, "linear", "linear or jira"),
            field(
                "base_url",
                "Workspace / API URL",
                true,
                "https://api.linear.app/graphql",
                "Linear GraphQL or Jira REST base URL",
            ),
            field(
                "project_key",
                "Team / Project Key",
                false,
                "ENG",
                "Default Linear team key or Jira project key",
            ),
        ]
    }
    fn secret_fields(&self) -> Vec<ConnectorFieldSpec> {
        vec![field(
            "api_token",
            "API Token",
            true,
            "env:ISSUE_TRACKER_TOKEN",
            "Linear API key or Jira API token",
        )]
    }
    fn validate(
        &self,
        config: &Value,
        secrets: &HashMap<String, String>,
        mode: &RunMode,
    ) -> Result<(), String> {
        validate_secret_map(secrets)?;
        let provider = str_cfg(config, "provider").unwrap_or("");
        if provider != "linear" && provider != "jira" {
            return Err("provider must be 'linear' or 'jira'".into());
        }
        let Some(base_url) = str_cfg(config, "base_url") else {
            return Err("base_url is required".into());
        };
        let manifest = self.manifest();
        validate_url_static(base_url, mode, &manifest.allowed_hosts)?;
        Ok(())
    }
    async fn health_check(
        &self,
        config: &Value,
        secrets: &HashMap<String, String>,
        mode: &RunMode,
    ) -> ConnectorTestResult {
        let started = Instant::now();
        let base_url = str_cfg(config, "base_url").unwrap_or("");
        let provider = str_cfg(config, "provider").unwrap_or("linear");
        let manifest = self.manifest();
        let client = match resolve_and_build_client(base_url, mode, &manifest.allowed_hosts).await {
            Ok(None) => {
                return ConnectorTestResult {
                    ok: true,
                    message: format!("Mock {provider} connection verified"),
                    latency_ms: started.elapsed().as_millis() as u64,
                };
            }
            Ok(Some(c)) => c,
            Err(msg) => {
                return ConnectorTestResult {
                    ok: false,
                    message: msg,
                    latency_ms: started.elapsed().as_millis() as u64,
                };
            }
        };
        let Some(token) = secret_val(secrets, "api_token") else {
            return ConnectorTestResult {
                ok: false,
                message: "Missing api_token secret".into(),
                latency_ms: started.elapsed().as_millis() as u64,
            };
        };
        let resp = if provider == "linear" {
            client
                .post(base_url)
                .header("Authorization", token)
                .json(&serde_json::json!({ "query": "{ viewer { id name } }" }))
                .send()
                .await
        } else {
            let url = format!("{}/rest/api/3/myself", base_url.trim_end_matches('/'));
            client.get(&url).bearer_auth(token).send().await
        };
        match resp {
            Ok(r) if r.status().is_success() => ConnectorTestResult {
                ok: true,
                message: format!("Connected to {provider} successfully"),
                latency_ms: started.elapsed().as_millis() as u64,
            },
            Ok(r) => ConnectorTestResult {
                ok: false,
                message: format!("{provider} returned HTTP {}", r.status().as_u16()),
                latency_ms: started.elapsed().as_millis() as u64,
            },
            Err(e) => ConnectorTestResult {
                ok: false,
                message: format!("{provider} connection failed: {}", sanitize_http_error(&e)),
                latency_ms: started.elapsed().as_millis() as u64,
            },
        }
    }
    async fn dispatch(
        &self,
        config: &Value,
        _secrets: &HashMap<String, String>,
        event: &str,
        _payload: &Value,
        _mode: &RunMode,
    ) -> ConnectorDispatchResult {
        let provider = str_cfg(config, "provider").unwrap_or("linear");
        ConnectorDispatchResult {
            delivered: false,
            status_code: Some(501),
            message: format!(
                "Unsupported operation: {provider} connector does not implement outbound write dispatch for '{event}'"
            ),
        }
    }
}

// 5. Generic Outbound Webhook Connector (HMAC-SHA256 signed)
pub struct GenericWebhookConnector;

impl Default for GenericWebhookConnector {
    fn default() -> Self {
        Self::new()
    }
}

impl GenericWebhookConnector {
    pub fn new() -> Self {
        Self
    }
}

#[async_trait]
impl Connector for GenericWebhookConnector {
    fn kind(&self) -> &'static str {
        "webhook"
    }
    fn display_name(&self) -> &'static str {
        "Outbound Webhook (HMAC)"
    }
    fn description(&self) -> &'static str {
        "Deliver signed HMAC-SHA256 JSON events (X-Standly-Signature) to any custom HTTP endpoint."
    }
    fn manifest(&self) -> ConnectorManifest {
        ConnectorManifest {
            allowed_operations: vec!["health_check".into(), "dispatch".into()],
            allowed_hosts: vec!["*".into()],
            require_https_in_prod: true,
            default_require_approval: true,
            allowed_env_vars: vec!["OUTBOUND_WEBHOOK_SECRET".into()],
        }
    }
    fn config_fields(&self) -> Vec<ConnectorFieldSpec> {
        vec![field(
            "url",
            "Target URL",
            true,
            "https://example.com/webhooks/standly",
            "HTTPS endpoint receiving events",
        )]
    }
    fn secret_fields(&self) -> Vec<ConnectorFieldSpec> {
        vec![field(
            "signing_secret",
            "HMAC Signing Secret",
            true,
            "env:OUTBOUND_WEBHOOK_SECRET",
            "Secret used for X-Standly-Signature",
        )]
    }
    fn validate(
        &self,
        config: &Value,
        secrets: &HashMap<String, String>,
        mode: &RunMode,
    ) -> Result<(), String> {
        validate_secret_map(secrets)?;
        let Some(url) = str_cfg(config, "url") else {
            return Err("url is required".into());
        };
        let manifest = self.manifest();
        validate_url_static(url, mode, &manifest.allowed_hosts)?;
        Ok(())
    }
    async fn health_check(
        &self,
        config: &Value,
        secrets: &HashMap<String, String>,
        mode: &RunMode,
    ) -> ConnectorTestResult {
        let started = Instant::now();
        let url = str_cfg(config, "url").unwrap_or("");
        let manifest = self.manifest();
        let client = match resolve_and_build_client(url, mode, &manifest.allowed_hosts).await {
            Ok(None) => {
                if secret_val(secrets, "signing_secret").is_none() {
                    return ConnectorTestResult {
                        ok: false,
                        message: "Missing signing_secret".into(),
                        latency_ms: started.elapsed().as_millis() as u64,
                    };
                }
                return ConnectorTestResult {
                    ok: true,
                    message: "Mock outbound webhook verified with HMAC-SHA256 signature".into(),
                    latency_ms: started.elapsed().as_millis() as u64,
                };
            }
            Ok(Some(c)) => c,
            Err(msg) => {
                return ConnectorTestResult {
                    ok: false,
                    message: msg,
                    latency_ms: started.elapsed().as_millis() as u64,
                };
            }
        };
        let Some(secret) = secret_val(secrets, "signing_secret") else {
            return ConnectorTestResult {
                ok: false,
                message: "Missing signing_secret".into(),
                latency_ms: started.elapsed().as_millis() as u64,
            };
        };
        let body =
            serde_json::to_vec(&serde_json::json!({ "event": "standly.ping" })).unwrap_or_default();
        let sig = sign_hmac(&secret, &body);
        match client
            .post(url)
            .header("Content-Type", "application/json")
            .header("X-Standly-Signature", format!("sha256={sig}"))
            .body(body)
            .send()
            .await
        {
            Ok(r) if r.status().is_success() => ConnectorTestResult {
                ok: true,
                message: format!("Webhook endpoint responded HTTP {}", r.status().as_u16()),
                latency_ms: started.elapsed().as_millis() as u64,
            },
            Ok(r) => ConnectorTestResult {
                ok: false,
                message: format!("Webhook endpoint returned HTTP {}", r.status().as_u16()),
                latency_ms: started.elapsed().as_millis() as u64,
            },
            Err(e) => ConnectorTestResult {
                ok: false,
                message: format!("Webhook delivery failed: {}", sanitize_http_error(&e)),
                latency_ms: started.elapsed().as_millis() as u64,
            },
        }
    }
    async fn dispatch(
        &self,
        config: &Value,
        secrets: &HashMap<String, String>,
        event: &str,
        payload: &Value,
        mode: &RunMode,
    ) -> ConnectorDispatchResult {
        let url = str_cfg(config, "url").unwrap_or("");
        let manifest = self.manifest();
        let client = match resolve_and_build_client(url, mode, &manifest.allowed_hosts).await {
            Ok(None) => {
                let Some(secret) = secret_val(secrets, "signing_secret") else {
                    return ConnectorDispatchResult {
                        delivered: false,
                        status_code: None,
                        message: "Missing signing_secret".into(),
                    };
                };
                let body =
                    serde_json::to_vec(&serde_json::json!({ "event": event, "data": payload }))
                        .unwrap_or_default();
                let sig = sign_hmac(&secret, &body);
                return ConnectorDispatchResult {
                    delivered: true,
                    status_code: Some(200),
                    message: format!("Mock signed webhook delivered (sha256={})", &sig[..12]),
                };
            }
            Ok(Some(c)) => c,
            Err(msg) => {
                return ConnectorDispatchResult {
                    delivered: false,
                    status_code: None,
                    message: msg,
                };
            }
        };
        let Some(secret) = secret_val(secrets, "signing_secret") else {
            return ConnectorDispatchResult {
                delivered: false,
                status_code: None,
                message: "Missing signing_secret".into(),
            };
        };
        let body = serde_json::to_vec(&serde_json::json!({ "event": event, "data": payload }))
            .unwrap_or_default();
        let sig = sign_hmac(&secret, &body);
        match client
            .post(url)
            .header("Content-Type", "application/json")
            .header("X-Standly-Event", event)
            .header("X-Standly-Signature", format!("sha256={sig}"))
            .body(body)
            .send()
            .await
        {
            Ok(r) => ConnectorDispatchResult {
                delivered: r.status().is_success(),
                status_code: Some(r.status().as_u16()),
                message: format!("Webhook HTTP {}", r.status().as_u16()),
            },
            Err(e) => ConnectorDispatchResult {
                delivered: false,
                status_code: None,
                message: format!("Webhook dispatch failed: {}", sanitize_http_error(&e)),
            },
        }
    }
}

pub fn sign_hmac(secret: &str, body: &[u8]) -> String {
    let mut mac = HmacSha256::new_from_slice(secret.as_bytes()).expect("HMAC accepts any key size");
    mac.update(body);
    hex::encode(mac.finalize().into_bytes())
}
