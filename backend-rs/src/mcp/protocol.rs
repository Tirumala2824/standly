use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub const DEFAULT_MCP_PROTOCOL_VERSION: &str = "2025-03-26";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JsonRpcRequest {
    pub jsonrpc: String,
    pub id: Value,
    pub method: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub params: Option<Value>,
}

impl JsonRpcRequest {
    pub fn new(id: Value, method: impl Into<String>, params: Option<Value>) -> Self {
        Self {
            jsonrpc: "2.0".to_string(),
            id,
            method: method.into(),
            params,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JsonRpcNotification {
    pub jsonrpc: String,
    pub method: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub params: Option<Value>,
}

impl JsonRpcNotification {
    pub fn new(method: impl Into<String>, params: Option<Value>) -> Self {
        Self {
            jsonrpc: "2.0".to_string(),
            method: method.into(),
            params,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JsonRpcError {
    pub code: i64,
    pub message: String,
    #[serde(default)]
    pub data: Option<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JsonRpcResponse {
    pub jsonrpc: String,
    #[serde(default)]
    pub id: Option<Value>,
    #[serde(default)]
    pub result: Option<Value>,
    #[serde(default)]
    pub error: Option<JsonRpcError>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpImplementationInfo {
    pub name: String,
    #[serde(default)]
    pub version: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpInitializeResult {
    pub protocol_version: String,
    #[serde(default)]
    pub capabilities: Value,
    #[serde(default)]
    pub server_info: Option<McpImplementationInfo>,
    #[serde(skip)]
    pub session_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpToolDefinition {
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default = "default_input_schema")]
    pub input_schema: Value,
}

fn default_input_schema() -> Value {
    json!({ "type": "object", "properties": {} })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpToolsListResult {
    #[serde(default)]
    pub tools: Vec<McpToolDefinition>,
    #[serde(default)]
    pub next_cursor: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpToolCallResult {
    #[serde(default)]
    pub content: Vec<Value>,
    #[serde(default)]
    pub is_error: Option<bool>,
    #[serde(default)]
    pub structured_content: Option<Value>,
}

/// Parse a Streamable HTTP response body, supporting both `application/json`
/// and `text/event-stream` (SSE) framing.
pub fn parse_streamable_response(
    content_type: &str,
    body: &str,
    expected_id: &Value,
) -> Result<JsonRpcResponse, String> {
    let ct = content_type.to_ascii_lowercase();
    if ct.contains("text/event-stream") {
        parse_sse_jsonrpc(body, expected_id)
    } else {
        serde_json::from_str::<JsonRpcResponse>(body)
            .map_err(|e| format!("invalid JSON-RPC response body: {e}"))
    }
}

fn parse_sse_jsonrpc(body: &str, expected_id: &Value) -> Result<JsonRpcResponse, String> {
    let mut fallback: Option<JsonRpcResponse> = None;
    let mut event_data_lines: Vec<&str> = Vec::new();

    for line in body.lines().chain(std::iter::once("")) {
        let trimmed = line.trim_end_matches('\r');
        if trimmed.is_empty() {
            if !event_data_lines.is_empty() {
                let payload = event_data_lines.join("\n");
                event_data_lines.clear();
                if let Ok(resp) = serde_json::from_str::<JsonRpcResponse>(&payload) {
                    if resp.id.as_ref() == Some(expected_id) {
                        return Ok(resp);
                    }
                    if resp.result.is_some() || resp.error.is_some() {
                        fallback = Some(resp);
                    }
                }
            }
        } else if let Some(rest) = trimmed.strip_prefix("data:") {
            event_data_lines.push(rest.trim_start());
        }
    }

    fallback.ok_or_else(|| "SSE stream did not contain a matching JSON-RPC response".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_json_response() {
        let body = r#"{"jsonrpc":"2.0","id":"req-1","result":{"tools":[]}}"#;
        let resp = parse_streamable_response("application/json", body, &json!("req-1")).unwrap();
        assert_eq!(resp.id, Some(json!("req-1")));
        assert!(resp.result.is_some());
    }

    #[test]
    fn parses_sse_response_matching_request_id() {
        let body = concat!(
            "event: message\n",
            "data: {\"jsonrpc\":\"2.0\",\"method\":\"notifications/progress\",\"params\":{}}\n\n",
            "event: message\n",
            "data: {\"jsonrpc\":\"2.0\",\"id\":\"req-42\",\"result\":{\"content\":[{\"type\":\"text\",\"text\":\"ok\"}]}}\n\n"
        );
        let resp =
            parse_streamable_response("text/event-stream; charset=utf-8", body, &json!("req-42"))
                .unwrap();
        assert_eq!(resp.id, Some(json!("req-42")));
        assert_eq!(
            resp.result.unwrap()["content"][0]["text"].as_str(),
            Some("ok")
        );
    }
}
