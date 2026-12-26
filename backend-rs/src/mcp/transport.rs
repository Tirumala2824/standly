use reqwest::Client;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::watch;

use crate::connectors::crypto::resolve_secret_value;
use crate::mcp::protocol::{
    DiscoverySnapshot, JsonRpcNotification, JsonRpcRequest, JsonRpcResponse, McpPromptSpec,
    McpResourceSpec, McpToolSpec, MCP_PROTOCOL_VERSION,
};

const MAX_LINE_BYTES: usize = 4 * 1024 * 1024; // 4 MiB safety cap per JSON-RPC message

#[derive(Debug, Clone)]
pub struct McpServerRuntime {
    pub id: String,
    pub name: String,
    pub transport: String,
    pub url: Option<String>,
    pub command: Option<String>,
    pub args: Vec<String>,
    pub env_keys: Vec<String>,
    pub headers: HashMap<String, String>,
    pub secrets: HashMap<String, String>,
    pub timeout_ms: u64,
}

#[derive(Debug, thiserror::Error)]
pub enum McpTransportError {
    #[error("validation error: {0}")]
    Validation(String),
    #[error("cancelled: {0}")]
    Cancelled(String),
    #[error("timed out after {0} ms")]
    Timeout(u64),
    #[error("upstream MCP error: {0}")]
    Upstream(String),
}

/// Validate a stdio command against the explicit admin allowlist from `STANDLY_MCP_STDIO_ALLOWLIST`.
pub fn validate_stdio_command(command: &str, allowlist: &[String]) -> Result<(), String> {
    let trimmed = command.trim();
    if trimmed.is_empty() {
        return Err("Stdio command is required".into());
    }
    if trimmed.contains("..") || trimmed.contains('\0') {
        return Err("Stdio command contains forbidden path traversal or null bytes".into());
    }
    if allowlist.is_empty() {
        return Err(
            "Stdio MCP transport is disabled because STANDLY_MCP_STDIO_ALLOWLIST is empty".into(),
        );
    }

    let cmd_path = Path::new(trimmed);
    let cmd_file = cmd_path.file_name().and_then(|s| s.to_str());
    let cmd_canon = std::fs::canonicalize(cmd_path).ok();

    for entry in allowlist {
        let e = entry.trim();
        if e.is_empty() {
            continue;
        }
        if e == trimmed {
            return Ok(());
        }
        if !e.contains('/') && !e.contains('\\') && cmd_file == Some(e) {
            return Ok(());
        }
        if let (Some(ref cc), Ok(ec)) = (&cmd_canon, std::fs::canonicalize(e)) {
            if cc == &ec {
                return Ok(());
            }
        }
    }

    Err(format!(
        "Stdio executable '{trimmed}' is not in STANDLY_MCP_STDIO_ALLOWLIST"
    ))
}

fn initialize_params() -> Value {
    json!({
        "protocolVersion": MCP_PROTOCOL_VERSION,
        "capabilities": {},
        "clientInfo": {
            "name": "standly-mcp-gateway",
            "version": "1.0.0"
        }
    })
}

fn build_http_headers(
    headers: &HashMap<String, String>,
    secrets: &HashMap<String, String>,
    session_id: Option<&str>,
    request_id: Option<&str>,
) -> Vec<(String, String)> {
    let mut out = Vec::new();
    out.push((
        "Accept".into(),
        "application/json, text/event-stream".into(),
    ));
    out.push(("Content-Type".into(), "application/json".into()));
    if let Some(sid) = session_id {
        out.push(("Mcp-Session-Id".into(), sid.to_string()));
    }
    if let Some(rid) = request_id {
        out.push(("X-Request-Id".into(), rid.to_string()));
    }
    for (k, v) in headers {
        if !k.trim().is_empty() {
            out.push((k.trim().to_string(), v.clone()));
        }
    }
    // Resolve standard secret keys into HTTP auth headers
    for (k, raw) in secrets {
        let Some(val) = resolve_secret_value(raw) else {
            continue;
        };
        match k.as_str() {
            "bearer_token" | "api_key" => {
                out.push(("Authorization".into(), format!("Bearer {val}")));
            }
            "authorization" | "Authorization" => {
                out.push(("Authorization".into(), val));
            }
            other if other.to_lowercase().starts_with("header:") => {
                let hdr_name = other[7..].trim();
                if !hdr_name.is_empty() {
                    out.push((hdr_name.to_string(), val));
                }
            }
            other => {
                out.push((format!("X-Mcp-Secret-{other}"), val));
            }
        }
    }
    out
}

