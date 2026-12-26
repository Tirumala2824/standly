use async_trait::async_trait;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::time::{Duration, Instant};

use crate::connectors::crypto::resolve_secret_value;
use crate::connectors::{
    Connector, ConnectorDispatchResult, ConnectorFieldSpec, ConnectorTestResult,
};

use super::client::{McpAuth, McpClientConfig, McpHttpClient};
use super::protocol::DEFAULT_MCP_PROTOCOL_VERSION;
use super::security::validate_mcp_endpoint_sync;
use super::McpError;

pub const MCP_HTTP_KIND: &str = "mcp_http";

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

pub fn str_cfg<'a>(config: &'a Value, key: &str) -> Option<&'a str> {
    config
        .get(key)
        .and_then(|v| v.as_str())
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
}

pub fn parse_timeout_ms(config: &Value, default_timeout_ms: u64) -> Result<u64, String> {
    match config.get("timeout_ms") {
        None | Some(Value::Null) => Ok(default_timeout_ms),
        Some(Value::String(s)) if s.trim().is_empty() => Ok(default_timeout_ms),
        Some(Value::String(s)) => {
            let parsed = s
                .trim()
                .parse::<u64>()
                .map_err(|_| "timeout_ms must be a positive integer".to_string())?;
            if !(100..=300_000).contains(&parsed) {
                return Err("timeout_ms must be between 100 and 300000 ms".into());
            }
            Ok(parsed)
        }
        Some(Value::Number(n)) => {
            let parsed = n
                .as_u64()
                .ok_or_else(|| "timeout_ms must be a positive integer".to_string())?;
            if !(100..=300_000).contains(&parsed) {
                return Err("timeout_ms must be between 100 and 300000 ms".into());
            }
            Ok(parsed)
        }
        Some(_) => Err("timeout_ms must be a positive integer".into()),
    }
}

pub fn build_mcp_client_config(
    config: &Value,
    secrets: &HashMap<String, String>,
    is_production: bool,
    default_timeout_ms: u64,
) -> Result<McpClientConfig, String> {
    let endpoint_url =
        str_cfg(config, "endpoint_url").ok_or_else(|| "endpoint_url is required".to_string())?;
    validate_mcp_endpoint_sync(endpoint_url, is_production)?;

    let timeout_ms = parse_timeout_ms(config, default_timeout_ms)?;
    let protocol_version = str_cfg(config, "protocol_version")
        .unwrap_or(DEFAULT_MCP_PROTOCOL_VERSION)
        .to_string();

    let bearer = secrets
        .get("bearer_token")
        .and_then(|raw| resolve_secret_value(raw));
    let api_key = secrets
        .get("api_key")
        .and_then(|raw| resolve_secret_value(raw));

    let auth = if let Some(tok) = bearer {
        McpAuth::Bearer(tok)
    } else if let Some(key) = api_key {
        let header = str_cfg(config, "api_key_header")
            .unwrap_or("X-API-Key")
            .to_string();
        McpAuth::ApiKey { header, value: key }
    } else {
        McpAuth::None
    };

    Ok(McpClientConfig {
        endpoint_url: endpoint_url.to_string(),
        auth,
        timeout: Duration::from_millis(timeout_ms),
        protocol_version,
        is_production,
    })
}

pub struct McpHttpConnector {
    is_production: bool,
    default_timeout_ms: u64,
}

impl Default for McpHttpConnector {
    fn default() -> Self {
        Self::new(false, 15_000)
    }
}

impl McpHttpConnector {
    pub fn new(is_production: bool, default_timeout_ms: u64) -> Self {
        Self {
            is_production,
            default_timeout_ms,
        }
    }
}

