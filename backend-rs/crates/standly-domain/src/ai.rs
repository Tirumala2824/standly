use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use utoipa::ToSchema;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum CommitmentStatus {
    Completed,
    InProgress,
    NotCompleted,
    #[default]
    Unknown,
}

impl CommitmentStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            CommitmentStatus::Completed => "completed",
            CommitmentStatus::InProgress => "in_progress",
            CommitmentStatus::NotCompleted => "not_completed",
            CommitmentStatus::Unknown => "unknown",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ExtractedUpdate {
    pub employee_name: String,
    #[serde(default)]
    pub yesterday_update: Option<String>,
    #[serde(default)]
    pub previous_commitment_status: CommitmentStatus,
    #[serde(default)]
    pub today_plan: Option<String>,
    #[serde(default)]
    pub blockers: Vec<String>,
    #[serde(default)]
    pub dependencies: Vec<String>,
    #[serde(default)]
    pub uncertain_dependencies: Vec<String>,
    #[serde(default)]
    pub expected_date: Option<String>,
    #[serde(default)]
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct SkillMetadata {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    #[serde(default = "default_skill_category")]
    pub category: String,
    pub input_schema: HashMap<String, Value>,
    pub output_schema: HashMap<String, Value>,
    #[serde(default)]
    pub config_schema: HashMap<String, Value>,
    #[serde(default = "default_required_permissions")]
    pub required_permissions: Vec<String>,
    #[serde(default)]
    pub requires_human_approval: bool,
    #[serde(default = "default_timeout_seconds")]
    pub timeout_seconds: f64,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_lifecycle_state")]
    pub state: String,
}

fn default_skill_category() -> String {
    "standup".to_string()
}

fn default_required_permissions() -> Vec<String> {
    vec!["skills:run".to_string()]
}

fn default_timeout_seconds() -> f64 {
    15.0
}

fn default_true() -> bool {
    true
}

fn default_lifecycle_state() -> String {
    "enabled".to_string()
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct SkillExecuteRequest {
    #[serde(default)]
    pub input: HashMap<String, Value>,
    #[serde(default)]
    pub config: Option<HashMap<String, Value>>,
    #[serde(default)]
    pub context: Option<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct SkillExecuteResponse {
    pub skill_id: String,
    pub version: String,
    pub ok: bool,
    pub output: HashMap<String, Value>,
    pub duration_ms: f64,
    #[serde(default)]
    pub warnings: Vec<String>,
    #[serde(default)]
    pub approval_required: bool,
    #[serde(default)]
    pub approval_proposal: Option<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct SkillListResponse {
    pub skills: Vec<SkillMetadata>,
    #[serde(default = "default_true")]
    pub reachable: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct SkillRunResult {
    pub skill: String,
    pub skill_id: String,
    pub version: String,
    pub ok: bool,
    pub duration_ms: f64,
    pub output: HashMap<String, Value>,
    #[serde(default)]
    pub warnings: Vec<String>,
    #[serde(default)]
    pub approval_required: bool,
    #[serde(default)]
    pub approval_proposal: Option<Value>,
}

impl From<SkillExecuteResponse> for SkillRunResult {
    fn from(resp: SkillExecuteResponse) -> Self {
        Self {
            skill: resp.skill_id.clone(),
            skill_id: resp.skill_id,
            version: resp.version,
            ok: resp.ok,
            duration_ms: resp.duration_ms,
            output: resp.output,
            warnings: resp.warnings,
            approval_required: resp.approval_required,
            approval_proposal: resp.approval_proposal,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct RedactRequest {
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct RedactResponse {
    pub redacted: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ExtractRequest {
    pub transcript: String,
    pub employee_name: String,
    #[serde(default)]
    pub known_names: Vec<String>,
    #[serde(default)]
    pub roster: Option<HashMap<i64, String>>,
    #[serde(default)]
    pub aliases: Option<Vec<(String, i64, Option<i64>)>>,
    #[serde(default)]
    pub extracted_data: Option<HashMap<String, Value>>,
    #[serde(default)]
    pub today: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ExtractResponse {
    pub update: ExtractedUpdate,
    pub method: String,
    pub redacted_transcript: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extract_response_roundtrip_matches_python_schema() {
        let json = r#"{
            "update": {
                "employee_name": "Rahul",
                "yesterday_update": "Finished API",
                "previous_commitment_status": "completed",
                "today_plan": "Deploy",
                "blockers": ["CI flake"],
                "dependencies": ["Priya"],
                "uncertain_dependencies": [],
                "expected_date": "2026-04-12",
                "notes": null
            },
            "method": "rules",
            "redacted_transcript": "Finished API"
        }"#;
        let parsed: ExtractResponse = serde_json::from_str(json).unwrap();
        assert_eq!(parsed.update.employee_name, "Rahul");
        assert_eq!(
            parsed.update.previous_commitment_status,
            CommitmentStatus::Completed
        );
        assert_eq!(parsed.method, "rules");
    }
}