fn parse_streamable_http_body(
    content_type: &str,
    body_text: &str,
) -> Result<JsonRpcResponse, String> {
    if content_type.contains("text/event-stream") {
        let mut last_json: Option<JsonRpcResponse> = None;
        for line in body_text.lines() {
            let trimmed = line.trim();
            if let Some(data) = trimmed.strip_prefix("data:") {
                let data = data.trim();
                if data.is_empty() || data == "[DONE]" {
                    continue;
                }
                if let Ok(resp) = serde_json::from_str::<JsonRpcResponse>(data) {
                    if resp.result.is_some() || resp.error.is_some() {
                        last_json = Some(resp);
                    }
                }
            }
        }
        last_json.ok_or_else(|| "SSE stream contained no JSON-RPC response".into())
    } else {
        serde_json::from_str::<JsonRpcResponse>(body_text)
            .map_err(|e| format!("invalid JSON-RPC response: {e}"))
    }
}

async fn http_send_request(
    http: &Client,
    url: &str,
    headers: &[(String, String)],
    req: &JsonRpcRequest,
) -> Result<(JsonRpcResponse, Option<String>), McpTransportError> {
    let mut builder = http.post(url);
    for (k, v) in headers {
        builder = builder.header(k.as_str(), v.as_str());
    }
    let resp = builder
        .json(req)
        .send()
        .await
        .map_err(|e| McpTransportError::Upstream(format!("HTTP transport failed: {e}")))?;
    let status = resp.status();
    let session_id = resp
        .headers()
        .get("mcp-session-id")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());
    let content_type = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("application/json")
        .to_string();
    let text = resp
        .text()
        .await
        .map_err(|e| McpTransportError::Upstream(format!("failed reading HTTP body: {e}")))?;
    if !status.is_success() {
        return Err(McpTransportError::Upstream(format!(
            "HTTP {} from MCP server",
            status.as_u16()
        )));
    }
    let parsed =
        parse_streamable_http_body(&content_type, &text).map_err(McpTransportError::Upstream)?;
    Ok((parsed, session_id))
}

async fn http_send_notification(
    http: &Client,
    url: &str,
    headers: &[(String, String)],
    notif: &JsonRpcNotification,
) {
    let mut builder = http.post(url).timeout(Duration::from_secs(3));
    for (k, v) in headers {
        builder = builder.header(k.as_str(), v.as_str());
    }
    let _ = builder.json(notif).send().await;
}

