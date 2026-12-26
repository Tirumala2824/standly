use async_trait::async_trait;
use axum::http::HeaderMap;
use hmac::{Hmac, Mac};
use reqwest::Client;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use sqlx::Row;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use subtle::ConstantTimeEq;
use uuid::Uuid;

use crate::config::RunMode;
use crate::state::AppState;

use super::crypto::{decrypt_secrets_with_fallback, resolve_secret_value, validate_secret_map};
use super::ssrf::{resolve_and_build_client, validate_url_static};
use super::{
    Connector, ConnectorDispatchResult, ConnectorFieldSpec, ConnectorManifest, ConnectorTestResult,
    ResolvedVoiceProvider, VoiceCallInitResult, VoiceCallRequest, VoiceExecutionStatus,
    VoiceProvider, VoiceWebhookEvent,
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
            Ok(r) => {
                let status = r.status();
                let body_val = r.json::<Value>().await.ok();
                let exec_id = body_val.as_ref().and_then(|v| {
                    v.get("execution_id")
                        .or_else(|| v.get("id"))
                        .and_then(|id| id.as_str())
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                });
                let message = match exec_id {
                    Some(id) => format!(
                        "Bolna responded HTTP {} (execution_id={id})",
                        status.as_u16()
                    ),
                    None => format!("Bolna responded HTTP {}", status.as_u16()),
                };
                ConnectorDispatchResult {
                    delivered: status.is_success(),
                    status_code: Some(status.as_u16()),
                    message,
                }
            }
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

pub const WEBHOOK_REPLAY_WINDOW_SECS: i64 = 300;

pub fn sign_hmac(secret: &str, body: &[u8]) -> String {
    let mut mac = HmacSha256::new_from_slice(secret.as_bytes()).expect("HMAC accepts any key size");
    mac.update(body);
    hex::encode(mac.finalize().into_bytes())
}

pub fn sign_hmac_timestamped(secret: &str, timestamp: i64, body: &[u8]) -> String {
    let mut mac = HmacSha256::new_from_slice(secret.as_bytes()).expect("HMAC accepts any key size");
    mac.update(timestamp.to_string().as_bytes());
    mac.update(b".");
    mac.update(body);
    hex::encode(mac.finalize().into_bytes())
}

pub fn map_bolna_status(raw_status: &str) -> String {
    match raw_status.trim().to_lowercase().as_str() {
        "call-disconnected" => "disconnected".to_string(),
        "in-progress" => "in_progress".to_string(),
        "no-answer" => "no_answer".to_string(),
        "completed" => "completed".to_string(),
        "canceled" | "cancelled" | "stopped" => "cancelled".to_string(),
        other => other.to_string(),
    }
}

fn parse_bolna_payload(payload: &Value, raw_body: &[u8]) -> VoiceWebhookEvent {
    let data = payload
        .get("data")
        .filter(|v| v.is_object())
        .unwrap_or(payload);

    let execution_id = data
        .get("execution_id")
        .or_else(|| data.get("id"))
        .or_else(|| payload.get("execution_id"))
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let raw_status = data
        .get("status")
        .or_else(|| payload.get("status"))
        .and_then(|v| v.as_str())
        .unwrap_or("unknown")
        .to_lowercase();

    let status = map_bolna_status(&raw_status);

    let event_id = payload
        .get("event_id")
        .or_else(|| data.get("event_id"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .or_else(|| execution_id.as_ref().map(|ex| format!("{ex}:{raw_status}")))
        .unwrap_or_else(|| {
            let mut h = Sha256::new();
            h.update(raw_body);
            hex::encode(h.finalize())
        });

    let transcript = data
        .get("transcript")
        .or_else(|| payload.get("transcript"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    let duration_seconds = data
        .get("conversation_duration")
        .or_else(|| data.get("duration_seconds"))
        .or_else(|| data.get("duration"))
        .or_else(|| payload.get("conversation_duration"))
        .or_else(|| payload.get("duration_seconds"))
        .or_else(|| payload.get("duration"))
        .and_then(|v| v.as_f64());

    let error = data
        .get("error_message")
        .or_else(|| data.get("error"))
        .or_else(|| payload.get("error_message"))
        .or_else(|| payload.get("error"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    let extracted_data = data
        .get("extracted_data")
        .or_else(|| payload.get("extracted_data"))
        .cloned();

    VoiceWebhookEvent {
        event_id,
        execution_id,
        status,
        provider_status: raw_status,
        transcript,
        duration_seconds,
        error,
        extracted_data,
    }
}

pub struct BolnaVoiceProvider {
    http: Client,
    base_url: String,
    agent_id: String,
    api_key: String,
    from_number: Option<String>,
    webhook_secret: Option<String>,
    allowed_ips: Vec<String>,
}

fn http_client() -> Client {
    Client::builder()
        .timeout(Duration::from_secs(8))
        .user_agent("Standly/1.0")
        .build()
        .expect("reqwest client")
}

impl BolnaVoiceProvider {
    pub fn new(
        base_url: String,
        agent_id: String,
        api_key: String,
        from_number: Option<String>,
        webhook_secret: Option<String>,
        allowed_ips: Vec<String>,
    ) -> Self {
        Self {
            http: http_client(),
            base_url,
            agent_id,
            api_key,
            from_number,
            webhook_secret,
            allowed_ips,
        }
    }
}

#[async_trait]
impl VoiceProvider for BolnaVoiceProvider {
    fn provider_id(&self) -> &'static str {
        "bolna"
    }

    fn is_live(&self) -> bool {
        !self.base_url.starts_with("mock://")
            && !self.api_key.trim().is_empty()
            && !self.agent_id.trim().is_empty()
    }

    async fn initiate_call(&self, req: &VoiceCallRequest) -> Result<VoiceCallInitResult, String> {
        if self.base_url.starts_with("mock://") {
            return SimulatedVoiceProvider::new().initiate_call(req).await;
        }
        if self.agent_id.trim().is_empty() {
            return Err("Bolna agent_id is required for live calls".into());
        }
        if self.api_key.trim().is_empty() {
            return Err("Bolna api_key is required for live calls".into());
        }

        let mut payload = json!({
            "agent_id": self.agent_id.trim(),
            "recipient_phone_number": req.recipient_phone,
            "user_data": req.user_data,
        });
        if let Some(ref from) = self.from_number {
            if !from.trim().is_empty() {
                payload["from_phone_number"] = json!(from.trim());
            }
        }

        let url = format!("{}/call", self.base_url.trim_end_matches('/'));
        let resp = self
            .http
            .post(&url)
            .bearer_auth(&self.api_key)
            .json(&payload)
            .send()
            .await
            .map_err(|e| format!("Bolna call request failed: {e}"))?;

        let status = resp.status();
        if !status.is_success() {
            let text = resp.text().await.unwrap_or_default();
            let detail = serde_json::from_str::<Value>(&text)
                .ok()
                .and_then(|v| {
                    v.get("detail")
                        .or_else(|| v.get("message"))
                        .or_else(|| v.get("error"))
                        .and_then(|d| d.as_str())
                        .map(|s| s.to_string())
                })
                .unwrap_or_else(|| text.chars().take(300).collect());
            return Err(format!(
                "Bolna rejected call ({}): {detail}",
                status.as_u16()
            ));
        }

        let body: Value = resp
            .json()
            .await
            .map_err(|e| format!("Bolna returned invalid JSON for call initiation: {e}"))?;

        let exec_id = body
            .get("execution_id")
            .or_else(|| body.get("id"))
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "Bolna response missing valid execution_id".to_string())?;

        Ok(VoiceCallInitResult {
            execution_id: exec_id,
            status: "queued".to_string(),
            source: "live".to_string(),
        })
    }

    async fn fetch_execution(
        &self,
        execution_id: &str,
    ) -> Result<Option<VoiceExecutionStatus>, String> {
        if self.base_url.starts_with("mock://")
            || execution_id.trim().is_empty()
            || execution_id.starts_with("dry-")
            || execution_id.starts_with("seed-")
            || execution_id.starts_with("sim-")
        {
            return Ok(None);
        }

        let url = format!(
            "{}/executions/{}",
            self.base_url.trim_end_matches('/'),
            execution_id.trim()
        );
        let resp = self
            .http
            .get(&url)
            .bearer_auth(&self.api_key)
            .send()
            .await
            .map_err(|e| format!("Bolna execution fetch failed: {e}"))?;

        if resp.status().as_u16() == 404 {
            return Ok(None);
        }
        if !resp.status().is_success() {
            let code = resp.status().as_u16();
            let text = resp.text().await.unwrap_or_default();
            return Err(format!(
                "Bolna execution fetch failed ({code}): {}",
                text.chars().take(240).collect::<String>()
            ));
        }

        let payload: Value = resp
            .json()
            .await
            .map_err(|e| format!("Bolna returned invalid JSON for execution fetch: {e}"))?;
        let ev = parse_bolna_payload(&payload, &[]);

        Ok(Some(VoiceExecutionStatus {
            execution_id: ev
                .execution_id
                .unwrap_or_else(|| execution_id.trim().to_string()),
            status: ev.status,
            provider_status: ev.provider_status,
            transcript: ev.transcript,
            duration_seconds: ev.duration_seconds,
            error: ev.error,
            extracted_data: ev.extracted_data,
        }))
    }

    fn verify_webhook(
        &self,
        headers: &HeaderMap,
        body: &[u8],
        client_ip: Option<&str>,
        mode: &RunMode,
    ) -> bool {
        if !self.allowed_ips.is_empty() {
            let Some(ip) = client_ip else {
                return false;
            };
            if !self.allowed_ips.iter().any(|a| a == ip) {
                return false;
            }
        }
        let Some(secret) = self.webhook_secret.as_deref() else {
            return false;
        };

        let raw_sig = headers
            .get("x-standly-signature")
            .or_else(|| headers.get("x-bolna-signature"))
            .and_then(|v| v.to_str().ok())
            .map(|s| s.trim());

        let raw_ts = headers
            .get("x-standly-timestamp")
            .or_else(|| headers.get("x-bolna-timestamp"))
            .and_then(|v| v.to_str().ok())
            .map(|s| s.trim());

        // Support either separate timestamp header (`x-standly-timestamp` / `x-bolna-timestamp`)
        // or combined `t=<unix_ts>,v1=<hex_sig>` format in the signature header.
        let combined_ts_sig = raw_sig.and_then(|sig| {
            let mut ts_part: Option<&str> = None;
            let mut v1_part: Option<&str> = None;
            for kv in sig.split(',') {
                if let Some((k, v)) = kv.trim().split_once('=') {
                    match k.trim() {
                        "t" => ts_part = Some(v.trim()),
                        "v1" => v1_part = Some(v.trim()),
                        _ => {}
                    }
                }
            }
            match (ts_part, v1_part) {
                (Some(t), Some(v)) => Some((t, v)),
                _ => None,
            }
        });

        if let Some(ts_str) = raw_ts.or_else(|| combined_ts_sig.map(|(t, _)| t)) {
            let Ok(ts) = ts_str.parse::<i64>() else {
                return false;
            };
            let now = chrono::Utc::now().timestamp();
            if (now - ts).abs() > WEBHOOK_REPLAY_WINDOW_SECS {
                return false;
            }
            let provided = if let Some((_, v1)) = combined_ts_sig {
                v1
            } else {
                let Some(sig) = raw_sig else {
                    return false;
                };
                sig.strip_prefix("sha256=").unwrap_or(sig)
            };
            let expected = sign_hmac_timestamped(secret, ts, body);
            return expected.len() == provided.len()
                && bool::from(expected.as_bytes().ct_eq(provided.as_bytes()));
        }

        // In production mode, a signed timestamp replay window is required and
        // static plaintext webhook secrets are rejected.
        if *mode == RunMode::Production {
            return false;
        }

        if let Some(sig) = raw_sig {
            let expected = sign_hmac(secret, body);
            let provided = sig.strip_prefix("sha256=").unwrap_or(sig);
            if expected.len() == provided.len()
                && bool::from(expected.as_bytes().ct_eq(provided.as_bytes()))
            {
                return true;
            }
        }

        if let Some(hdr) = headers
            .get("x-standly-webhook-secret")
            .and_then(|v| v.to_str().ok())
        {
            if secret.len() == hdr.len() && bool::from(secret.as_bytes().ct_eq(hdr.as_bytes())) {
                return true;
            }
        }

        false
    }

    fn normalize_webhook(&self, payload: &Value, raw_body: &[u8]) -> VoiceWebhookEvent {
        parse_bolna_payload(payload, raw_body)
    }
}

pub struct SimulatedVoiceProvider;

impl Default for SimulatedVoiceProvider {
    fn default() -> Self {
        Self::new()
    }
}

impl SimulatedVoiceProvider {
    pub fn new() -> Self {
        Self
    }
}

#[async_trait]
impl VoiceProvider for SimulatedVoiceProvider {
    fn provider_id(&self) -> &'static str {
        "simulated"
    }

    fn is_live(&self) -> bool {
        false
    }

    async fn initiate_call(&self, _req: &VoiceCallRequest) -> Result<VoiceCallInitResult, String> {
        let exec_id = format!("dry-{}", &Uuid::new_v4().simple().to_string()[..12]);
        Ok(VoiceCallInitResult {
            execution_id: exec_id,
            status: "dry_run".to_string(),
            source: "simulated".to_string(),
        })
    }

    async fn fetch_execution(
        &self,
        _execution_id: &str,
    ) -> Result<Option<VoiceExecutionStatus>, String> {
        Ok(None)
    }

    fn verify_webhook(
        &self,
        _headers: &HeaderMap,
        _body: &[u8],
        _client_ip: Option<&str>,
        _mode: &RunMode,
    ) -> bool {
        false
    }

    fn normalize_webhook(&self, payload: &Value, raw_body: &[u8]) -> VoiceWebhookEvent {
        parse_bolna_payload(payload, raw_body)
    }
}

fn parse_allowed_ips_from_config(config: &Value, fallback: &[String]) -> Vec<String> {
    if let Some(arr) = config.get("allowed_ips").and_then(|v| v.as_array()) {
        let ips: Vec<String> = arr
            .iter()
            .filter_map(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        if !ips.is_empty() {
            return ips;
        }
    } else if let Some(s) = str_cfg(config, "allowed_ips") {
        let ips: Vec<String> = s
            .split(',')
            .map(|p| p.trim().to_string())
            .filter(|p| !p.is_empty())
            .collect();
        if !ips.is_empty() {
            return ips;
        }
    }
    fallback.to_vec()
}

/// Resolve the active voice provider from enabled database connectors first, then environment config.
/// In demo mode, when `base_url` uses `mock://`, or when no provider is configured, selects `SimulatedVoiceProvider`.
pub async fn resolve_active_voice_provider(state: &AppState) -> ResolvedVoiceProvider {
    let db_rows = sqlx::query(
        "SELECT kind, config_json, secrets_encrypted FROM connectors
         WHERE enabled = 1 AND kind IN ('bolna')
         ORDER BY updated_at DESC, created_at DESC",
    )
    .fetch_all(&state.pool)
    .await
    .unwrap_or_default();

    for row in db_rows {
        let kind: String = row.get("kind");
        if kind != "bolna" {
            continue;
        }
        let cfg_s: String = row.get("config_json");
        let enc_s: String = row.get("secrets_encrypted");
        let config: Value = serde_json::from_str(&cfg_s).unwrap_or_else(|_| json!({}));
        let secrets = decrypt_secrets_with_fallback(
            &state.config.connector_encryption_key,
            Some(&state.config.session_secret),
            &enc_s,
        )
        .map(|(s, _)| s)
        .unwrap_or_default();

        let agent_id = str_cfg(&config, "agent_id").map(|s| s.to_string());
        let api_key = secret_val(&secrets, "api_key");
        let base_url = str_cfg(&config, "base_url")
            .unwrap_or(&state.config.bolna_base_url)
            .to_string();
        let from_number = str_cfg(&config, "from_number").map(|s| s.to_string());
        let webhook_secret = secret_val(&secrets, "webhook_secret")
            .or_else(|| state.config.bolna_webhook_secret.clone());
        let allowed_ips =
            parse_allowed_ips_from_config(&config, &state.config.bolna_webhook_allowed_ips);

        if let (Some(agent_id), Some(api_key)) = (agent_id, api_key) {
            let is_mock = base_url.starts_with("mock://");
            if state.config.is_demo() || is_mock {
                return ResolvedVoiceProvider {
                    provider: Arc::new(SimulatedVoiceProvider::new()),
                    provider_name: "bolna".to_string(),
                    configured: true,
                    mode: "simulated",
                    base_url,
                    config_source: "connector",
                };
            }
            return ResolvedVoiceProvider {
                provider: Arc::new(BolnaVoiceProvider::new(
                    base_url.clone(),
                    agent_id,
                    api_key,
                    from_number,
                    webhook_secret,
                    allowed_ips,
                )),
                provider_name: "bolna".to_string(),
                configured: true,
                mode: "live",
                base_url,
                config_source: "connector",
            };
        }
    }

    if let (Some(api_key), Some(agent_id)) = (
        state.config.bolna_api_key.clone(),
        state.config.bolna_agent_id.clone(),
    ) {
        let base_url = state.config.bolna_base_url.clone();
        let is_mock = base_url.starts_with("mock://");
        if state.config.is_demo() || is_mock {
            return ResolvedVoiceProvider {
                provider: Arc::new(SimulatedVoiceProvider::new()),
                provider_name: "bolna".to_string(),
                configured: true,
                mode: "simulated",
                base_url,
                config_source: "env",
            };
        }
        return ResolvedVoiceProvider {
            provider: Arc::new(BolnaVoiceProvider::new(
                base_url.clone(),
                agent_id,
                api_key,
                state.config.bolna_from_number.clone(),
                state.config.bolna_webhook_secret.clone(),
                state.config.bolna_webhook_allowed_ips.clone(),
            )),
            provider_name: "bolna".to_string(),
            configured: true,
            mode: "live",
            base_url,
            config_source: "env",
        };
    }

    ResolvedVoiceProvider {
        provider: Arc::new(SimulatedVoiceProvider::new()),
        provider_name: "simulated".to_string(),
        configured: false,
        mode: if state.config.is_demo() {
            "simulated"
        } else {
            "dry_run"
        },
        base_url: state.config.bolna_base_url.clone(),
        config_source: "none",
    }
}

/// Resolve candidate voice providers for authenticating incoming webhooks on `/api/webhooks/voice/:provider`.
/// Returns `None` if `provider` is unknown. Otherwise returns enabled DB connectors first, followed by env fallback.
pub async fn resolve_webhook_voice_providers(
    state: &AppState,
    provider: &str,
) -> Option<Vec<Arc<dyn VoiceProvider>>> {
    let normalized = provider.trim().to_lowercase();
    if normalized != "bolna" {
        return None;
    }

    let mut candidates: Vec<Arc<dyn VoiceProvider>> = Vec::new();

    let db_rows = sqlx::query(
        "SELECT config_json, secrets_encrypted FROM connectors
         WHERE enabled = 1 AND kind = ?
         ORDER BY updated_at DESC, created_at DESC",
    )
    .bind(&normalized)
    .fetch_all(&state.pool)
    .await
    .unwrap_or_default();

    for row in db_rows {
        let cfg_s: String = row.get("config_json");
        let enc_s: String = row.get("secrets_encrypted");
        let config: Value = serde_json::from_str(&cfg_s).unwrap_or_else(|_| json!({}));
        let secrets = decrypt_secrets_with_fallback(
            &state.config.connector_encryption_key,
            Some(&state.config.session_secret),
            &enc_s,
        )
        .map(|(s, _)| s)
        .unwrap_or_default();

        if let Some(wh_secret) = secret_val(&secrets, "webhook_secret") {
            let base_url = str_cfg(&config, "base_url")
                .unwrap_or(&state.config.bolna_base_url)
                .to_string();
            let agent_id = str_cfg(&config, "agent_id").unwrap_or("").to_string();
            let api_key = secret_val(&secrets, "api_key").unwrap_or_default();
            let from_number = str_cfg(&config, "from_number").map(|s| s.to_string());
            let allowed_ips =
                parse_allowed_ips_from_config(&config, &state.config.bolna_webhook_allowed_ips);
            candidates.push(Arc::new(BolnaVoiceProvider::new(
                base_url,
                agent_id,
                api_key,
                from_number,
                Some(wh_secret),
                allowed_ips,
            )));
        }
    }

    if let Some(env_secret) = state.config.bolna_webhook_secret.clone() {
        candidates.push(Arc::new(BolnaVoiceProvider::new(
            state.config.bolna_base_url.clone(),
            state.config.bolna_agent_id.clone().unwrap_or_default(),
            state.config.bolna_api_key.clone().unwrap_or_default(),
            state.config.bolna_from_number.clone(),
            Some(env_secret),
            state.config.bolna_webhook_allowed_ips.clone(),
        )));
    }

    Some(candidates)
}
