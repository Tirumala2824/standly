pub mod builtins;
pub mod crypto;
pub mod ssrf;

use async_trait::async_trait;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;

use crate::config::RunMode;
pub use standly_domain::{
    ConnectorCatalogEntry as ConnectorCatalogItem, ConnectorCatalogField as ConnectorFieldSpec,
    ConnectorDispatchResult, ConnectorManifest, ConnectorTestResult,
};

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