pub async fn http_initialize_and_discover(
    http: &Client,
    cfg: &McpServerRuntime,
    request_id: Option<&str>,
) -> Result<DiscoverySnapshot, McpTransportError> {
    let url = cfg
        .url
        .as_deref()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| McpTransportError::Validation("Streamable HTTP url is required".into()))?;
    let timeout = Duration::from_millis(cfg.timeout_ms.max(500));

    let fut = async {
        let init_headers = build_http_headers(&cfg.headers, &cfg.secrets, None, request_id);
        let init_req = JsonRpcRequest::new(1, "initialize", Some(initialize_params()));
        let (init_resp, session_id) =
            http_send_request(http, url, &init_headers, &init_req).await?;
        if let Some(err) = init_resp.error {
            return Err(McpTransportError::Upstream(format!(
                "initialize error ({}): {}",
                err.code, err.message
            )));
        }
        let init_result = init_resp.result.unwrap_or_else(|| json!({}));
        let protocol_version = init_result
            .get("protocolVersion")
            .and_then(|v| v.as_str())
            .unwrap_or(MCP_PROTOCOL_VERSION)
            .to_string();
        let server_info = init_result
            .get("serverInfo")
            .cloned()
            .unwrap_or_else(|| json!({}));
        let capabilities = init_result
            .get("capabilities")
            .cloned()
            .unwrap_or_else(|| json!({}));

        let session_headers = build_http_headers(
            &cfg.headers,
            &cfg.secrets,
            session_id.as_deref(),
            request_id,
        );
        http_send_notification(
            http,
            url,
            &session_headers,
            &JsonRpcNotification::new("notifications/initialized", None),
        )
        .await;

        let mut tools = Vec::new();
        if let Ok((resp, _)) = http_send_request(
            http,
            url,
            &session_headers,
            &JsonRpcRequest::new(2, "tools/list", Some(json!({}))),
        )
        .await
        {
            if let Some(res) = resp.result {
                if let Some(arr) = res.get("tools") {
                    tools = serde_json::from_value(arr.clone()).unwrap_or_default();
                }
            }
        }

        let mut resources = Vec::new();
        if capabilities.get("resources").is_some() {
            if let Ok((resp, _)) = http_send_request(
                http,
                url,
                &session_headers,
                &JsonRpcRequest::new(3, "resources/list", Some(json!({}))),
            )
            .await
            {
                if let Some(res) = resp.result {
                    if let Some(arr) = res.get("resources") {
                        resources = serde_json::from_value(arr.clone()).unwrap_or_default();
                    }
                }
            }
        }

        let mut prompts = Vec::new();
        if capabilities.get("prompts").is_some() {
            if let Ok((resp, _)) = http_send_request(
                http,
                url,
                &session_headers,
                &JsonRpcRequest::new(4, "prompts/list", Some(json!({}))),
            )
            .await
            {
                if let Some(res) = resp.result {
                    if let Some(arr) = res.get("prompts") {
                        prompts = serde_json::from_value(arr.clone()).unwrap_or_default();
                    }
                }
            }
        }

        Ok(DiscoverySnapshot {
            protocol_version,
            server_info,
            capabilities,
            tools,
            resources,
            prompts,
        })
    };

    tokio::time::timeout(timeout, fut)
        .await
        .map_err(|_| McpTransportError::Timeout(cfg.timeout_ms))?
}

