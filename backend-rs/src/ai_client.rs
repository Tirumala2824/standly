use base64::{engine::general_purpose::STANDARD as B64, Engine};
use chrono::Utc;
use hmac::{Hmac, Mac};
use rand::Rng;
use reqwest::{Client, RequestBuilder};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::Sha256;
use standly_domain::{
    AppError, AppResult, ExtractRequest, ExtractResponse, SkillExecuteRequest,
    SkillExecuteResponse, SkillMetadata,
};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::auth::rbac::AuthUser;
use crate::middleware::REQUEST_ID_HEADER;
pub const INTERNAL_TOKEN_HEADER: &str = "X-Standly-Internal-Token";
pub const ACTOR_HEADER: &str = "X-Standly-Actor";
pub const ACTOR_SIGNATURE_HEADER: &str = "X-Standly-Actor-Signature";
const ACTOR_SIGNING_PREFIX: &[u8] = b"standly-actor-v1:";
const ACTOR_TTL_SECONDS: i64 = 300;

type HmacSha256 = Hmac<Sha256>;

#[derive(Debug, Clone)]
pub struct AiClientConfig {
    pub connect_timeout: Duration,
    pub request_timeout: Duration,
    pub max_retries: u32,
    pub cb_failure_threshold: u32,
    pub cb_open_duration: Duration,
}

impl Default for AiClientConfig {
    fn default() -> Self {
        Self {
            connect_timeout: Duration::from_secs(2),
            request_timeout: Duration::from_secs(10),
            max_retries: 2,
            cb_failure_threshold: 3,
            cb_open_duration: Duration::from_secs(30),
        }
    }
}

#[derive(Debug)]
enum CircuitState {
    Closed { consecutive_failures: u32 },
    Open { opened_at: Instant },
    HalfOpen { probe_in_flight: bool },
}

#[derive(Debug, Clone)]
struct CircuitBreaker {
    state: Arc<Mutex<CircuitState>>,
    failure_threshold: u32,
    open_duration: Duration,
}

impl CircuitBreaker {
    fn new(failure_threshold: u32, open_duration: Duration) -> Self {
        Self {
            state: Arc::new(Mutex::new(CircuitState::Closed {
                consecutive_failures: 0,
            })),
            failure_threshold: failure_threshold.max(1),
            open_duration,
        }
    }

    fn before_call(&self) -> AppResult<()> {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        match *guard {
            CircuitState::Closed { .. } => Ok(()),
            CircuitState::Open { opened_at } => {
                if opened_at.elapsed() >= self.open_duration {
                    *guard = CircuitState::HalfOpen {
                        probe_in_flight: true,
                    };
                    Ok(())
                } else {
                    Err(AppError::ServiceUnavailable(
                        "AI service temporarily unavailable".into(),
                    ))
                }
            }
            CircuitState::HalfOpen { probe_in_flight } => {
                if probe_in_flight {
                    Err(AppError::ServiceUnavailable(
                        "AI service temporarily unavailable".into(),
                    ))
                } else {
                    *guard = CircuitState::HalfOpen {
                        probe_in_flight: true,
                    };
                    Ok(())
                }
            }
        }
    }

    fn record_success(&self) {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if !matches!(
            *guard,
            CircuitState::Closed {
                consecutive_failures: 0
            }
        ) {
            tracing::info!("AI service circuit breaker closed");
        }
        *guard = CircuitState::Closed {
            consecutive_failures: 0,
        };
    }

    fn record_failure(&self) {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        match *guard {
            CircuitState::Closed {
                consecutive_failures,
            } => {
                let next = consecutive_failures.saturating_add(1);
                if next >= self.failure_threshold {
                    tracing::warn!(
                        consecutive_failures = next,
                        open_secs = self.open_duration.as_secs(),
                        "AI service circuit breaker opened"
                    );
                    *guard = CircuitState::Open {
                        opened_at: Instant::now(),
                    };
                } else {
                    *guard = CircuitState::Closed {
                        consecutive_failures: next,
                    };
                }
            }
            CircuitState::HalfOpen { .. } | CircuitState::Open { .. } => {
                tracing::warn!(
                    open_secs = self.open_duration.as_secs(),
                    "AI service circuit breaker re-opened after failed probe"
                );
                *guard = CircuitState::Open {
                    opened_at: Instant::now(),
                };
            }
        }
    }

    fn is_open(&self) -> bool {
        let guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        matches!(*guard, CircuitState::Open { opened_at } if opened_at.elapsed() < self.open_duration)
    }
}

