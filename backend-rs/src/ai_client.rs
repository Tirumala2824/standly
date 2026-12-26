use reqwest::Client;
use serde::de::DeserializeOwned;
use serde_json::Value;
use standly_domain::{
    AppError, AppResult, ExtractRequest, ExtractResponse, SkillExecuteRequest,
    SkillExecuteResponse, SkillMetadata,
};
use std::time::Duration;

pub const INTERNAL_TOKEN_HEADER: &str = "X-Standly-Internal-Token";

#[derive(Debug, Clone)]
pub struct AiServiceClient {
    base_url: String,
    internal_token: String,
    http: Client,
}

impl AiServiceClient {
    pub fn new(base_url: String, internal_token: String) -> Self {
        let http = Client::builder()
            .timeout(Duration::from_secs(15))
            .build()
            .expect("reqwest client");
        Self {
            base_url: base_url.trim_end_matches('/').to_string(),
            internal_token,
            http,
        }
    }

    pub async fn health_check(&self) -> bool {
        let url = format!("{}/health", self.base_url);
        match self
            .http
            .get(&url)
            .timeout(Duration::from_secs(2))
            .send()
            .await
        {
            Ok(resp) => resp.status().is_success(),
            Err(_) => false,
        }
    }

    pub async fn list_skills(&self) -> AppResult<Vec<SkillMetadata>> {
        let url = format!("{}/internal/skills", self.base_url);
        let resp = self
            .http
            .get(&url)
            .header(INTERNAL_TOKEN_HEADER, &self.internal_token)
            .send()
            .await
            .map_err(|e| AppError::BadGateway(format!("AI service unreachable: {e}")))?;
        self.decode_response(resp).await
    }

    pub async fn describe_skill(&self, skill_id: &str) -> AppResult<SkillMetadata> {
        let url = format!("{}/internal/skills/{skill_id}", self.base_url);
        let resp = self
            .http
            .get(&url)
            .header(INTERNAL_TOKEN_HEADER, &self.internal_token)
            .send()
            .await
            .map_err(|e| AppError::BadGateway(format!("AI service unreachable: {e}")))?;
        self.decode_response(resp).await
    }

    pub async fn execute_skill(
        &self,
        skill_id: &str,
        request: &SkillExecuteRequest,
    ) -> AppResult<SkillExecuteResponse> {
        let url = format!("{}/internal/skills/{skill_id}/execute", self.base_url);
        let resp = self
            .http
            .post(&url)
            .header(INTERNAL_TOKEN_HEADER, &self.internal_token)
            .json(request)
            .send()
            .await
            .map_err(|e| AppError::BadGateway(format!("AI service unreachable: {e}")))?;
        self.decode_response(resp).await
    }

    pub async fn extract_standup(&self, request: &ExtractRequest) -> AppResult<ExtractResponse> {
        let url = format!("{}/internal/intelligence/extract", self.base_url);
        let resp = self
            .http
            .post(&url)
            .header(INTERNAL_TOKEN_HEADER, &self.internal_token)
            .json(request)
            .send()
            .await
            .map_err(|e| AppError::BadGateway(format!("AI service unreachable: {e}")))?;
        self.decode_response(resp).await
    }

    pub async fn mcp_test_server(&self, payload: Value, timeout_secs: u64) -> AppResult<Value> {
        let url = format!("{}/internal/mcp/servers/test", self.base_url);
        let resp = self
            .http
            .post(&url)
            .timeout(Duration::from_secs(timeout_secs.max(1)))
            .header(INTERNAL_TOKEN_HEADER, &self.internal_token)
            .json(&payload)
            .send()
            .await
            .map_err(|e| AppError::BadGateway(format!("AI service MCP test failed: {e}")))?;
        self.decode_mcp_response(resp).await
    }

    pub async fn mcp_list_tools(&self, payload: Value, timeout_secs: u64) -> AppResult<Value> {
        let url = format!("{}/internal/mcp/servers/tools", self.base_url);
        let resp = self
            .http
            .post(&url)
            .timeout(Duration::from_secs(timeout_secs.max(1)))
            .header(INTERNAL_TOKEN_HEADER, &self.internal_token)
            .json(&payload)
            .send()
            .await
            .map_err(|e| AppError::BadGateway(format!("AI service MCP tools list failed: {e}")))?;
        self.decode_mcp_response(resp).await
    }