pub async fn http_call_tool(
    http: &Client,
    cfg: &McpServerRuntime,
    tool_name: &str,
    arguments: Value,
    rpc_id: &str,
    request_id: Option<&str>,
    mut cancel_rx: watch::Receiver<bool>,
) -> Result<Value, McpTransportError> {
    let url = cfg
        .url
        .as_deref()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| McpTransportError::Validation("Streamable HTTP url is required".into()))?;
    let timeout = Duration::from_millis(cfg.timeout_ms.max(500));

    // Handshake first
    let init_headers = build_http_headers(&cfg.headers, &cfg.secrets, None, request_id);
    let init_req = JsonRpcRequest::new("init", "initialize", Some(initialize_params()));
    let (init_resp, session_id) = tokio::time::timeout(
        timeout,
        http_send_request(http, url, &init_headers, &init_req),
    )
    .await
    .map_err(|_| McpTransportError::Timeout(cfg.timeout_ms))??;
    if let Some(err) = init_resp.error {
        return Err(McpTransportError::Upstream(format!(
            "initialize error ({}): {}",
            err.code, err.message
        )));
    }
    let session_headers = build_http_headers(
        &cfg.headers,
        &cfg.secrets,
        session_id.as_deref(),
        request_id,
    );
    http_send_notification(
        http,
        url,
        &session_headers,
        &JsonRpcNotification::new("notifications/initialized", None),
    )
    .await;

    let call_req = JsonRpcRequest::new(
        rpc_id,
        "tools/call",
        Some(json!({ "name": tool_name, "arguments": arguments })),
    );
    let call_fut = http_send_request(http, url, &session_headers, &call_req);
    tokio::pin!(call_fut);

    let sleep = tokio::time::sleep(timeout);
    tokio::pin!(sleep);

    let outcome = tokio::select! {
        res = &mut call_fut => res.map(|(r, _)| r),
        _ = &mut sleep => {
            let cancel_notif = JsonRpcNotification::new(
                "notifications/cancelled",
                Some(json!({ "requestId": rpc_id, "reason": "timeout" })),
            );
            http_send_notification(http, url, &session_headers, &cancel_notif).await;
            return Err(McpTransportError::Timeout(cfg.timeout_ms));
        }
        _ = cancel_rx.changed() => {
            let cancel_notif = JsonRpcNotification::new(
                "notifications/cancelled",
                Some(json!({ "requestId": rpc_id, "reason": "client_cancelled" })),
            );
            http_send_notification(http, url, &session_headers, &cancel_notif).await;
            return Err(McpTransportError::Cancelled("Invocation cancelled by caller".into()));
        }
    };

    let resp = outcome?;
    if let Some(err) = resp.error {
        return Err(McpTransportError::Upstream(format!(
            "MCP error ({}): {}",
            err.code, err.message
        )));
    }
    Ok(resp.result.unwrap_or_else(|| json!({})))
}

fn spawn_stdio_child(
    cfg: &McpServerRuntime,
    allowlist: &[String],
) -> Result<Child, McpTransportError> {
    let command = cfg
        .command
        .as_deref()
        .ok_or_else(|| McpTransportError::Validation("Stdio command is required".into()))?;
    validate_stdio_command(command, allowlist).map_err(McpTransportError::Validation)?;

    let mut cmd = Command::new(command.trim());
    cmd.args(&cfg.args)
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);

    // Provide minimal PATH if not explicitly set so allowlisted interpreters work safely
    if let Ok(path) = std::env::var("PATH") {
        cmd.env("PATH", path);
    }
    // Pass only explicitly allowlisted host env keys
    for key in &cfg.env_keys {
        let k = key.trim();
        if !k.is_empty() {
            if let Ok(v) = std::env::var(k) {
                cmd.env(k, v);
            }
        }
    }
    // Inject resolved secrets as environment variables
    for (k, raw) in &cfg.secrets {
        if let Some(v) = resolve_secret_value(raw) {
            cmd.env(k.trim(), v);
        }
    }

    cmd.spawn()
        .map_err(|e| McpTransportError::Upstream(format!("failed to spawn stdio MCP server: {e}")))
}

async fn stdio_write_json<T: serde::Serialize>(
    stdin: &mut tokio::process::ChildStdin,
    msg: &T,
) -> Result<(), McpTransportError> {
    let mut line = serde_json::to_string(msg)
        .map_err(|e| McpTransportError::Upstream(format!("serialize error: {e}")))?;
    line.push('\n');
    stdin
        .write_all(line.as_bytes())
        .await
        .map_err(|e| McpTransportError::Upstream(format!("stdio write failed: {e}")))?;
    stdin
        .flush()
        .await
        .map_err(|e| McpTransportError::Upstream(format!("stdio flush failed: {e}")))?;
    Ok(())
}

