use reqwest::Client;
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::{json, Value};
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
            .timeout(Duration::from_secs(20))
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

    async fn get_internal<T: DeserializeOwned>(&self, path: &str) -> AppResult<T> {
        let url = format!("{}{}", self.base_url, path);
        let resp = self
            .http
            .get(&url)
            .header(INTERNAL_TOKEN_HEADER, &self.internal_token)
            .send()
            .await
            .map_err(|e| AppError::BadGateway(format!("AI service unreachable: {e}")))?;
        self.decode_response(resp).await
    }

    async fn post_internal<B: Serialize + ?Sized, T: DeserializeOwned>(
        &self,
        path: &str,
        body: &B,
    ) -> AppResult<T> {
        let url = format!("{}{}", self.base_url, path);
        let resp = self
            .http
            .post(&url)
            .header(INTERNAL_TOKEN_HEADER, &self.internal_token)
            .json(body)
            .send()
            .await
            .map_err(|e| AppError::BadGateway(format!("AI service unreachable: {e}")))?;
        self.decode_response(resp).await
    }

    pub async fn list_skills(&self) -> AppResult<Vec<SkillMetadata>> {
        self.get_internal("/internal/skills").await
    }

    pub async fn describe_skill(&self, skill_id: &str) -> AppResult<SkillMetadata> {
        self.get_internal(&format!("/internal/skills/{skill_id}"))
            .await
    }

    pub async fn skill_health(&self, skill_id: &str) -> AppResult<Value> {
        self.get_internal(&format!("/internal/skills/{skill_id}/health"))
            .await
    }

    pub async fn toggle_skill(&self, skill_id: &str, enabled: bool) -> AppResult<Value> {
        let action = if enabled { "enable" } else { "disable" };
        self.post_internal(&format!("/internal/skills/{skill_id}/{action}"), &json!({}))
            .await
    }

    pub async fn execute_skill(
        &self,
        skill_id: &str,
        request: &SkillExecuteRequest,
    ) -> AppResult<SkillExecuteResponse> {
        self.post_internal(&format!("/internal/skills/{skill_id}/execute"), request)
            .await
    }

    pub async fn list_plugins(&self) -> AppResult<Value> {
        self.get_internal("/internal/plugins").await
    }

    pub async fn describe_plugin(&self, plugin_id: &str) -> AppResult<Value> {
        self.get_internal(&format!("/internal/plugins/{plugin_id}"))
            .await
    }

    pub async fn plugin_health(&self, plugin_id: &str) -> AppResult<Value> {
        self.get_internal(&format!("/internal/plugins/{plugin_id}/health"))
            .await
    }

    pub async fn configure_plugin(&self, plugin_id: &str, config: Value) -> AppResult<Value> {
        self.post_internal(
            &format!("/internal/plugins/{plugin_id}/configure"),
            &json!({ "config": config }),
        )
        .await
    }

    pub async fn toggle_plugin(&self, plugin_id: &str, enabled: bool) -> AppResult<Value> {
        let action = if enabled { "enable" } else { "disable" };
        self.post_internal(
            &format!("/internal/plugins/{plugin_id}/{action}"),
            &json!({}),
        )
        .await
    }

    pub async fn execute_plugin(
        &self,
        plugin_id: &str,
        input: Value,
        context: Option<Value>,
    ) -> AppResult<Value> {
        self.post_internal(
            &format!("/internal/plugins/{plugin_id}/execute"),
            &json!({ "input": input, "context": context }),
        )
        .await
    }

    pub async fn mcp_info(&self) -> AppResult<Value> {
        self.get_internal("/internal/mcp/info").await
    }

    pub async fn mcp_rpc(&self, request: Value, context: Option<Value>) -> AppResult<Value> {
        self.post_internal(
            "/internal/mcp/rpc",
            &json!({ "request": request, "context": context }),
        )
        .await
    }

    pub async fn voice_providers(&self) -> AppResult<Value> {
        self.get_internal("/internal/voice/providers").await
    }

    pub async fn voice_transcribe(&self, payload: Value) -> AppResult<Value> {
        self.post_internal("/internal/voice/transcribe", &payload)
            .await
    }

    pub async fn voice_synthesize(&self, payload: Value) -> AppResult<Value> {
        self.post_internal("/internal/voice/synthesize", &payload)
            .await
    }

    pub async fn extract_standup(&self, request: &ExtractRequest) -> AppResult<ExtractResponse> {
        self.post_internal("/internal/intelligence/extract", request)
            .await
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
            403 => Err(AppError::Forbidden(detail)),
            404 => Err(AppError::NotFound(detail)),
            422 => Err(AppError::Unprocessable(detail)),
            401 => Err(AppError::BadGateway(format!(
                "AI service auth error: {detail}"
            ))),
            _ => Err(AppError::BadGateway(detail)),
        }
    }
}
