pub mod client;
pub mod connector;
pub mod protocol;
pub mod schema;
pub mod security;

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, thiserror::Error)]
pub enum McpError {
    #[error("MCP security policy violation: {0}")]
    SecurityViolation(String),
    #[error("MCP transport error: {0}")]
    Transport(String),
    #[error("MCP server returned HTTP {status}: {body}")]
    HttpStatus { status: u16, body: String },
    #[error("MCP protocol error: {0}")]
    Protocol(String),
    #[error("MCP JSON-RPC error ({code}): {message}")]
    JsonRpc {
        code: i64,
        message: String,
        data: Option<Value>,
    },
    #[error(
        "MCP request timed out after {timeout_ms}ms (cancelled_notified={cancelled_notified})"
    )]
    Timeout {
        request_id: Value,
        timeout_ms: u64,
        cancelled_notified: bool,
    },
    #[error("MCP request cancelled (cancelled_notified={cancelled_notified})")]
    Cancelled {
        request_id: Value,
        cancelled_notified: bool,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpToolView {
    pub tool_name: String,
    pub description: String,
    pub input_schema: Value,
    pub required_permission: String,
    pub requires_approval: bool,
    pub enabled: bool,
    pub discovered_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpToolApprovalView {
    pub id: String,
    pub connector_id: String,
    pub tool_name: String,
    pub arguments: Value,
    pub requested_by: String,
    pub requested_by_account_id: String,
    pub status: String,
    pub decided_by: Option<String>,
    pub decided_at: Option<String>,
    pub decision_note: Option<String>,
    pub created_at: String,
}