    pub async fn mcp_call_tool(&self, payload: Value, timeout_secs: u64) -> AppResult<Value> {
        let url = format!("{}/internal/mcp/servers/call", self.base_url);
        let resp = self
            .http
            .post(&url)
            .timeout(Duration::from_secs(timeout_secs.max(1)))
            .header(INTERNAL_TOKEN_HEADER, &self.internal_token)
            .json(&payload)
            .send()
            .await
            .map_err(|e| AppError::BadGateway(format!("AI service MCP tool call failed: {e}")))?;
        self.decode_mcp_response(resp).await
    }

    pub async fn mcp_cancel_call(&self, call_id: &str, reason: Option<&str>) -> AppResult<Value> {
        let url = format!("{}/internal/mcp/calls/{call_id}/cancel", self.base_url);
        let body = serde_json::json!({ "reason": reason });
        let resp = self
            .http
            .post(&url)
            .timeout(Duration::from_secs(5))
            .header(INTERNAL_TOKEN_HEADER, &self.internal_token)
            .json(&body)
            .send()
            .await
            .map_err(|e| AppError::BadGateway(format!("AI service MCP cancel failed: {e}")))?;
        self.decode_mcp_response(resp).await
    }

    pub async fn mcp_disconnect_server(&self, server_id: &str) -> AppResult<Value> {
        let url = format!(
            "{}/internal/mcp/servers/{server_id}/disconnect",
            self.base_url
        );
        let resp = self
            .http
            .post(&url)
            .timeout(Duration::from_secs(5))
            .header(INTERNAL_TOKEN_HEADER, &self.internal_token)
            .send()
            .await
            .map_err(|e| AppError::BadGateway(format!("AI service MCP disconnect failed: {e}")))?;
        self.decode_mcp_response(resp).await
    }

    pub async fn mcp_proxy_server_rpc(
        &self,
        body: Value,
        protocol_version: Option<&str>,
        session_id: Option<&str>,
        timeout_secs: u64,
    ) -> AppResult<(reqwest::StatusCode, Value)> {
        let url = format!("{}/internal/mcp/server", self.base_url);
        let mut req = self
            .http
            .post(&url)
            .timeout(Duration::from_secs(timeout_secs.max(1)))
            .header(INTERNAL_TOKEN_HEADER, &self.internal_token)
            .header(
                reqwest::header::ACCEPT,
                "application/json, text/event-stream",
            )
            .json(&body);
        if let Some(ver) = protocol_version {
            req = req.header("MCP-Protocol-Version", ver);
        }
        if let Some(sid) = session_id {
            req = req.header("Mcp-Session-Id", sid);
        }
        let resp = req
            .send()
            .await
            .map_err(|e| AppError::BadGateway(format!("AI service MCP server unreachable: {e}")))?;
        let status = resp.status();
        let parsed: Value = resp.json().await.unwrap_or_else(|_| serde_json::json!({}));
        Ok((status, parsed))
    }

    async fn decode_mcp_response(&self, resp: reqwest::Response) -> AppResult<Value> {
        let status = resp.status();
        let body: Value = resp
            .json()
            .await
            .unwrap_or_else(|_| serde_json::json!({"detail": "invalid response from AI service"}));
        if status.is_success() {
            return Ok(body);
        }
        let detail = body
            .get("detail")
            .and_then(|v| v.as_str())
            .unwrap_or("AI service MCP error")
            .to_string();
        match status.as_u16() {
            403 => Err(AppError::Forbidden(detail)),
            404 => Err(AppError::NotFound(detail)),
            422 => Err(AppError::Unprocessable(detail)),
            499 => Err(AppError::Conflict(detail)),
            401 => Err(AppError::BadGateway(format!(
                "AI service auth error: {detail}"
            ))),
            _ => Err(AppError::BadGateway(detail)),
        }
    }

    async fn decode_response<T: DeserializeOwned>(&self, resp: reqwest::Response) -> AppResult<T> {
        let status = resp.status();
        let bytes = resp
            .bytes()
            .await
            .map_err(|e| AppError::BadGateway(format!("invalid response from AI service: {e}")))?;
        if status.is_success() {
            return serde_json::from_slice::<T>(&bytes).map_err(|e| {
                AppError::BadGateway(format!("failed to decode AI service response: {e}"))
            });
        }
        let detail = serde_json::from_slice::<Value>(&bytes)
            .ok()
            .and_then(|v| {
                v.get("detail")
                    .and_then(|d| d.as_str())
                    .map(|s| s.to_string())
            })
            .unwrap_or_else(|| "AI service error".to_string());
        match status.as_u16() {
            404 => Err(AppError::NotFound(detail)),
            422 => Err(AppError::Unprocessable(detail)),
            401 | 403 => Err(AppError::BadGateway(format!(
                "AI service auth error: {detail}"
            ))),
            _ => Err(AppError::BadGateway(detail)),
        }
    }
}
