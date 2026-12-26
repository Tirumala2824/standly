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
        let resp = self
            .http
            .post(&url)
            .header(INTERNAL_TOKEN_HEADER, &self.internal_token)
            .json(&body)
            .send()
            .await
            .map_err(|e| AppError::BadGateway(format!("AI service unreachable: {e}")))?;
        self.decode_response(resp).await
    }

    pub async fn extract_standup(&self, payload: Value) -> AppResult<Value> {
        let url = format!("{}/internal/intelligence/extract", self.base_url);
        let resp = self
            .http
            .post(&url)
            .header(INTERNAL_TOKEN_HEADER, &self.internal_token)
            .json(&payload)
            .send()
            .await
            .map_err(|e| AppError::BadGateway(format!("AI service unreachable: {e}")))?;
        self.decode_response(resp).await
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

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        extract::Path,
        http::{HeaderMap, StatusCode},
        routing::{get, post},
        Json, Router,
    };
    use serde_json::json;
    use tokio::net::TcpListener;

    async fn spawn_mock_ai(router: Router) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, router).await.unwrap();
        });
        format!("http://{addr}")
    }

    #[tokio::test]
    async fn health_check_and_skill_calls_succeed_with_internal_token() {
        let router = Router::new()
            .route("/health", get(|| async { StatusCode::OK }))
            .route(
                "/internal/skills",
                get(|headers: HeaderMap| async move {
                    if headers.get(INTERNAL_TOKEN_HEADER).and_then(|v| v.to_str().ok())
                        != Some("expected-tok")
                    {
                        return (StatusCode::UNAUTHORIZED, Json(json!({"detail": "bad tok"})));
                    }
                    (
                        StatusCode::OK,
                        Json(json!([{ "id": "ask-standly", "name": "Ask Standly" }])),
                    )
                }),
            )
            .route(
                "/internal/skills/:id",
                get(|Path(id): Path<String>| async move {
                    if id == "missing" {
                        return (
                            StatusCode::NOT_FOUND,
                            Json(json!({"detail": "skill not found"})),
                        );
                    }
                    (StatusCode::OK, Json(json!({ "id": id })))
                }),
            )
            .route(
                "/internal/skills/:id/execute",
                post(|Path(id): Path<String>, Json(body): Json<Value>| async move {
                    (
                        StatusCode::OK,
                        Json(json!({ "skill_id": id, "ok": true, "output": body["input"] })),
                    )
                }),
            )
            .route(
                "/internal/intelligence/extract",
                post(|Json(body): Json<Value>| async move {
                    (
                        StatusCode::OK,
                        Json(json!({ "method": "rules", "update": { "yesterday_update": body["transcript"] } })),
                    )
                }),
            );

        let base = spawn_mock_ai(router).await;
        let client = AiServiceClient::new(format!("{base}/"), "expected-tok".into());

        assert!(client.health_check().await);
        let skills = client.list_skills().await.unwrap();
        assert_eq!(skills[0]["id"], "ask-standly");

        let desc = client.describe_skill("ask-standly").await.unwrap();
        assert_eq!(desc["id"], "ask-standly");

        let exec = client
            .execute_skill("ask-standly", json!({"q": "blockers"}), None)
            .await
            .unwrap();
        assert_eq!(exec["ok"], true);
        assert_eq!(exec["output"]["q"], "blockers");

        let ext = client
            .extract_standup(json!({"transcript": "Finished login"}))
            .await
            .unwrap();
        assert_eq!(ext["method"], "rules");
        assert_eq!(ext["update"]["yesterday_update"], "Finished login");

        let not_found = client.describe_skill("missing").await.unwrap_err();
        assert!(matches!(not_found, AppError::NotFound(m) if m == "skill not found"));
    }

    #[tokio::test]
    async fn decode_response_maps_http_errors_and_unreachable_host() {
        let router = Router::new()
            .route(
                "/health",
                get(|| async { StatusCode::INTERNAL_SERVER_ERROR }),
            )
            .route(
                "/internal/skills/bad-input/execute",
                post(|| async {
                    (
                        StatusCode::UNPROCESSABLE_ENTITY,
                        Json(json!({"detail": "missing required field"})),
                    )
                }),
            )
            .route(
                "/internal/skills/unauth/execute",
                post(|| async {
                    (
                        StatusCode::UNAUTHORIZED,
                        Json(json!({"detail": "invalid internal header"})),
                    )
                }),
            )
            .route(
                "/internal/skills/boom/execute",
                post(|| async {
                    (
                        StatusCode::INTERNAL_SERVER_ERROR,
                        Json(json!({"detail": "internal failure"})),
                    )
                }),
            );

        let base = spawn_mock_ai(router).await;
        let client = AiServiceClient::new(base, "tok".into());

        assert!(!client.health_check().await);

        let err_422 = client
            .execute_skill("bad-input", json!({}), None)
            .await
            .unwrap_err();
        assert!(matches!(err_422, AppError::Unprocessable(m) if m == "missing required field"));

        let err_401 = client
            .execute_skill("unauth", json!({}), None)
            .await
            .unwrap_err();
        assert!(matches!(err_401, AppError::BadGateway(m) if m.contains("AI service auth error")));

        let err_500 = client
            .execute_skill("boom", json!({}), None)
            .await
            .unwrap_err();
        assert!(matches!(err_500, AppError::BadGateway(m) if m == "internal failure"));

        let offline = AiServiceClient::new("http://127.0.0.1:1".into(), "tok".into());
        assert!(!offline.health_check().await);
        assert!(matches!(
            offline.list_skills().await.unwrap_err(),
            AppError::BadGateway(m) if m.contains("AI service unreachable")
        ));
    }
}
