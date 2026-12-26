use base64::{engine::general_purpose::STANDARD as B64, Engine};
use chrono::Utc;
use hmac::{Hmac, Mac};
use reqwest::{Client, RequestBuilder, Url};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::Sha256;
use standly_domain::{
    AppError, AppResult, ExtractRequest, ExtractResponse, SkillExecuteRequest,
    SkillExecuteResponse, SkillMetadata,
};
use std::time::Duration;

use crate::auth::rbac::AuthUser;
use crate::middleware::REQUEST_ID_HEADER;
pub const INTERNAL_TOKEN_HEADER: &str = "X-Standly-Internal-Token";
pub const ACTOR_HEADER: &str = "X-Standly-Actor";
pub const ACTOR_SIGNATURE_HEADER: &str = "X-Standly-Actor-Signature";
const ACTOR_SIGNING_PREFIX: &[u8] = b"standly-actor-v1:";
const ACTOR_TTL_SECONDS: i64 = 300;

type HmacSha256 = Hmac<Sha256>;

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
}

impl AiServiceClient {
    pub fn new(base_url: String, internal_token: String) -> Self {
        let http = Client::builder()
            .timeout(Duration::from_secs(20))
            .pool_idle_timeout(Duration::from_secs(2))
            .build()
            .expect("reqwest client");
        Self {
            base_url: base_url.trim_end_matches('/').to_string(),
            internal_token,
            http,
        }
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
        let req = self.apply_context(self.http.get(&url), actor, request_id)?;
        let resp = req
            .send()
            .await
            .map_err(|e| AppError::BadGateway(format!("AI service unreachable: {e}")))?;
        self.decode_response(resp).await
    }

    fn build_internal_url(&self, segments: &[&str]) -> AppResult<Url> {
        let mut url = Url::parse(&self.base_url)
            .map_err(|e| AppError::Internal(format!("invalid AI service base URL: {e}")))?;
        {
            let mut path_segments = url
                .path_segments_mut()
                .map_err(|_| AppError::Internal("AI service base URL cannot be a base".into()))?;
            for segment in segments {
                path_segments.push(segment);
            }
        }
        Ok(url)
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
        let url = self.build_internal_url(&["internal", "skills", skill_id])?;
        let req = self.apply_context(self.http.get(url), actor, request_id)?;
        let resp = req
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
        let url = self.build_internal_url(&["internal", "skills", skill_id, "execute"])?;
        let req = self.apply_context(self.http.post(url), actor, request_id)?;
        let resp = req
            .json(request)
            .send()
            .await
            .map_err(|e| AppError::BadGateway(format!("AI service unreachable: {e}")))?;
        self.decode_response(resp).await
    }

    async fn get_internal_url<T: DeserializeOwned>(&self, url: Url) -> AppResult<T> {
        let resp = self
            .http
            .get(url)
            .header(INTERNAL_TOKEN_HEADER, &self.internal_token)
            .send()
            .await
            .map_err(|e| AppError::BadGateway(format!("AI service unreachable: {e}")))?;
        self.decode_response(resp).await
    }

    async fn post_internal_url<B: Serialize + ?Sized, T: DeserializeOwned>(
        &self,
        url: Url,
        body: &B,
    ) -> AppResult<T> {
        let resp = self
            .http
            .post(url)
            .header(INTERNAL_TOKEN_HEADER, &self.internal_token)
            .json(body)
            .send()
            .await
            .map_err(|e| AppError::BadGateway(format!("AI service unreachable: {e}")))?;
        self.decode_response(resp).await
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

    pub async fn skill_health(&self, skill_id: &str) -> AppResult<Value> {
        validate_skill_id(skill_id)?;
        let url = self.build_internal_url(&["internal", "skills", skill_id, "health"])?;
        self.get_internal_url(url).await
    }

    pub async fn toggle_skill(&self, skill_id: &str, enabled: bool) -> AppResult<Value> {
        validate_skill_id(skill_id)?;
        let action = if enabled { "enable" } else { "disable" };
        let url = self.build_internal_url(&["internal", "skills", skill_id, action])?;
        self.post_internal_url(url, &json!({})).await
    }

    pub async fn list_plugins(&self) -> AppResult<Value> {
        self.get_internal("/internal/plugins").await
    }

    pub async fn describe_plugin(&self, plugin_id: &str) -> AppResult<Value> {
        validate_skill_id(plugin_id)?;
        let url = self.build_internal_url(&["internal", "plugins", plugin_id])?;
        self.get_internal_url(url).await
    }

    pub async fn plugin_health(&self, plugin_id: &str) -> AppResult<Value> {
        validate_skill_id(plugin_id)?;
        let url = self.build_internal_url(&["internal", "plugins", plugin_id, "health"])?;
        self.get_internal_url(url).await
    }

    pub async fn configure_plugin(&self, plugin_id: &str, config: Value) -> AppResult<Value> {
        validate_skill_id(plugin_id)?;
        let url = self.build_internal_url(&["internal", "plugins", plugin_id, "configure"])?;
        self.post_internal_url(url, &json!({ "config": config }))
            .await
    }

    pub async fn toggle_plugin(&self, plugin_id: &str, enabled: bool) -> AppResult<Value> {
        validate_skill_id(plugin_id)?;
        let action = if enabled { "enable" } else { "disable" };
        let url = self.build_internal_url(&["internal", "plugins", plugin_id, action])?;
        self.post_internal_url(url, &json!({})).await
    }

    pub async fn execute_plugin(
        &self,
        plugin_id: &str,
        input: Value,
        context: Option<Value>,
    ) -> AppResult<Value> {
        validate_skill_id(plugin_id)?;
        let url = self.build_internal_url(&["internal", "plugins", plugin_id, "execute"])?;
        self.post_internal_url(url, &json!({ "input": input, "context": context }))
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

    #[test]
    fn builds_internal_urls_with_path_segments() {
        let client = AiServiceClient::new("http://127.0.0.1:8001/".into(), "tok".into());
        let url = client
            .build_internal_url(&["internal", "skills", "standup-extraction", "execute"])
            .unwrap();
        assert_eq!(
            url.as_str(),
            "http://127.0.0.1:8001/internal/skills/standup-extraction/execute"
        );
    }
}
