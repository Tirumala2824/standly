pub mod client;
pub mod connector;
pub mod protocol;
pub mod schema;
pub mod security;

use serde_json::Value;

pub use standly_domain::{McpToolApprovalView, McpToolView};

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
