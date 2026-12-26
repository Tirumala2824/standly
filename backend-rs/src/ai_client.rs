use reqwest::Client;
use serde::{de::DeserializeOwned, Serialize};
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
            .pool_idle_timeout(Duration::from_secs(2))
            .build()
            .expect("reqwest client");
        Self {
            base_url: base_url.trim_end_matches('/').to_string(),
            internal_token,
            http,
        }
    }

    async fn post_json<Req: Serialize + ?Sized, Resp: DeserializeOwned>(
        &self,
        url: &str,
        body: &Req,
    ) -> AppResult<Resp> {
        let mut last_err = None;
        for attempt in 0..2 {
            match self
                .http
                .post(url)
                .header(INTERNAL_TOKEN_HEADER, &self.internal_token)
                .json(body)
                .send()
                .await
            {
                Ok(resp) => return self.decode_response(resp).await,
                Err(e) => {
                    if attempt == 0 && (e.is_connect() || e.is_request() || e.is_body()) {
                        last_err = Some(e);
                        continue;
                    }
                    return Err(AppError::BadGateway(format!("AI service unreachable: {e}")));
                }
            }
        }
        Err(AppError::BadGateway(format!(
            "AI service unreachable: {}",
            last_err.unwrap()
        )))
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
        self.post_json(&url, request).await
    }

    pub async fn extract_standup(&self, request: &ExtractRequest) -> AppResult<ExtractResponse> {
        let url = format!("{}/internal/intelligence/extract", self.base_url);
        self.post_json(&url, request).await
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