#[async_trait]
impl Connector for McpHttpConnector {
    fn kind(&self) -> &'static str {
        MCP_HTTP_KIND
    }

    fn display_name(&self) -> &'static str {
        "MCP Server (Streamable HTTP)"
    }

    fn description(&self) -> &'static str {
        "Connect to a hosted remote Model Context Protocol (MCP) server over Streamable HTTP with tool discovery, JSON Schema validation, per-tool RBAC, and approval gates."
    }

    fn config_fields(&self) -> Vec<ConnectorFieldSpec> {
        vec![
            field(
                "endpoint_url",
                "MCP Endpoint URL",
                true,
                "https://mcp.example.com/mcp",
                "Remote Streamable HTTP MCP endpoint (HTTPS required in production)",
            ),
            field(
                "timeout_ms",
                "Timeout (ms)",
                false,
                "15000",
                "Per-request timeout in milliseconds (100–300000)",
            ),
            field(
                "api_key_header",
                "API Key Header",
                false,
                "X-API-Key",
                "Optional custom header name when using api_key secret",
            ),
            field(
                "protocol_version",
                "Protocol Version",
                false,
                DEFAULT_MCP_PROTOCOL_VERSION,
                "MCP protocol version sent in initialize handshake",
            ),
        ]
    }

    fn secret_fields(&self) -> Vec<ConnectorFieldSpec> {
        vec![
            field(
                "bearer_token",
                "Bearer Token",
                false,
                "env:MCP_BEARER_TOKEN",
                "Bearer token sent in Authorization header or env:VAR_NAME",
            ),
            field(
                "api_key",
                "API Key",
                false,
                "env:MCP_API_KEY",
                "API key sent in configured API Key Header or env:VAR_NAME",
            ),
        ]
    }

    fn validate(&self, config: &Value, _secrets: &HashMap<String, String>) -> Result<(), String> {
        let endpoint = str_cfg(config, "endpoint_url")
            .ok_or_else(|| "endpoint_url is required".to_string())?;
        validate_mcp_endpoint_sync(endpoint, self.is_production)?;
        parse_timeout_ms(config, self.default_timeout_ms)?;
        Ok(())
    }

    async fn health_check(
        &self,
        config: &Value,
        secrets: &HashMap<String, String>,
    ) -> ConnectorTestResult {
        let started = Instant::now();
        let client_cfg = match build_mcp_client_config(
            config,
            secrets,
            self.is_production,
            self.default_timeout_ms,
        ) {
            Ok(c) => c,
            Err(e) => {
                return ConnectorTestResult {
                    ok: false,
                    message: e,
                    latency_ms: started.elapsed().as_millis() as u64,
                };
            }
        };

        let client = match McpHttpClient::new(client_cfg) {
            Ok(c) => c,
            Err(e) => {
                return ConnectorTestResult {
                    ok: false,
                    message: e.to_string(),
                    latency_ms: started.elapsed().as_millis() as u64,
                };
            }
        };

        match client.initialize().await {
            Ok(init) => match client.list_tools(init.session_id.as_deref()).await {
                Ok(tools) => {
                    let server_label = init
                        .server_info
                        .map(|s| {
                            if s.version.is_empty() {
                                s.name
                            } else {
                                format!("{} {}", s.name, s.version)
                            }
                        })
                        .unwrap_or_else(|| "MCP server".into());
                    ConnectorTestResult {
                        ok: true,
                        message: format!(
                            "Initialized {server_label} (protocol {}); discovered {} tool(s)",
                            init.protocol_version,
                            tools.len()
                        ),
                        latency_ms: started.elapsed().as_millis() as u64,
                    }
                }
                Err(e) => ConnectorTestResult {
                    ok: false,
                    message: format!("MCP tools/list failed: {e}"),
                    latency_ms: started.elapsed().as_millis() as u64,
                },
            },
            Err(e) => ConnectorTestResult {
                ok: false,
                message: format!("MCP initialize failed: {e}"),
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
    ) -> ConnectorDispatchResult {
        let client_cfg = match build_mcp_client_config(
            config,
            secrets,
            self.is_production,
            self.default_timeout_ms,
        ) {
            Ok(c) => c,
            Err(e) => {
                return ConnectorDispatchResult {
                    delivered: false,
                    status_code: None,
                    message: e,
                };
            }
        };

        let client = match McpHttpClient::new(client_cfg) {
            Ok(c) => c,
            Err(e) => {
                return ConnectorDispatchResult {
                    delivered: false,
                    status_code: None,
                    message: e.to_string(),
                };
            }
        };

        let init = match client.initialize().await {
            Ok(i) => i,
            Err(e) => {
                return ConnectorDispatchResult {
                    delivered: false,
                    status_code: mcp_error_status(&e),
                    message: format!("MCP initialize failed: {e}"),
                };
            }
        };

        let args = if payload.is_null() {
            json!({})
        } else {
            payload.clone()
        };

        match client
            .call_tool(init.session_id.as_deref(), event, args, None)
            .await
        {
            Ok(res) => {
                let is_err = res.is_error.unwrap_or(false);
                ConnectorDispatchResult {
                    delivered: !is_err,
                    status_code: Some(if is_err { 422 } else { 200 }),
                    message: if is_err {
                        format!("MCP tool '{event}' returned an error result")
                    } else {
                        format!("MCP tool '{event}' executed successfully")
                    },
                }
            }
            Err(e) => ConnectorDispatchResult {
                delivered: false,
                status_code: mcp_error_status(&e),
                message: format!("MCP tool '{event}' failed: {e}"),
            },
        }
    }
}

fn mcp_error_status(err: &McpError) -> Option<u16> {
    match err {
        McpError::HttpStatus { status, .. } => Some(*status),
        McpError::Timeout { .. } => Some(504),
        McpError::Cancelled { .. } => Some(408),
        McpError::SecurityViolation(_) => Some(403),
        _ => None,
    }
}