fn retry_backoff_with_jitter(attempt: u32) -> Duration {
    let base_ms: u64 = 50u64.saturating_mul(1u64 << attempt.min(4)).min(500);
    let jitter_ms: u64 = rand::thread_rng().gen_range(0..=50);
    Duration::from_millis(base_ms + jitter_ms)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActorContext {
    pub account_id: String,
    pub role_id: String,
    pub team: String,
    pub permissions: Vec<String>,
    pub iat: i64,
    pub exp: i64,
}

impl ActorContext {
    pub fn from_user(user: &AuthUser) -> Self {
        let now = Utc::now().timestamp();
        Self {
            account_id: user.account_id.clone(),
            role_id: user.role.id.clone(),
            team: user.team.clone(),
            permissions: user.role.effective_permissions.clone(),
            iat: now,
            exp: now + ACTOR_TTL_SECONDS,
        }
    }
}

/// Validates that `skill_id` matches `^[a-z0-9][a-z0-9_-]{0,63}$` to prevent path traversal
/// or URL injection when forwarding requests to `ai-service`.
pub fn validate_skill_id(skill_id: &str) -> AppResult<()> {
    let bytes = skill_id.as_bytes();
    if bytes.is_empty() || bytes.len() > 64 {
        return Err(AppError::Unprocessable(
            "Invalid skill_id: must be 1..=64 characters matching ^[a-z0-9][a-z0-9_-]*$".into(),
        ));
    }
    let first = bytes[0];
    if !(first.is_ascii_lowercase() || first.is_ascii_digit()) {
        return Err(AppError::Unprocessable(
            "Invalid skill_id: must start with a lowercase letter or digit".into(),
        ));
    }
    if !bytes
        .iter()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'-' || *b == b'_')
    {
        return Err(AppError::Unprocessable(
            "Invalid skill_id: only lowercase letters, digits, '-' and '_' are permitted".into(),
        ));
    }
    Ok(())
}

