use reqwest::header::{ACCEPT, CONTENT_TYPE};
use reqwest::Client;
use serde_json::{json, Value};
use std::future::Future;
use std::time::Duration;
use uuid::Uuid;

use super::protocol::{
    parse_streamable_response, JsonRpcNotification, JsonRpcRequest, McpInitializeResult,
    McpToolCallResult, McpToolDefinition, McpToolsListResult, DEFAULT_MCP_PROTOCOL_VERSION,
};
use super::security::validate_mcp_endpoint_async;
use super::McpError;

const MCP_SESSION_HEADER: &str = "Mcp-Session-Id";
const MCP_PROTOCOL_HEADER: &str = "MCP-Protocol-Version";
const MAX_LIST_PAGES: usize = 20;

#[derive(Debug, Clone)]
pub enum McpAuth {
    None,
    Bearer(String),
    ApiKey { header: String, value: String },
}

#[derive(Debug, Clone)]
pub struct McpClientConfig {
    pub endpoint_url: String,
    pub auth: McpAuth,
    pub timeout: Duration,
    pub protocol_version: String,
    pub is_production: bool,
}

impl McpClientConfig {
    pub fn new(endpoint_url: impl Into<String>, is_production: bool) -> Self {
        Self {
            endpoint_url: endpoint_url.into(),
            auth: McpAuth::None,
            timeout: Duration::from_millis(15_000),
            protocol_version: DEFAULT_MCP_PROTOCOL_VERSION.to_string(),
            is_production,
        }
    }
}

pub struct McpHttpClient {
    http: Client,
    config: McpClientConfig,
}

impl McpHttpClient {
    pub fn new(config: McpClientConfig) -> Result<Self, McpError> {
        let http = Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .user_agent("Standly-MCP/1.0")
            .build()
            .map_err(|e| McpError::Transport(format!("failed to build HTTP client: {e}")))?;
        Ok(Self { http, config })
    }

    fn apply_headers(
        &self,
        mut req: reqwest::RequestBuilder,
        session_id: Option<&str>,
    ) -> reqwest::RequestBuilder {
        req = req
            .header(CONTENT_TYPE, "application/json")
            .header(ACCEPT, "application/json, text/event-stream")
            .header(MCP_PROTOCOL_HEADER, &self.config.protocol_version);
        if let Some(sid) = session_id {
            req = req.header(MCP_SESSION_HEADER, sid);
        }
        match &self.config.auth {
            McpAuth::None => req,
            McpAuth::Bearer(tok) => req.bearer_auth(tok),
            McpAuth::ApiKey { header, value } => req.header(header.as_str(), value.as_str()),
        }
    }

    async fn ensure_safe_endpoint(&self) -> Result<(), McpError> {
        validate_mcp_endpoint_async(&self.config.endpoint_url, self.config.is_production)
            .await
            .map(|_| ())
            .map_err(McpError::SecurityViolation)
    }

    async fn send_jsonrpc(
        &self,
        session_id: Option<&str>,
        request: &JsonRpcRequest,
    ) -> Result<(Value, Option<String>), McpError> {
        self.ensure_safe_endpoint().await?;

        let resp = self
            .apply_headers(self.http.post(&self.config.endpoint_url), session_id)
            .json(request)
            .send()
            .await
            .map_err(|e| McpError::Transport(format!("MCP HTTP request failed: {e}")))?;

        let status = resp.status();
        let new_session_id = resp
            .headers()
            .get(MCP_SESSION_HEADER)
            .and_then(|v| v.to_str().ok())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let content_type = resp
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("application/json")
            .to_string();

        let body = resp
            .text()
            .await
            .map_err(|e| McpError::Transport(format!("failed reading MCP response body: {e}")))?;

        if !status.is_success() {
            return Err(McpError::HttpStatus {
                status: status.as_u16(),
                body: body.chars().take(500).collect(),
            });
        }

        let rpc_resp = parse_streamable_response(&content_type, &body, &request.id)
            .map_err(McpError::Protocol)?;

        if let Some(err) = rpc_resp.error {
            return Err(McpError::JsonRpc {
                code: err.code,
                message: err.message,
                data: err.data,
            });
        }

        let result = rpc_resp.result.ok_or_else(|| {
            McpError::Protocol("JSON-RPC response missing both result and error".into())
        })?;

        Ok((result, new_session_id))
    }

    async fn send_notification(
        &self,
        session_id: Option<&str>,
        notification: &JsonRpcNotification,
        timeout: Duration,
    ) -> bool {
        if self.ensure_safe_endpoint().await.is_err() {
            return false;
        }
        let req = self
            .apply_headers(self.http.post(&self.config.endpoint_url), session_id)
            .json(notification);
        matches!(
            tokio::time::timeout(timeout, req.send()).await,
            Ok(Ok(resp)) if resp.status().is_success()
        )
    }

