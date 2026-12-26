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

    pub async fn mcp_rpc(
        &self,
        payload: Value,
        session_id: Option<&str>,
        request_id: Option<&str>,
    ) -> AppResult<(u16, Option<String>, Option<Value>)> {
        let url = format!("{}/internal/mcp", self.base_url);
        let mut req = self
            .http
            .post(&url)
            .header(INTERNAL_TOKEN_HEADER, &self.internal_token);
        if let Some(sid) = session_id {
            req = req.header("Mcp-Session-Id", sid);
        }
        if let Some(rid) = request_id {
            req = req.header("X-Request-Id", rid);
        }
        let resp = req
            .json(&payload)
            .send()
            .await
            .map_err(|e| AppError::BadGateway(format!("AI MCP service unreachable: {e}")))?;
        let status = resp.status();
        let out_sid = resp
            .headers()
            .get("mcp-session-id")
            .and_then(|v| v.to_str().ok())
            .map(|s| s.to_string());
        if status.as_u16() == 202 {
            return Ok((202, out_sid, None));
        }
        if status.is_success() {
            let body: Value = resp.json().await.map_err(|e| {
                AppError::BadGateway(format!("invalid JSON from AI MCP service: {e}"))
            })?;
            return Ok((status.as_u16(), out_sid, Some(body)));
        }
        let err: Value = self.decode_response(resp).await?;
        Ok((status.as_u16(), out_sid, Some(err)))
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
