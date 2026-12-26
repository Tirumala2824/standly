pub mod builtins;
pub mod crypto;

use async_trait::async_trait;
use axum::http::HeaderMap;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConnectorFieldSpec {
    pub key: String,
    pub label: String,
    pub required: bool,
    pub placeholder: String,
    pub description: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ConnectorCatalogItem {
    pub kind: String,
    pub display_name: String,
    pub description: String,
    pub config_fields: Vec<ConnectorFieldSpec>,
    pub secret_fields: Vec<ConnectorFieldSpec>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ConnectorTestResult {
    pub ok: bool,
    pub message: String,
    pub latency_ms: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct ConnectorDispatchResult {
    pub delivered: bool,
    pub status_code: Option<u16>,
    pub message: String,
}

#[async_trait]
pub trait Connector: Send + Sync {
    fn kind(&self) -> &'static str;
    fn display_name(&self) -> &'static str;
    fn description(&self) -> &'static str;
    fn config_fields(&self) -> Vec<ConnectorFieldSpec>;
    fn secret_fields(&self) -> Vec<ConnectorFieldSpec>;

    fn validate(&self, config: &Value, secrets: &HashMap<String, String>) -> Result<(), String>;

    async fn health_check(
        &self,
        config: &Value,
        secrets: &HashMap<String, String>,
    ) -> ConnectorTestResult;

    async fn dispatch(
        &self,
        config: &Value,
        secrets: &HashMap<String, String>,
        event: &str,
        payload: &Value,
    ) -> ConnectorDispatchResult;
}

pub struct ConnectorRegistry {
    connectors: HashMap<String, Arc<dyn Connector>>,
}

impl Default for ConnectorRegistry {
    fn default() -> Self {
        Self::with_builtins()
    }
}

impl ConnectorRegistry {
    pub fn with_builtins() -> Self {
        let mut reg = Self {
            connectors: HashMap::new(),
        };
        reg.register(Arc::new(builtins::BolnaConnector::new()));
        reg.register(Arc::new(builtins::SlackConnector::new()));
        reg.register(Arc::new(builtins::GitHubConnector::new()));
        reg.register(Arc::new(builtins::LinearJiraConnector::new()));
        reg.register(Arc::new(builtins::GenericWebhookConnector::new()));
        reg
    }

    pub fn register(&mut self, connector: Arc<dyn Connector>) {
        self.connectors
            .insert(connector.kind().to_string(), connector);
    }

    pub fn get(&self, kind: &str) -> Option<Arc<dyn Connector>> {
        self.connectors.get(kind).cloned()
    }

    pub fn catalog(&self) -> Vec<ConnectorCatalogItem> {
        let mut items: Vec<ConnectorCatalogItem> = self
            .connectors
            .values()
            .map(|c| ConnectorCatalogItem {
                kind: c.kind().to_string(),
                display_name: c.display_name().to_string(),
                description: c.description().to_string(),
                config_fields: c.config_fields(),
                secret_fields: c.secret_fields(),
            })
            .collect();
        items.sort_by(|a, b| a.kind.cmp(&b.kind));
        items
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VoiceCallRequest {
    pub recipient_phone: String,
    pub user_data: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VoiceCallInitResult {
    pub execution_id: String,
    pub status: String,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VoiceExecutionStatus {
    pub execution_id: String,
    pub status: String,
    pub provider_status: String,
    pub transcript: Option<String>,
    pub duration_seconds: Option<f64>,
    pub error: Option<String>,
    pub extracted_data: Option<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VoiceWebhookEvent {
    pub event_id: String,
    pub execution_id: Option<String>,
    pub status: String,
    pub provider_status: String,
    pub transcript: Option<String>,
    pub duration_seconds: Option<f64>,
    pub error: Option<String>,
    pub extracted_data: Option<Value>,
}

#[async_trait]
pub trait VoiceProvider: Send + Sync {
    fn provider_id(&self) -> &'static str;
    fn is_live(&self) -> bool;

    async fn initiate_call(&self, req: &VoiceCallRequest) -> Result<VoiceCallInitResult, String>;

    async fn fetch_execution(
        &self,
        execution_id: &str,
    ) -> Result<Option<VoiceExecutionStatus>, String>;

    fn verify_webhook(&self, headers: &HeaderMap, body: &[u8], client_ip: Option<&str>) -> bool;

    fn normalize_webhook(&self, payload: &Value, raw_body: &[u8]) -> VoiceWebhookEvent;
}

pub struct ResolvedVoiceProvider {
    pub provider: Arc<dyn VoiceProvider>,
    pub provider_name: String,
    pub configured: bool,
    pub mode: &'static str,
    pub base_url: String,
    pub config_source: &'static str,
}