    pub async fn initialize(&self) -> Result<McpInitializeResult, McpError> {
        let req_id = Value::String(format!("init-{}", Uuid::new_v4()));
        let req = JsonRpcRequest::new(
            req_id,
            "initialize",
            Some(json!({
                "protocolVersion": self.config.protocol_version,
                "capabilities": {},
                "clientInfo": {
                    "name": "standly-api",
                    "version": env!("CARGO_PKG_VERSION"),
                }
            })),
        );

        let (result_val, session_id) =
            tokio::time::timeout(self.config.timeout, self.send_jsonrpc(None, &req))
                .await
                .map_err(|_| McpError::Timeout {
                    request_id: req.id.clone(),
                    timeout_ms: self.config.timeout.as_millis() as u64,
                    cancelled_notified: false,
                })??;

        let mut init: McpInitializeResult = serde_json::from_value(result_val)
            .map_err(|e| McpError::Protocol(format!("invalid initialize result: {e}")))?;
        init.session_id = session_id;

        // Best-effort notifications/initialized per MCP lifecycle spec
        let notif = JsonRpcNotification::new("notifications/initialized", None);
        let _ = self
            .send_notification(init.session_id.as_deref(), &notif, Duration::from_secs(2))
            .await;

        Ok(init)
    }

    pub async fn list_tools(
        &self,
        session_id: Option<&str>,
    ) -> Result<Vec<McpToolDefinition>, McpError> {
        let mut all_tools = Vec::new();
        let mut cursor: Option<String> = None;

        for _ in 0..MAX_LIST_PAGES {
            let req_id = Value::String(format!("list-{}", Uuid::new_v4()));
            let params = cursor.as_ref().map(|c| json!({ "cursor": c }));
            let req = JsonRpcRequest::new(req_id, "tools/list", params);

            let (result_val, _) =
                tokio::time::timeout(self.config.timeout, self.send_jsonrpc(session_id, &req))
                    .await
                    .map_err(|_| McpError::Timeout {
                        request_id: req.id.clone(),
                        timeout_ms: self.config.timeout.as_millis() as u64,
                        cancelled_notified: false,
                    })??;

            let page: McpToolsListResult = serde_json::from_value(result_val)
                .map_err(|e| McpError::Protocol(format!("invalid tools/list result: {e}")))?;
            all_tools.extend(page.tools);

            match page.next_cursor {
                Some(next) if !next.is_empty() => cursor = Some(next),
                _ => break,
            }
        }

        Ok(all_tools)
    }

    pub async fn send_cancelled_notification(
        &self,
        session_id: Option<&str>,
        request_id: &Value,
        reason: &str,
    ) -> bool {
        let notif = JsonRpcNotification::new(
            "notifications/cancelled",
            Some(json!({
                "requestId": request_id,
                "reason": reason,
            })),
        );
        self.send_notification(session_id, &notif, Duration::from_secs(2))
            .await
    }

    pub async fn call_tool(
        &self,
        session_id: Option<&str>,
        tool_name: &str,
        arguments: Value,
        timeout_override: Option<Duration>,
    ) -> Result<McpToolCallResult, McpError> {
        self.call_tool_cancellable(
            session_id,
            tool_name,
            arguments,
            timeout_override,
            std::future::pending::<()>(),
        )
        .await
    }

    pub async fn call_tool_cancellable<F>(
        &self,
        session_id: Option<&str>,
        tool_name: &str,
        arguments: Value,
        timeout_override: Option<Duration>,
        cancel_signal: F,
    ) -> Result<McpToolCallResult, McpError>
    where
        F: Future<Output = ()>,
    {
        let timeout = timeout_override.unwrap_or(self.config.timeout);
        let req_id = Value::String(format!("call-{}", Uuid::new_v4()));
        let req = JsonRpcRequest::new(
            req_id.clone(),
            "tools/call",
            Some(json!({
                "name": tool_name,
                "arguments": arguments,
            })),
        );

        let rpc_fut = self.send_jsonrpc(session_id, &req);
        tokio::pin!(rpc_fut);
        tokio::pin!(cancel_signal);

        let outcome = tokio::select! {
            biased;
            _ = &mut cancel_signal => {
                // Dropping rpc_fut cancels the in-flight reqwest future cleanly.
                Err(CancelKind::Cancelled)
            }
            res = tokio::time::timeout(timeout, &mut rpc_fut) => {
                match res {
                    Ok(inner) => Ok(inner),
                    Err(_) => Err(CancelKind::TimedOut),
                }
            }
        };

        match outcome {
            Ok(Ok((result_val, _))) => {
                let call_res: McpToolCallResult = serde_json::from_value(result_val)
                    .map_err(|e| McpError::Protocol(format!("invalid tools/call result: {e}")))?;
                Ok(call_res)
            }
            Ok(Err(err)) => Err(err),
            Err(CancelKind::TimedOut) => {
                let timeout_ms = timeout.as_millis() as u64;
                let reason = format!("Request timed out after {timeout_ms}ms");
                let notified = self
                    .send_cancelled_notification(session_id, &req_id, &reason)
                    .await;
                Err(McpError::Timeout {
                    request_id: req_id,
                    timeout_ms,
                    cancelled_notified: notified,
                })
            }
            Err(CancelKind::Cancelled) => {
                let notified = self
                    .send_cancelled_notification(session_id, &req_id, "Request cancelled by caller")
                    .await;
                Err(McpError::Cancelled {
                    request_id: req_id,
                    cancelled_notified: notified,
                })
            }
        }
    }
}

enum CancelKind {
    TimedOut,
    Cancelled,
}
