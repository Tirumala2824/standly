pub mod protocol;
pub mod schema;
pub mod transport;

use reqwest::Client;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::watch;

use crate::mcp::protocol::DiscoverySnapshot;
use crate::mcp::transport::{
    http_call_tool, http_initialize_and_discover, stdio_call_tool, stdio_initialize_and_discover,
    McpServerRuntime, McpTransportError,
};

#[derive(Debug, Clone)]
pub struct McpGateway {
    http: Client,
    in_flight: Arc<Mutex<HashMap<String, watch::Sender<bool>>>>,
}

impl Default for McpGateway {
    fn default() -> Self {
        Self::new()
    }
}

impl McpGateway {
    pub fn new() -> Self {
        let http = Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .build()
            .expect("reqwest client for MCP gateway");
        Self {
            http,
            in_flight: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub fn register_invocation(&self, invocation_id: &str) -> watch::Receiver<bool> {
        let (tx, rx) = watch::channel(false);
        let mut map = self.in_flight.lock().unwrap_or_else(|e| e.into_inner());
        map.insert(invocation_id.to_string(), tx);
        rx
    }

    pub fn finish_invocation(&self, invocation_id: &str) {
        let mut map = self.in_flight.lock().unwrap_or_else(|e| e.into_inner());
        map.remove(invocation_id);
    }

    pub fn cancel_invocation(&self, invocation_id: &str) -> bool {
        let map = self.in_flight.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(tx) = map.get(invocation_id) {
            let _ = tx.send(true);
            return true;
        }
        false
    }

    pub fn cancel_all(&self) {
        let map = self.in_flight.lock().unwrap_or_else(|e| e.into_inner());
        for tx in map.values() {
            let _ = tx.send(true);
        }
    }

    pub async fn discover(
        &self,
        cfg: &McpServerRuntime,
        stdio_allowlist: &[String],
        request_id: Option<&str>,
    ) -> Result<DiscoverySnapshot, McpTransportError> {
        match cfg.transport.as_str() {
            "streamable_http" => http_initialize_and_discover(&self.http, cfg, request_id).await,
            "stdio" => stdio_initialize_and_discover(cfg, stdio_allowlist).await,
            other => Err(McpTransportError::Validation(format!(
                "Unsupported MCP transport '{other}'"
            ))),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn call_tool(
        &self,
        cfg: &McpServerRuntime,
        stdio_allowlist: &[String],
        tool_name: &str,
        arguments: Value,
        invocation_id: &str,
        request_id: Option<&str>,
    ) -> Result<Value, McpTransportError> {
        let cancel_rx = self.register_invocation(invocation_id);
        let res = match cfg.transport.as_str() {
            "streamable_http" => {
                http_call_tool(
                    &self.http,
                    cfg,
                    tool_name,
                    arguments,
                    invocation_id,
                    request_id,
                    cancel_rx,
                )
                .await
            }
            "stdio" => {
                stdio_call_tool(
                    cfg,
                    stdio_allowlist,
                    tool_name,
                    arguments,
                    invocation_id,
                    cancel_rx,
                )
                .await
            }
            other => Err(McpTransportError::Validation(format!(
                "Unsupported MCP transport '{other}'"
            ))),
        };
        self.finish_invocation(invocation_id);
        res
    }
}
