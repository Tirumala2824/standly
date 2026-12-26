use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use utoipa::ToSchema;

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ConnectorCatalogField {
    pub key: String,
    pub label: String,
    pub required: bool,
    pub placeholder: String,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ConnectorCatalogEntry {
    pub kind: String,
    pub display_name: String,
    pub description: String,
    pub config_fields: Vec<ConnectorCatalogField>,
    pub secret_fields: Vec<ConnectorCatalogField>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ConnectorTestResult {
    pub ok: bool,
    pub message: String,
    pub latency_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ConnectorDispatchResult {
    pub delivered: bool,
    pub status_code: Option<u16>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct McpToolView {
    pub tool_name: String,
    pub description: String,
    pub input_schema: Value,
    pub required_permission: String,
    pub requires_approval: bool,
    pub enabled: bool,
    pub discovered_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct McpToolApprovalView {
    pub id: String,
    pub connector_id: String,
    pub tool_name: String,
    pub arguments: Value,
    pub requested_by: String,
    pub requested_by_account_id: String,
    pub status: String,
    pub decided_by: Option<String>,
    pub decided_at: Option<String>,
    pub decision_note: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ConnectorView {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub enabled: bool,
    pub config: HashMap<String, Value>,
    pub secrets: HashMap<String, String>,
    pub last_tested_at: Option<String>,
    pub last_test_ok: Option<bool>,
    pub last_test_message: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    #[serde(default)]
    pub mcp_tools: Vec<McpToolView>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ConnectorCatalogResponse {
    pub catalog: Vec<ConnectorCatalogEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ConnectorsListResponse {
    pub connectors: Vec<ConnectorView>,
    pub catalog: Vec<ConnectorCatalogEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ConnectorSingleResponse {
    pub connector: ConnectorView,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ConnectorDeletedResponse {
    pub deleted: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ConnectorTestResponse {
    pub result: ConnectorTestResult,
    pub connector: ConnectorView,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tools: Option<Vec<McpToolView>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ConnectorDispatchResponse {
    pub result: ConnectorDispatchResult,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CreateConnectorRequest {
    pub kind: String,
    pub name: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub config: Value,
    #[serde(default)]
    pub secrets: HashMap<String, String>,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct UpdateConnectorRequest {
    pub name: Option<String>,
    pub enabled: Option<bool>,
    pub config: Option<Value>,
    pub secrets: Option<HashMap<String, String>>,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct DispatchConnectorRequest {
    pub event: String,
    #[serde(default)]
    pub payload: Value,
}
