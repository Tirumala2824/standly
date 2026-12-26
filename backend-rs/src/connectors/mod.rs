pub mod builtins;
pub mod crypto;
pub mod ssrf;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;

use crate::config::RunMode;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConnectorManifest {
    pub allowed_operations: Vec<String>,
    pub allowed_hosts: Vec<String>,
    pub require_https_in_prod: bool,
    pub default_require_approval: bool,
    pub allowed_env_vars: Vec<String>,
}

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
    pub manifest: ConnectorManifest,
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
    fn manifest(&self) -> ConnectorManifest;

    fn validate(
        &self,
        config: &Value,
        secrets: &HashMap<String, String>,
        mode: &RunMode,
    ) -> Result<(), String>;

    async fn health_check(
        &self,
        config: &Value,
        secrets: &HashMap<String, String>,
        mode: &RunMode,
    ) -> ConnectorTestResult;

    async fn dispatch(
        &self,
        config: &Value,
        secrets: &HashMap<String, String>,
        event: &str,
        payload: &Value,
        mode: &RunMode,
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
                manifest: c.manifest(),
            })
            .collect();
        items.sort_by(|a, b| a.kind.cmp(&b.kind));
        items
    }
}
