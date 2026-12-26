use reqwest::Client;
use serde_json::Value;
use std::time::Duration;

use crate::error::{AppError, AppResult};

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

    async fn post_json(&self, url: &str, body: &Value) -> AppResult<Value> {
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

    pub async fn list_skills(&self) -> AppResult<Value> {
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

    pub async fn describe_skill(&self, skill_id: &str) -> AppResult<Value> {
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
        input: Value,
        config: Option<Value>,
    ) -> AppResult<Value> {
        let url = format!("{}/internal/skills/{skill_id}/execute", self.base_url);
        let body = serde_json::json!({ "input": input, "config": config });
        self.post_json(&url, &body).await
    }

    pub async fn extract_standup(&self, payload: Value) -> AppResult<Value> {
        let url = format!("{}/internal/intelligence/extract", self.base_url);
        self.post_json(&url, &payload).await
    }

    async fn decode_response(&self, resp: reqwest::Response) -> AppResult<Value> {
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
            .unwrap_or("AI service error")
            .to_string();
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