/// RFC 3986 percent-encoding for a single URL path segment.
pub fn percent_encode_path_segment(segment: &str) -> String {
    let mut out = String::with_capacity(segment.len());
    for byte in segment.bytes() {
        let is_unreserved =
            byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~');
        if is_unreserved {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

pub fn sign_actor_context(
    internal_token: &str,
    actor: &ActorContext,
) -> AppResult<(String, String)> {
    let json_bytes = serde_json::to_vec(actor)
        .map_err(|e| AppError::Internal(format!("actor context serialization failed: {e}")))?;
    let encoded = B64.encode(json_bytes);
    let mut mac =
        HmacSha256::new_from_slice(internal_token.as_bytes()).expect("HMAC accepts any key size");
    mac.update(ACTOR_SIGNING_PREFIX);
    mac.update(encoded.as_bytes());
    let sig = format!("sha256={}", hex::encode(mac.finalize().into_bytes()));
    Ok((encoded, sig))
}

#[derive(Debug, Clone)]
pub struct AiServiceClient {
    base_url: String,
    internal_token: String,
    http: Client,
    max_retries: u32,
    circuit_breaker: CircuitBreaker,
}

impl AiServiceClient {
    pub fn new(base_url: String, internal_token: String) -> Self {
        Self::with_config(base_url, internal_token, AiClientConfig::default())
    }

    pub fn with_config(base_url: String, internal_token: String, cfg: AiClientConfig) -> Self {
        let http = Client::builder()
            .connect_timeout(cfg.connect_timeout)
            .timeout(cfg.request_timeout)
            .pool_idle_timeout(Duration::from_secs(2))
            .build()
            .expect("reqwest client");
        Self {
            base_url: base_url.trim_end_matches('/').to_string(),
            internal_token,
            http,
            max_retries: cfg.max_retries,
            circuit_breaker: CircuitBreaker::new(cfg.cb_failure_threshold, cfg.cb_open_duration),
        }
    }

    pub fn is_circuit_open(&self) -> bool {
        self.circuit_breaker.is_open()
    }

    fn apply_context(
        &self,
        mut req: RequestBuilder,
        actor: Option<&ActorContext>,
        request_id: Option<&str>,
    ) -> AppResult<RequestBuilder> {
        req = req.header(INTERNAL_TOKEN_HEADER, &self.internal_token);
        if let Some(rid) = request_id.filter(|s| !s.trim().is_empty()) {
            req = req.header(REQUEST_ID_HEADER, rid.trim());
        }
        if let Some(ctx) = actor {
            let (encoded, sig) = sign_actor_context(&self.internal_token, ctx)?;
            req = req
                .header(ACTOR_HEADER, encoded)
                .header(ACTOR_SIGNATURE_HEADER, sig);
        }
        Ok(req)
    }

    async fn send_with_resilience<F>(
        &self,
        operation: &str,
        retryable: bool,
        build_req: F,
    ) -> AppResult<reqwest::Response>
    where
        F: Fn() -> AppResult<RequestBuilder>,
    {
        self.circuit_breaker.before_call()?;
        let max_attempts = if retryable {
            self.max_retries.saturating_add(1)
        } else {
            1
        };

        for attempt in 0..max_attempts {
            let req = build_req()?;
            match req.send().await {
                Ok(resp) => {
                    let status = resp.status();
                    if status.is_server_error() || status.as_u16() == 429 {
                        tracing::warn!(
                            operation,
                            attempt = attempt + 1,
                            status = status.as_u16(),
                            "AI service returned transient error status"
                        );
                        if attempt + 1 < max_attempts {
                            tokio::time::sleep(retry_backoff_with_jitter(attempt)).await;
                            continue;
                        }
                        self.circuit_breaker.record_failure();
                        return Ok(resp);
                    }
                    self.circuit_breaker.record_success();
                    return Ok(resp);
                }
                Err(err) => {
                    tracing::warn!(
                        operation,
                        attempt = attempt + 1,
                        is_timeout = err.is_timeout(),
                        is_connect = err.is_connect(),
                        error = %err,
                        "AI service transport error"
                    );
                    if attempt + 1 < max_attempts {
                        tokio::time::sleep(retry_backoff_with_jitter(attempt)).await;
                        continue;
                    }
                    self.circuit_breaker.record_failure();
                    if err.is_timeout() {
                        return Err(AppError::BadGateway("AI service request timed out".into()));
                    }
                    return Err(AppError::BadGateway("AI service unreachable".into()));
                }
            }
        }

        self.circuit_breaker.record_failure();
        Err(AppError::BadGateway("AI service unreachable".into()))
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
        self.list_skills_with_context(None, None).await
    }

    pub async fn list_skills_with_context(
        &self,
        actor: Option<&ActorContext>,
        request_id: Option<&str>,
    ) -> AppResult<Vec<SkillMetadata>> {
        let url = format!("{}/internal/skills", self.base_url);
        let resp = self
            .send_with_resilience("list_skills", true, || {
                self.apply_context(self.http.get(&url), actor, request_id)
            })
            .await?;
        self.decode_response("list_skills", resp).await
    }

    pub async fn describe_skill(&self, skill_id: &str) -> AppResult<SkillMetadata> {
        self.describe_skill_with_context(skill_id, None, None).await
    }

    pub async fn describe_skill_with_context(
        &self,
        skill_id: &str,
        actor: Option<&ActorContext>,
        request_id: Option<&str>,
    ) -> AppResult<SkillMetadata> {
        validate_skill_id(skill_id)?;
        let encoded_id = percent_encode_path_segment(skill_id);
        let url = format!("{}/internal/skills/{encoded_id}", self.base_url);
        let resp = self
            .send_with_resilience("describe_skill", true, || {
                self.apply_context(self.http.get(&url), actor, request_id)
            })
            .await?;
        self.decode_response("describe_skill", resp).await
    }

    pub async fn execute_skill(
        &self,
        skill_id: &str,
        request: &SkillExecuteRequest,
    ) -> AppResult<SkillExecuteResponse> {
        self.execute_skill_with_context(skill_id, request, None, None)
            .await
    }

    pub async fn execute_skill_with_context(
        &self,
        skill_id: &str,
        request: &SkillExecuteRequest,
        actor: Option<&ActorContext>,
        request_id: Option<&str>,
    ) -> AppResult<SkillExecuteResponse> {
        validate_skill_id(skill_id)?;
        let encoded_id = percent_encode_path_segment(skill_id);
        let url = format!("{}/internal/skills/{encoded_id}/execute", self.base_url);
        let resp = self
            .send_with_resilience("execute_skill", false, || {
                let req = self.apply_context(self.http.post(&url), actor, request_id)?;
                Ok(req.json(request))
            })
            .await?;
        self.decode_response("execute_skill", resp).await
    }

    async fn get_internal<T: DeserializeOwned>(&self, path: &str) -> AppResult<T> {
        let url = format!("{}{}", self.base_url, path);
        let resp = self
            .send_with_resilience(path, true, || {
                Ok(self
                    .http
                    .get(&url)
                    .header(INTERNAL_TOKEN_HEADER, &self.internal_token))
            })
            .await?;
        self.decode_response(path, resp).await
    }

    async fn post_internal<B: Serialize + ?Sized, T: DeserializeOwned>(
        &self,
        path: &str,
        body: &B,
    ) -> AppResult<T> {
        let url = format!("{}{}", self.base_url, path);
        let resp = self
            .send_with_resilience(path, false, || {
                Ok(self
                    .http
                    .post(&url)
                    .header(INTERNAL_TOKEN_HEADER, &self.internal_token)
                    .json(body))
            })
            .await?;
        self.decode_response(path, resp).await
    }

    pub async fn skill_health(&self, skill_id: &str) -> AppResult<Value> {
        validate_skill_id(skill_id)?;
        self.get_internal(&format!("/internal/skills/{skill_id}/health"))
            .await
    }

    pub async fn toggle_skill(&self, skill_id: &str, enabled: bool) -> AppResult<Value> {
        validate_skill_id(skill_id)?;
        let action = if enabled { "enable" } else { "disable" };
        self.post_internal(&format!("/internal/skills/{skill_id}/{action}"), &json!({}))
            .await
    }

    pub async fn list_plugins(&self) -> AppResult<Value> {
        self.get_internal("/internal/plugins").await
    }

    pub async fn describe_plugin(&self, plugin_id: &str) -> AppResult<Value> {
        validate_skill_id(plugin_id)?;
        self.get_internal(&format!("/internal/plugins/{plugin_id}"))
            .await
    }

    pub async fn plugin_health(&self, plugin_id: &str) -> AppResult<Value> {
        validate_skill_id(plugin_id)?;
        self.get_internal(&format!("/internal/plugins/{plugin_id}/health"))
            .await
    }

    pub async fn configure_plugin(&self, plugin_id: &str, config: Value) -> AppResult<Value> {
        validate_skill_id(plugin_id)?;
        self.post_internal(
            &format!("/internal/plugins/{plugin_id}/configure"),
            &json!({ "config": config }),
        )
        .await
    }

    pub async fn toggle_plugin(&self, plugin_id: &str, enabled: bool) -> AppResult<Value> {
        validate_skill_id(plugin_id)?;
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
        validate_skill_id(plugin_id)?;
        self.post_internal(
            &format!("/internal/plugins/{plugin_id}/execute"),
            &json!({ "input": input, "context": context }),
        )
        .await
    }

    pub async fn mcp_info(&self) -> AppResult<Value> {
        self.get_internal("/internal/mcp/info").await
    }

    pub async fn tool_rpc(&self, request: Value, context: Option<Value>) -> AppResult<Value> {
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

    pub async fn mcp_rpc(
        &self,
        payload: Value,
        session_id: Option<&str>,
        request_id: Option<&str>,
    ) -> AppResult<(u16, Option<String>, Option<Value>)> {
        let url = format!("{}/internal/mcp", self.base_url);
        let resp = self
            .send_with_resilience("mcp_rpc", false, || {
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
                Ok(req.json(&payload))
            })
            .await?;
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
                tracing::warn!(operation = "mcp_rpc", error = %e, "invalid JSON from AI MCP service");
                AppError::BadGateway("Invalid response from AI service".into())
            })?;
            return Ok((status.as_u16(), out_sid, Some(body)));
        }
        let err: Value = self.decode_response("mcp_rpc", resp).await?;
        Ok((status.as_u16(), out_sid, Some(err)))
    }

    async fn decode_response<T: DeserializeOwned>(
        &self,
        operation: &str,
        resp: reqwest::Response,
    ) -> AppResult<T> {
        let status = resp.status();
        let bytes = resp.bytes().await.map_err(|e| {
            tracing::warn!(operation, error = %e, "failed reading AI service response body");
            AppError::BadGateway("Invalid response from AI service".into())
        })?;
        if status.is_success() {
            return serde_json::from_slice::<T>(&bytes).map_err(|e| {
                tracing::warn!(operation, error = %e, "failed decoding AI service JSON response");
                AppError::BadGateway("Invalid response from AI service".into())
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
            401 => {
                tracing::warn!(operation, status = 401, "AI service rejected internal auth");
                Err(AppError::BadGateway(
                    "AI service authentication error".into(),
                ))
            }
            503 => Err(AppError::ServiceUnavailable(
                "AI service temporarily unavailable".into(),
            )),
            _ => {
                tracing::warn!(
                    operation,
                    status = status.as_u16(),
                    "AI service upstream error"
                );
                Err(AppError::BadGateway("AI service error".into()))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_skill_ids_strictly() {
        assert!(validate_skill_id("standup-extraction").is_ok());
        assert!(validate_skill_id("ask_standly_2").is_ok());
        assert!(validate_skill_id("").is_err());
        assert!(validate_skill_id("../intelligence/extract").is_err());
        assert!(validate_skill_id("a/b").is_err());
        assert!(validate_skill_id("skill?x=1").is_err());
        assert!(validate_skill_id("-leading-dash").is_err());
        assert!(validate_skill_id("UpperCase").is_err());
        assert!(validate_skill_id(&"a".repeat(65)).is_err());
    }
}
