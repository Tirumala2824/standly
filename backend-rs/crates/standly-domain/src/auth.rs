use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use utoipa::ToSchema;

use crate::error::{AppError, AppResult};

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct PermissionDef {
    pub key: String,
    pub label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedRole {
    pub id: String,
    pub label: String,
    pub group: String,
    pub tier: i64,
    pub inherits: Vec<String>,
    pub scope: String,
    pub visible_role_ids: Vec<String>,
    pub tone: String,
    pub permissions: Vec<String>,
    pub effective_permissions: Vec<String>,
    pub effective_visible_role_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UserView {
    pub account_id: String,
    pub email: String,
    pub name: String,
    pub title: String,
    pub team: String,
    pub role_id: String,
    pub role_label: String,
    pub role_group: String,
    pub role_tone: String,
    pub scope: String,
    pub permissions: Vec<String>,
    pub visible_role_ids: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct AuthUser {
    pub session_id: String,
    pub account_id: String,
    pub email: String,
    pub name: String,
    pub title: String,
    pub team: String,
    pub role: ResolvedRole,
}

impl AuthUser {
    pub fn has_permission(&self, perm: &str) -> bool {
        self.role.effective_permissions.iter().any(|p| p == perm)
    }

    pub fn require_permission(&self, perm: &str) -> AppResult<()> {
        if self.has_permission(perm) {
            Ok(())
        } else {
            Err(AppError::Forbidden(format!(
                "Forbidden: role \"{}\" lacks permission \"{}\"",
                self.role.label, perm
            )))
        }
    }

    pub fn to_user_view(&self) -> UserView {
        UserView {
            account_id: self.account_id.clone(),
            email: self.email.clone(),
            name: self.name.clone(),
            title: self.title.clone(),
            team: self.team.clone(),
            role_id: self.role.id.clone(),
            role_label: self.role.label.clone(),
            role_group: self.role.group.clone(),
            role_tone: self.role.tone.clone(),
            scope: self.role.scope.clone(),
            permissions: self.role.effective_permissions.clone(),
            visible_role_ids: self.role.effective_visible_role_ids.clone(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct DirectoryUser {
    pub id: String,
    pub name: String,
    pub title: String,
    pub team: String,
    pub role_id: String,
    pub role_label: String,
    pub role_group: String,
    pub role_tier: i64,
    pub role_tone: String,
    pub source: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub phone: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub consent: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub calling_window: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub backend_employee_id: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct HiddenRoleSummary {
    pub role_id: String,
    pub role_label: String,
    pub role_group: String,
    pub count: usize,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct RoleCoverageRow {
    pub role_id: String,
    pub role_label: String,
    pub role_group: String,
    pub role_tier: i64,
    pub role_tone: String,
    pub total_count: usize,
    pub visible_count: usize,
    pub hidden_count: usize,
    pub visible: bool,
    pub reason: Option<String>,
}

#[derive(Debug, Clone)]
pub struct DirectoryResult {
    pub total_users_in_source: usize,
    pub visible_users: Vec<DirectoryUser>,
    pub hidden_users_count: usize,
    pub hidden_roles: Vec<HiddenRoleSummary>,
    pub role_coverage: Vec<RoleCoverageRow>,
    pub allowed_names: HashSet<String>,
    pub allowed_backend_ids: HashSet<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct SessionView {
    pub id: String,
    pub user_agent: Option<String>,
    pub ip_address: Option<String>,
    pub created_at: String,
    pub last_seen_at: String,
    pub expires_at: String,
    pub is_current: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct DemoAccountView {
    pub id: String,
    pub name: String,
    pub email: String,
    pub title: String,
    pub team: String,
    pub role_id: String,
    pub role_label: String,
    pub role_group: String,
    pub role_tone: String,
    pub demo_passcode: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct DemoAccountsResponse {
    pub accounts: Vec<DemoAccountView>,
    pub roles: Vec<ResolvedRole>,
    pub permissions: Vec<PermissionDef>,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct LoginRequest {
    pub email: String,
    pub passcode: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct LoginResponse {
    pub user: UserView,
    pub csrf_token: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct OkResponse {
    pub ok: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct DirectoryActorView {
    pub name: String,
    pub email: String,
    pub team: String,
    pub role_id: String,
    pub role_label: String,
    pub role_tone: String,
    pub scope: String,
    pub permissions: Vec<String>,
    pub visible_role_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct DirectoryResponse {
    pub actor: DirectoryActorView,
    pub total_users_in_source: usize,
    pub visible_users: Vec<DirectoryUser>,
    pub hidden_users_count: usize,
    pub hidden_roles: Vec<HiddenRoleSummary>,
    pub role_coverage: Vec<RoleCoverageRow>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct SessionsResponse {
    pub sessions: Vec<SessionView>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct SessionRevokedResponse {
    pub revoked: String,
}

#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
pub struct RevokeAllSessionsRequest {
    #[serde(default)]
    pub include_current: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct SessionsRevokedAllResponse {
    pub revoked_count: u64,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct ChangePasscodeRequest {
    pub current_passcode: String,
    pub new_passcode: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ChangePasscodeResponse {
    pub ok: bool,
    pub other_sessions_revoked: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AccountView {
    pub id: String,
    pub name: String,
    pub email: String,
    pub title: String,
    pub team: String,
    pub role_id: String,
    pub active: bool,
    pub source: String,
    pub created_at: String,
    pub updated_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub linked_employee_id: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub linked_employee_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct AccountsListResponse {
    pub accounts: Vec<AccountView>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct AccountSingleResponse {
    pub account: AccountView,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CreateAccountStandupProfile {
    pub phone: String,
    #[serde(default)]
    pub consent: bool,
    #[serde(
        default = "default_account_calling_window_start",
        alias = "calling_window_start"
    )]
    pub calling_window_start: String,
    #[serde(
        default = "default_account_calling_window_end",
        alias = "calling_window_end"
    )]
    pub calling_window_end: String,
    #[serde(default = "default_account_timezone")]
    pub timezone: String,
    #[serde(default = "default_account_language")]
    pub language: String,
    #[serde(default)]
    pub role: Option<String>,
    #[serde(default = "default_account_team_id", alias = "team_id")]
    pub team_id: i64,
}

fn default_account_calling_window_start() -> String {
    "10:00".into()
}
fn default_account_calling_window_end() -> String {
    "18:00".into()
}
fn default_account_timezone() -> String {
    "Asia/Kolkata".into()
}
fn default_account_language() -> String {
    "en".into()
}
fn default_account_team_id() -> i64 {
    1
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CreateAccountRequest {
    pub name: String,
    pub email: String,
    pub title: String,
    #[serde(default)]
    pub team: String,
    pub role_id: String,
    pub passcode: String,
    #[serde(default, alias = "standup_profile")]
    pub standup_profile: Option<CreateAccountStandupProfile>,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UpdateAccountRequest {
    pub name: Option<String>,
    pub title: Option<String>,
    pub team: Option<String>,
    pub role_id: Option<String>,
    pub active: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct AccountDeactivatedResponse {
    pub deactivated: String,
    pub sessions_revoked: u64,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct ResetPasscodeRequest {
    pub new_passcode: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ResetPasscodeResponse {
    pub ok: bool,
    pub account_id: String,
    pub sessions_revoked: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct RbacRolesResponse {
    pub permissions: Vec<PermissionDef>,
    pub roles: Vec<ResolvedRole>,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CreateRoleRequest {
    pub id: String,
    pub label: String,
    #[serde(default = "default_group")]
    pub group: String,
    #[serde(default = "default_tier")]
    pub tier: i64,
    #[serde(default)]
    pub inherits: Vec<String>,
    #[serde(default = "default_scope")]
    pub scope: String,
    #[serde(default)]
    pub visible_role_ids: Vec<String>,
    #[serde(default = "default_tone")]
    pub tone: String,
    #[serde(default)]
    pub permissions: Vec<String>,
}

fn default_group() -> String {
    "custom".into()
}
fn default_tier() -> i64 {
    50
}
fn default_scope() -> String {
    "team".into()
}
fn default_tone() -> String {
    "#c8ff3e".into()
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct RoleCreatedResponse {
    pub role: Option<ResolvedRole>,
    pub roles: Vec<ResolvedRole>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct RoleDeletedResponse {
    pub deleted: String,
    pub roles: Vec<ResolvedRole>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct RoleAuditActor {
    pub name: String,
    pub role_id: String,
    pub role_label: String,
    pub scope: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct MissingRoleSummary {
    pub role_id: String,
    pub role_label: String,
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct RoleAuditResponse {
    pub actor: RoleAuditActor,
    pub defined_role_count: usize,
    pub visible_role_count: usize,
    pub missing_roles: Vec<MissingRoleSummary>,
    pub role_coverage: Vec<RoleCoverageRow>,
    pub total_users_in_source: usize,
    pub visible_users_count: usize,
}