async fn stdio_read_response_for_id(
    reader: &mut BufReader<tokio::process::ChildStdout>,
    expected_id: &Value,
) -> Result<JsonRpcResponse, McpTransportError> {
    let mut buf = String::new();
    loop {
        buf.clear();
        let n = reader
            .read_line(&mut buf)
            .await
            .map_err(|e| McpTransportError::Upstream(format!("stdio read failed: {e}")))?;
        if n == 0 {
            return Err(McpTransportError::Upstream(
                "stdio MCP server closed stdout unexpectedly".into(),
            ));
        }
        if buf.len() > MAX_LINE_BYTES {
            return Err(McpTransportError::Upstream(
                "stdio MCP response exceeded maximum message size".into(),
            ));
        }
        let trimmed = buf.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Ok(resp) = serde_json::from_str::<JsonRpcResponse>(trimmed) {
            if &resp.id == expected_id {
                return Ok(resp);
            }
        }
    }
}

async fn cleanup_child(mut child: Child) {
    let _ = child.kill().await;
    let _ = child.wait().await;
}

pub async fn stdio_initialize_and_discover(
    cfg: &McpServerRuntime,
    allowlist: &[String],
) -> Result<DiscoverySnapshot, McpTransportError> {
    let mut child = spawn_stdio_child(cfg, allowlist)?;
    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| McpTransportError::Upstream("missing child stdin".into()))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| McpTransportError::Upstream("missing child stdout".into()))?;
    let mut reader = BufReader::new(stdout);
    let timeout = Duration::from_millis(cfg.timeout_ms.max(500));

    let res = tokio::time::timeout(timeout, async {
        let init_req = JsonRpcRequest::new(1, "initialize", Some(initialize_params()));
        stdio_write_json(&mut stdin, &init_req).await?;
        let init_resp = stdio_read_response_for_id(&mut reader, &json!(1)).await?;
        if let Some(err) = init_resp.error {
            return Err(McpTransportError::Upstream(format!(
                "initialize error ({}): {}",
                err.code, err.message
            )));
        }
        let init_result = init_resp.result.unwrap_or_else(|| json!({}));
        let protocol_version = init_result
            .get("protocolVersion")
            .and_then(|v| v.as_str())
            .unwrap_or(MCP_PROTOCOL_VERSION)
            .to_string();
        let server_info = init_result
            .get("serverInfo")
            .cloned()
            .unwrap_or_else(|| json!({}));
        let capabilities = init_result
            .get("capabilities")
            .cloned()
            .unwrap_or_else(|| json!({}));

        stdio_write_json(
            &mut stdin,
            &JsonRpcNotification::new("notifications/initialized", None),
        )
        .await?;

        let mut tools: Vec<McpToolSpec> = Vec::new();
        stdio_write_json(
            &mut stdin,
            &JsonRpcRequest::new(2, "tools/list", Some(json!({}))),
        )
        .await?;
        if let Ok(resp) = stdio_read_response_for_id(&mut reader, &json!(2)).await {
            if let Some(res) = resp.result {
                if let Some(arr) = res.get("tools") {
                    tools = serde_json::from_value(arr.clone()).unwrap_or_default();
                }
            }
        }

        let mut resources: Vec<McpResourceSpec> = Vec::new();
        if capabilities.get("resources").is_some() {
            stdio_write_json(
                &mut stdin,
                &JsonRpcRequest::new(3, "resources/list", Some(json!({}))),
            )
            .await?;
            if let Ok(resp) = stdio_read_response_for_id(&mut reader, &json!(3)).await {
                if let Some(res) = resp.result {
                    if let Some(arr) = res.get("resources") {
                        resources = serde_json::from_value(arr.clone()).unwrap_or_default();
                    }
                }
            }
        }

        let mut prompts: Vec<McpPromptSpec> = Vec::new();
        if capabilities.get("prompts").is_some() {
            stdio_write_json(
                &mut stdin,
                &JsonRpcRequest::new(4, "prompts/list", Some(json!({}))),
            )
            .await?;
            if let Ok(resp) = stdio_read_response_for_id(&mut reader, &json!(4)).await {
                if let Some(res) = resp.result {
                    if let Some(arr) = res.get("prompts") {
                        prompts = serde_json::from_value(arr.clone()).unwrap_or_default();
                    }
                }
            }
        }

        Ok(DiscoverySnapshot {
            protocol_version,
            server_info,
            capabilities,
            tools,
            resources,
            prompts,
        })
    })
    .await;

    drop(stdin);
    cleanup_child(child).await;
    res.map_err(|_| McpTransportError::Timeout(cfg.timeout_ms))?
}

