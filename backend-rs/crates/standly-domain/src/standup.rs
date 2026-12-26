use chrono::{NaiveDate, NaiveTime};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use utoipa::ToSchema;

use crate::{AppError, AppResult};

/// Validate an IANA timezone identifier (e.g. `America/New_York`, `Asia/Kolkata`, `Europe/London`).
pub fn validate_iana_timezone(tz: &str) -> AppResult<String> {
    let trimmed = tz.trim();
    if trimmed.is_empty() {
        return Err(AppError::Unprocessable(
            "timezone must be a valid IANA timezone identifier".into(),
        ));
    }
    trimmed.parse::<chrono_tz::Tz>().map_err(|_| {
        AppError::Unprocessable(format!(
            "invalid IANA timezone '{trimmed}'; use an identifier like 'America/New_York' or 'Asia/Kolkata'"
        ))
    })?;
    Ok(trimmed.to_string())
}

/// Validate a 24-hour `HH:MM` calling window time string.
pub fn validate_calling_window_time(value: &str, field: &str) -> AppResult<String> {
    let trimmed = value.trim();
    if trimmed.len() != 5 || NaiveTime::parse_from_str(trimmed, "%H:%M").is_err() {
        return Err(AppError::Unprocessable(format!(
            "{field} must be in HH:MM 24-hour format (e.g. 09:30)"
        )));
    }
    Ok(trimmed.to_string())
}

/// Validate a language code (non-empty, max 16 chars, ASCII letters/digits/hyphens).
pub fn validate_language(lang: &str) -> AppResult<String> {
    let trimmed = lang.trim();
    if trimmed.is_empty()
        || trimmed.len() > 16
        || !trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(AppError::Unprocessable(
            "language must be a valid language code (e.g. 'en', 'hi', 'es')".into(),
        ));
    }
    Ok(trimmed.to_string())
}

/// Validate an ISO `YYYY-MM-DD` date string.
pub fn validate_iso_date(value: &str, field: &str) -> AppResult<(String, NaiveDate)> {
    let trimmed = value.trim();
    if trimmed.len() != 10 {
        return Err(AppError::Unprocessable(format!(
            "{field} must be a valid YYYY-MM-DD date"
        )));
    }
    let parsed = NaiveDate::parse_from_str(trimmed, "%Y-%m-%d")
        .map_err(|_| AppError::Unprocessable(format!("{field} must be a valid YYYY-MM-DD date")))?;
    Ok((trimmed.to_string(), parsed))
}

