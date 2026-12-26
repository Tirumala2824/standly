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
                    if headers
                        .get(INTERNAL_TOKEN_HEADER)
                        .and_then(|v| v.to_str().ok())
                        != Some("expected-tok")
                    {
                        return (StatusCode::UNAUTHORIZED, Json(json!({"detail": "bad tok"})));
                    }
                    (
                        StatusCode::OK,
                        Json(json!([{
                            "id": "ask-standly",
                            "name": "Ask Standly",
                            "version": "1.0.0",
                            "description": "Answer standup questions",
                            "category": "standup",
                            "input_schema": {},
                            "output_schema": {},
                            "config_schema": {},
                            "enabled": true
                        }])),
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
                    (
                        StatusCode::OK,
                        Json(json!({
                            "id": id,
                            "name": "Ask Standly",
                            "version": "1.0.0",
                            "description": "Answer standup questions",
                            "category": "standup",
                            "input_schema": {},
                            "output_schema": {},
                            "config_schema": {},
                            "enabled": true
                        })),
                    )
                }),
            )
            .route(
                "/internal/skills/:id/execute",
                post(
                    |Path(id): Path<String>, Json(body): Json<Value>| async move {
                        (
                            StatusCode::OK,
                            Json(json!({
                                "skill_id": id,
                                "version": "1.0.0",
                                "ok": true,
                                "output": body["input"],
                                "duration_ms": 1.2,
                                "warnings": []
                            })),
                        )
                    },
                ),
            )
            .route(
                "/internal/intelligence/extract",
                post(|Json(body): Json<Value>| async move {
                    (
                        StatusCode::OK,
                        Json(json!({
                            "method": "rules",
                            "redacted_transcript": body["transcript"],
                            "update": {
                                "employee_name": body["employee_name"],
                                "yesterday_update": body["transcript"]
                            }
                        })),
                    )
                }),
            );

        let base = spawn_mock_ai(router).await;
        let client = AiServiceClient::new(format!("{base}/"), "expected-tok".into());

        assert!(client.health_check().await);
        let skills = client.list_skills().await.unwrap();
        assert_eq!(skills[0].id, "ask-standly");

        let desc = client.describe_skill("ask-standly").await.unwrap();
        assert_eq!(desc.id, "ask-standly");

        let mut input = std::collections::HashMap::new();
        input.insert("q".to_string(), json!("blockers"));
        let exec = client
            .execute_skill(
                "ask-standly",
                &SkillExecuteRequest {
                    input,
                    config: None,
                },
            )
            .await
            .unwrap();
        assert!(exec.ok);
        assert_eq!(exec.output.get("q"), Some(&json!("blockers")));

        let ext = client
            .extract_standup(&ExtractRequest {
                transcript: "Finished login".into(),
                employee_name: "Asha".into(),
                known_names: vec![],
                roster: None,
                aliases: None,
                extracted_data: None,
                today: None,
            })
            .await
            .unwrap();
        assert_eq!(ext.method, "rules");
        assert_eq!(
            ext.update.yesterday_update.as_deref(),
            Some("Finished login")
        );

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

        let empty_req = SkillExecuteRequest::default();

        let err_422 = client
            .execute_skill("bad-input", &empty_req)
            .await
            .unwrap_err();
        assert!(matches!(err_422, AppError::Unprocessable(m) if m == "missing required field"));

        let err_401 = client
            .execute_skill("unauth", &empty_req)
            .await
            .unwrap_err();
        assert!(matches!(err_401, AppError::BadGateway(m) if m.contains("AI service auth error")));

        let err_500 = client.execute_skill("boom", &empty_req).await.unwrap_err();
        assert!(matches!(err_500, AppError::BadGateway(m) if m == "internal failure"));

        let offline = AiServiceClient::new("http://127.0.0.1:1".into(), "tok".into());
        assert!(!offline.health_check().await);
        assert!(matches!(
            offline.list_skills().await.unwrap_err(),
            AppError::BadGateway(m) if m.contains("AI service unreachable")
        ));
    }
}