pub async fn stdio_call_tool(
    cfg: &McpServerRuntime,
    allowlist: &[String],
    tool_name: &str,
    arguments: Value,
    rpc_id: &str,
    mut cancel_rx: watch::Receiver<bool>,
) -> Result<Value, McpTransportError> {
    let mut child = spawn_stdio_child(cfg, allowlist)?;
    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| McpTransportError::Upstream("missing child stdin".into()))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| McpTransportError::Upstream("missing child stdout".into()))?;
    let mut reader = BufReader::new(stdout);
    let timeout = Duration::from_millis(cfg.timeout_ms.max(500));

    // Handshake
    let init_res = tokio::time::timeout(timeout, async {
        let init_req = JsonRpcRequest::new("init", "initialize", Some(initialize_params()));
        stdio_write_json(&mut stdin, &init_req).await?;
        let init_resp = stdio_read_response_for_id(&mut reader, &json!("init")).await?;
        if let Some(err) = init_resp.error {
            return Err(McpTransportError::Upstream(format!(
                "initialize error ({}): {}",
                err.code, err.message
            )));
        }
        stdio_write_json(
            &mut stdin,
            &JsonRpcNotification::new("notifications/initialized", None),
        )
        .await?;
        Ok(())
    })
    .await;

    if let Err(_) | Ok(Err(_)) = init_res {
        drop(stdin);
        cleanup_child(child).await;
        return match init_res {
            Err(_) => Err(McpTransportError::Timeout(cfg.timeout_ms)),
            Ok(Err(e)) => Err(e),
            Ok(Ok(())) => unreachable!(),
        };
    }

    // Send tools/call
    let call_req = JsonRpcRequest::new(
        rpc_id,
        "tools/call",
        Some(json!({ "name": tool_name, "arguments": arguments })),
    );
    if let Err(e) = stdio_write_json(&mut stdin, &call_req).await {
        drop(stdin);
        cleanup_child(child).await;
        return Err(e);
    }

    let expected_id = json!(rpc_id);
    let read_fut = stdio_read_response_for_id(&mut reader, &expected_id);
    tokio::pin!(read_fut);
    let sleep = tokio::time::sleep(timeout);
    tokio::pin!(sleep);

    let outcome = tokio::select! {
        res = &mut read_fut => res,
        _ = &mut sleep => {
            let cancel_notif = JsonRpcNotification::new(
                "notifications/cancelled",
                Some(json!({ "requestId": rpc_id, "reason": "timeout" })),
            );
            let _ = stdio_write_json(&mut stdin, &cancel_notif).await;
            tokio::time::sleep(Duration::from_millis(50)).await;
            drop(stdin);
            cleanup_child(child).await;
            return Err(McpTransportError::Timeout(cfg.timeout_ms));
        }
        _ = cancel_rx.changed() => {
            let cancel_notif = JsonRpcNotification::new(
                "notifications/cancelled",
                Some(json!({ "requestId": rpc_id, "reason": "client_cancelled" })),
            );
            let _ = stdio_write_json(&mut stdin, &cancel_notif).await;
            tokio::time::sleep(Duration::from_millis(50)).await;
            drop(stdin);
            cleanup_child(child).await;
            return Err(McpTransportError::Cancelled("Invocation cancelled by caller".into()));
        }
    };

    drop(stdin);
    cleanup_child(child).await;

    let resp = outcome?;
    if let Some(err) = resp.error {
        return Err(McpTransportError::Upstream(format!(
            "MCP error ({}): {}",
            err.code, err.message
        )));
    }
    Ok(resp.result.unwrap_or_else(|| json!({})))
}