/// Validate an inclusive out-of-office date range where `ooo_end_date >= ooo_start_date`.
pub fn validate_ooo_range(start: &str, end: &str) -> AppResult<(String, String)> {
    let (start_str, start_date) = validate_iso_date(start, "ooo_start_date")?;
    let (end_str, end_date) = validate_iso_date(end, "ooo_end_date")?;
    if end_date < start_date {
        return Err(AppError::Unprocessable(
            "ooo_end_date must be on or after ooo_start_date".into(),
        ));
    }
    Ok((start_str, end_str))
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct HealthResponse {
    pub status: String,
    pub service: String,
    pub mode: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ReadinessChecks {
    pub database: String,
    pub ai_service: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ReadyResponse {
    pub status: String,
    pub checks: ReadinessChecks,
    pub mode: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct Evidence {
    pub update_id: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub call_id: Option<i64>,
    pub employee: String,
    pub update_date: Option<String>,
    pub quote: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subject: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct MetaSummary {
    pub visible_people_count: usize,
    pub calls_count: i64,
    pub total_updates_count: i64,
    pub latest_update_date: Option<String>,
    pub available_update_dates: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ReviewDecision {
    Accepted,
    Dismissed,
    Deferred,
    Resolved,
    ClarificationRequested,
    Edited,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum DismissReason {
    NotADependency,
    NotABlocker,
    AlreadyResolved,
    WrongPerson,
    WrongCommitment,
    Duplicate,
    WrongRecommendation,
    Other,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct InsightReview {
    pub decision: ReviewDecision,
    pub reason: Option<DismissReason>,
    pub note: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub edited_summary: Option<String>,
    pub reviewer_name: String,
    pub reviewed_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum InsightKind {
    CircularDependency,
    OneWayDependency,
    AmbiguousDependency,
    RecurringBlocker,
    DelayedCommitment,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum InsightState {
    Open,
    Accepted,
    Deferred,
    Dismissed,
    Resolved,
    ClarificationRequested,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum InsightStatus {
    Potential,
    Uncertain,
    Confirmed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum InsightSeverity {
    High,
    Medium,
    Low,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct Insight {
    pub id: String,
    pub kind: InsightKind,
    pub status: InsightStatus,
    pub severity: InsightSeverity,
    pub title: String,
    pub body: String,
    pub employees: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub employee_ids: Option<Vec<i64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub candidates: Option<Vec<String>>,
    pub evidence: Vec<Evidence>,
    pub recommended_action: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub review: Option<InsightReview>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub review_history: Option<Vec<InsightReview>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<InsightState>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub edited_summary: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub new_evidence_since_review: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_seen_date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_seen_date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_new: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub needs_review: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub days_reported: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_seen: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub commitment_id: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subject_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actions: Option<Vec<Action>>,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct InsightReviewRequest {
    pub decision: String,
    pub reason: Option<String>,
    pub note: Option<String>,
    pub edited_summary: Option<String>,
    pub as_of: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct InsightReviewCreatedResponse {
    pub id: i64,
    pub insight_id: String,
    pub decision: String,
    pub reason: Option<String>,
    pub note: Option<String>,
    pub edited_summary: Option<String>,
    pub reviewer_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct CommitmentEvent {
    pub id: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub commitment_id: Option<i64>,
    pub status: String,
    pub note: Option<String>,
    pub source_update_id: Option<i64>,
    pub day: Option<String>,
    pub actor: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum EffectiveCommitmentStatus {
    Open,
    InProgress,
    Delayed,
    ReportedDone,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct Commitment {
    pub id: i64,
    pub employee_id: i64,
    pub employee_name: String,
    pub description: String,
    pub expected_date: Option<String>,
    pub status: String,
    pub effective_status: EffectiveCommitmentStatus,
    pub reported_done: bool,
    pub verified: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub verification_method: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub verified_by: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub verified_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub verification_label: Option<String>,
    pub blocker: Option<String>,
    pub source_update_id: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub events: Option<Vec<CommitmentEvent>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct CommitmentVerifiedResponse {
    pub id: i64,
    pub verified: bool,
    pub verification_method: String,
    pub verified_by: String,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CommitmentStatusRequest {
    pub status: String,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct CommitmentStatusResponse {
    pub id: i64,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct UpdateRow {
    pub id: i64,
    pub employee_id: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub call_id: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub call_source: Option<String>,
    pub employee_name: String,
    pub update_date: String,
    pub yesterday_update: Option<String>,
    pub previous_commitment_status: String,
    pub today_plan: Option<String>,
    pub blockers: Vec<String>,
    pub dependencies: Vec<String>,
    pub uncertain_dependencies: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expected_date: Option<String>,
    pub extraction_method: String,
    pub corrected: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct UpdateCorrectionRequest {
    pub yesterday_update: Option<String>,
    pub today_plan: Option<String>,
    pub blockers: Option<Vec<String>>,
    pub dependencies: Option<Vec<String>>,
    pub uncertain_dependencies: Option<Vec<String>>,
    pub previous_commitment_status: Option<String>,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct UpdateCorrection {
    pub id: i64,
    pub update_id: i64,
    pub field: String,
    pub old_value: Option<String>,
    pub new_value: Option<String>,
    pub corrected_by: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct EmployeeLastCall {
    pub status: String,
    pub call_date: Option<String>,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct Employee {
    pub id: i64,
    pub team_id: i64,
    pub name: String,
    pub phone: String,
    pub role: Option<String>,
    pub team: String,
    pub consent: bool,
    pub calling_window_start: String,
    pub calling_window_end: String,
    pub timezone: String,
    pub language: String,
    pub skip_date: Option<String>,
    pub skipping_today: bool,
    pub ooo_start_date: Option<String>,
    pub ooo_end_date: Option<String>,
    pub out_of_office_today: bool,
    pub consent_updated_at: Option<String>,
    pub created_at: String,
    pub last_call: Option<EmployeeLastCall>,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CreateEmployeeRequest {
    pub name: String,
    pub phone: String,
    pub role: Option<String>,
    #[serde(default = "default_team_id")]
    pub team_id: i64,
    #[serde(default)]
    pub consent: bool,
    #[serde(default = "default_start")]
    pub calling_window_start: String,
    #[serde(default = "default_end")]
    pub calling_window_end: String,
    #[serde(default = "default_tz")]
    pub timezone: String,
    #[serde(default = "default_lang")]
    pub language: String,
}

fn default_team_id() -> i64 {
    1
}
fn default_start() -> String {
    "10:00".into()
}
fn default_end() -> String {
    "18:00".into()
}
fn default_tz() -> String {
    "Asia/Kolkata".into()
}
fn default_lang() -> String {
    "en".into()
}

impl CreateEmployeeRequest {
    pub fn validate(&self) -> AppResult<()> {
        validate_iana_timezone(&self.timezone)?;
        validate_calling_window_time(&self.calling_window_start, "calling_window_start")?;
        validate_calling_window_time(&self.calling_window_end, "calling_window_end")?;
        validate_language(&self.language)?;
        Ok(())
    }
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct UpdateEmployeeRequest {
    pub name: Option<String>,
    pub phone: Option<String>,
    pub role: Option<String>,
    pub consent: Option<bool>,
    pub calling_window_start: Option<String>,
    pub calling_window_end: Option<String>,
    pub timezone: Option<String>,
    pub language: Option<String>,
    pub skip_date: Option<String>,
}

impl UpdateEmployeeRequest {
    pub fn validate(&self) -> AppResult<()> {
        if let Some(ref tz) = self.timezone {
            validate_iana_timezone(tz)?;
        }
        if let Some(ref start) = self.calling_window_start {
            validate_calling_window_time(start, "calling_window_start")?;
        }
        if let Some(ref end) = self.calling_window_end {
            validate_calling_window_time(end, "calling_window_end")?;
        }
        if let Some(ref lang) = self.language {
            validate_language(lang)?;
        }
        if let Some(ref skip) = self.skip_date {
            if !skip.trim().is_empty() {
                validate_iso_date(skip, "skip_date")?;
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct EmployeeCallSummary {
    pub id: i64,
    pub execution_id: Option<String>,
    pub status: String,
    pub source: String,
    pub call_date: Option<String>,
    pub duration_seconds: Option<f64>,
    pub processing_status: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum CallSource {
    Live,
    Simulated,
    Seed,
}

impl CallSource {
    pub fn from_db(s: &str) -> Self {
        match s {
            "live" => Self::Live,
            "seed" => Self::Seed,
            _ => Self::Simulated,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct WebhookEventRow {
    pub event_id: String,
    pub provider_status: Option<String>,
    pub result: Option<String>,
    pub received_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct WebhookResultResponse {
    pub result: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct CallRecord {
    pub id: i64,
    pub employee_id: i64,
    pub employee_name: String,
    pub execution_id: Option<String>,
    pub status: String,
    pub provider_status: Option<String>,
    pub source: CallSource,
    pub is_simulated: bool,
    pub call_date: Option<String>,
    pub duration_seconds: Option<f64>,
    pub error: Option<String>,
    pub processing_status: String,
    pub processing_error: Option<String>,
    pub last_synced_at: Option<String>,
    pub updated_at: Option<String>,
    pub created_at: String,
    pub has_transcript: bool,
    pub transcript_purged_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub update_id: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retry_eligible: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transcript: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct CallCommitmentEvent {
    pub id: i64,
    pub status: String,
    pub note: Option<String>,
    pub source_update_id: Option<i64>,
    pub day: Option<String>,
    pub actor: String,
    pub created_at: String,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct CallCorrectionSummary {
    pub field: String,
    pub old_value: Option<String>,
    pub new_value: Option<String>,
    pub corrected_by: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct CallDetail {
    pub id: i64,
    pub employee_id: i64,
    pub employee_name: String,
    pub execution_id: Option<String>,
    pub status: String,
    pub provider_status: Option<String>,
    pub source: CallSource,
    pub is_simulated: bool,
    pub call_date: Option<String>,
    pub duration_seconds: Option<f64>,
    pub error: Option<String>,
    pub processing_status: String,
    pub processing_error: Option<String>,
    pub last_synced_at: Option<String>,
    pub updated_at: Option<String>,
    pub created_at: String,
    pub has_transcript: bool,
    pub transcript_purged_at: Option<String>,
    pub transcript: Option<String>,
    pub update: Option<UpdateRow>,
    pub commitment_events: Vec<CallCommitmentEvent>,
    pub promises: Vec<PromiseRow>,
    pub corrections: Vec<CallCorrectionSummary>,
    pub webhook_events: Vec<WebhookEventRow>,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CallInitiateRequest {
    pub employee_id: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct CallContextCommitment {
    pub description: String,
    pub expected_date: Option<String>,
    pub status: String,
    pub blocker: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct CallContext {
    pub employee_name: String,
    pub role: Option<String>,
    pub language: String,
    pub previous_commitments: Vec<CallContextCommitment>,
    pub last_reported_blockers: Vec<String>,
    pub scrum_questions: Vec<String>,
    pub teammates_waiting_on_you: Vec<Value>,
    pub approved_follow_up_questions: Vec<String>,
    pub updates_for_you: Vec<Value>,
    pub your_open_promises: Vec<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct CallInitiateResponse {
    pub call_id: i64,
    pub execution_id: String,
    pub status: String,
    pub source: CallSource,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    pub context: CallContext,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct CallContextPreviewResponse {
    pub as_of: String,
    pub live: bool,
    pub user_data: CallContext,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct CallsSyncResponse {
    pub synced: usize,
    pub updated: usize,
    pub results: Vec<Value>,
    pub mode: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ActionKind {
    CoordinateSync,
    FollowUpQuestion,
    RelayEta,
}

impl ActionKind {
    pub fn from_db(s: &str) -> Self {
        match s {
            "follow_up_question" => Self::FollowUpQuestion,
            "relay_eta" => Self::RelayEta,
            _ => Self::CoordinateSync,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ActionState {
    Proposed,
    Approved,
    Rejected,
    Delivered,
}

impl ActionState {
    pub fn from_db(s: &str) -> Self {
        match s {
            "approved" => Self::Approved,
            "rejected" => Self::Rejected,
            "delivered" => Self::Delivered,
            _ => Self::Proposed,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct Action {
    pub id: i64,
    pub insight_id: Option<String>,
    pub promise_id: Option<i64>,
    pub kind: ActionKind,
    pub description: String,
    pub target_employee_id: Option<i64>,
    pub target_name: Option<String>,
    pub payload: HashMap<String, Value>,
    pub state: ActionState,
    pub decided_by: Option<String>,
    pub decided_at: Option<String>,
    pub decision_note: Option<String>,
    pub delivered_call_id: Option<i64>,
    pub executes: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_date: Option<String>,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct ActionDecisionRequest {
    pub decision: String,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ActionDecisionResponse {
    pub id: i64,
    pub state: String,
    pub decided_by: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum PromiseState {
    Open,
    Delivered,
    Cancelled,
}

impl PromiseState {
    pub fn from_db(s: &str) -> Self {
        match s {
            "delivered" => Self::Delivered,
            "cancelled" => Self::Cancelled,
            _ => Self::Open,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum EffectivePromiseState {
    Open,
    PastDue,
    Delivered,
    Cancelled,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct PromiseRow {
    pub id: i64,
    pub owner_id: i64,
    pub owner_name: Option<String>,
    pub beneficiary_id: i64,
    pub beneficiary_name: String,
    pub subject: String,
    pub due_date: Option<String>,
    pub due_time: Option<String>,
    pub source_update_id: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_call_id: Option<i64>,
    pub quote: Option<String>,
    pub state: PromiseState,
    pub effective_state: EffectivePromiseState,
    pub created_date: Option<String>,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct PromiseStateRequest {
    pub state: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct PromiseStateResponse {
    pub id: i64,
    pub state: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct GraphNode {
    pub id: i64,
    pub name: String,
    #[serde(default)]
    pub team: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct GraphEdge {
    pub from_id: i64,
    pub to_id: i64,
    pub from: String,
    pub to: String,
    pub subject: String,
    pub mutual: bool,
    pub evidence: Vec<Evidence>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct DependencyGraphData {
    pub as_of: String,
    pub nodes: Vec<GraphNode>,
    pub edges: Vec<GraphEdge>,
    #[serde(default)]
    pub promises: Vec<PromiseRow>,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct AddAliasRequest {
    pub alias: String,
    pub employee_id: i64,
    pub speaker_id: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct AliasResponse {
    pub alias: String,
    pub employee_id: i64,
    pub speaker_id: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct CorrectionCount {
    pub field: String,
    pub n: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct QualityResponse {
    pub by_kind: HashMap<String, Value>,
    pub corrections: Vec<CorrectionCount>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum TimelineEventType {
    Update,
    Commitment,
    Promise,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct TimelineEvent {
    #[serde(rename = "type")]
    pub event_type: TimelineEventType,
    pub at: String,
    pub employee: String,
    pub update_id: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub call_id: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub commitment_id: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ReportSummary {
    pub employees_registered: usize,
    pub eligible_engineers: usize,
    pub calls_completed: usize,
    pub calls_pending: usize,
    pub calls_failed: usize,
    pub not_called_yet: usize,
    pub skipped_today: usize,
    pub updates_today: usize,
    pub blockers_reported_today: usize,
    pub active_blockers: usize,
    pub commitments_incomplete: usize,
    pub awaiting_verification: usize,
    pub insight_count: usize,
    pub new_insights: usize,
    pub needs_review: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ReportEmployeeRef {
    pub employee_id: i64,
    pub employee: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ReportTeamMember {
    pub employee_id: i64,
    pub employee: String,
    pub latest_update_date: String,
    pub yesterday_update: Option<String>,
    pub today_plan: Option<String>,
    pub blockers: Vec<String>,
    pub source_update_id: i64,
    pub call_id: Option<i64>,
    pub reported_today: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct DailyReport {
    pub date: String,
    pub team_filter: Option<String>,
    pub summary: ReportSummary,
    pub definitions: HashMap<String, String>,
    pub not_called_yet: Vec<ReportEmployeeRef>,
    pub skipped: Vec<ReportEmployeeRef>,
    pub key_insights: Vec<String>,
    pub recommended_actions: Vec<String>,
    pub insights: Vec<Insight>,
    pub team: Vec<ReportTeamMember>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct VoiceStatusResponse {
    pub provider: String,
    pub mode: String,
    #[serde(rename = "app_mode")]
    pub app_mode: String,
    pub configured: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config_source: Option<String>,
    pub base_url: String,
    pub calling_window_default: String,
    pub can_initiate_calls: bool,
    pub can_use_voice: bool,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct VoiceQueryRequest {
    pub question: String,
    pub date: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct CitedSource {
    pub update_id: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub call_id: Option<i64>,
    pub employee: String,
    pub date: Option<String>,
    pub quote: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AgentReply {
    pub question: String,
    pub spoken: String,
    pub lead: String,
    pub items: Vec<String>,
    pub sources: Vec<CitedSource>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub matched_insight_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grounded: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub intent: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub handled_by: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct DemoScenario {
    pub id: String,
    pub employee: String,
    pub title: String,
    pub shows: Vec<String>,
    pub duration_seconds: f64,
    pub lines: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct DemoScenarioDetail {
    pub id: String,
    pub employee: String,
    pub title: String,
    pub shows: Vec<String>,
    pub duration_seconds: f64,
    pub transcript: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum AppMode {
    Local,
    Demo,
    Production,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct DemoStatus {
    pub mode: AppMode,
    pub is_demo: bool,
    pub clock: String,
    pub clock_pinned: bool,
    pub bolna_live: bool,
    pub scenarios: Vec<DemoScenario>,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct SimulateCallRequest {
    pub employee_id: i64,
    pub scenario_id: Option<String>,
    pub transcript: Option<Vec<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct SimulationTraceStep {
    pub step: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<String>,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct SimulationResult {
    pub call_id: i64,
    pub execution_id: String,
    pub update_id: i64,
    pub source: CallSource,
    pub status: String,
    pub context_sent: HashMap<String, Value>,
    pub trace: Vec<SimulationTraceStep>,
    pub update: Option<UpdateRow>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct DemoResetResponse {
    pub reset: bool,
    pub employees: usize,
    pub updates: usize,
    pub clock: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct SelfEmployeeProfile {
    pub id: i64,
    pub name: String,
    pub role: Option<String>,
    pub consent: bool,
    pub calling_window_start: String,
    pub calling_window_end: String,
    pub timezone: String,
    pub language: String,
    pub skip_date: Option<String>,
    pub skipping_today: bool,
    pub ooo_start_date: Option<String>,
    pub ooo_end_date: Option<String>,
    pub out_of_office_today: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct TranscriptViewEvent {
    pub actor: String,
    pub created_at: String,
    pub call_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct SelfRecordResponse {
    pub employee: SelfEmployeeProfile,
    pub updates: Vec<UpdateRow>,
    pub commitments: Vec<Commitment>,
    pub promises: Vec<PromiseRow>,
    pub transcript_views: Vec<TranscriptViewEvent>,
    pub never_stored: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exported_at: Option<String>,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct ConsentRequest {
    pub consent: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ConsentResponse {
    pub consent: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct SkipTodayResponse {
    pub skip_date: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct SkipClearedResponse {
    pub skip_date: Option<String>,
    pub skipping_today: bool,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct UpdateSelfPreferencesRequest {
    pub calling_window_start: Option<String>,
    pub calling_window_end: Option<String>,
    pub timezone: Option<String>,
    pub language: Option<String>,
}

impl UpdateSelfPreferencesRequest {
    pub fn validate(&self) -> AppResult<()> {
        if let Some(ref tz) = self.timezone {
            validate_iana_timezone(tz)?;
        }
        if let Some(ref start) = self.calling_window_start {
            validate_calling_window_time(start, "calling_window_start")?;
        }
        if let Some(ref end) = self.calling_window_end {
            validate_calling_window_time(end, "calling_window_end")?;
        }
        if let Some(ref lang) = self.language {
            validate_language(lang)?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct SetOooRequest {
    pub ooo_start_date: String,
    pub ooo_end_date: String,
}

impl SetOooRequest {
    pub fn validate(&self) -> AppResult<(String, String)> {
        validate_ooo_range(&self.ooo_start_date, &self.ooo_end_date)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct OooRangeResponse {
    pub ooo_start_date: Option<String>,
    pub ooo_end_date: Option<String>,
    pub out_of_office_today: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct DeletionRequestResponse {
    pub status: String,
    pub detail: String,
}
