use axum::{async_trait, extract::FromRequestParts, http::request::Parts};
use serde::{Deserialize, Serialize};
use sqlx::{Row, SqlitePool};
use std::collections::{HashMap, HashSet};

use crate::auth::{password, sessions};
use crate::error::{AppError, AppResult};
use crate::state::AppState;

pub const DEFAULT_PERMISSIONS: &[(&str, &str)] = &[
    ("dashboard:view", "View dashboard"),
    ("brief:read", "Read daily brief"),
    ("voice:use", "Use voice briefing"),
    ("insights:read", "Read insights & evidence"),
    ("insights:filter_all", "Filter across all teams"),
    ("team:read_all", "View all teams & roles"),
    ("team:read_own", "View own team"),
    ("team:manage", "Add engineers"),
    ("calls:read_all", "View all call records"),
    ("calls:read_own", "View own call records"),
    ("calls:initiate", "Initiate check-in calls"),
    ("commitments:verify", "Verify commitments"),
    ("executive:view", "Executive org overview"),
    ("roles:manage", "Create & manage roles"),
    ("accounts:manage", "Create & manage user accounts"),
    ("connectors:read", "View configured integrations"),
    ("connectors:manage", "Configure & test integrations"),
    (
        "connectors:dispatch",
        "Dispatch events through integrations",
    ),
    (
        "connectors:approve",
        "Approve sensitive integration dispatches",
    ),
    ("skills:run", "Run AI intelligence skills"),
    ("audit:read", "View role-coverage audit"),
];

#[allow(clippy::type_complexity)]
pub const DEFAULT_ROLES: &[(&str, &str, &str, i64, &[&str], &str, &[&str], &str, &[&str])] = &[
    (
        "c_level",
        "C-Level",
        "executive",
        100,
        &["vp"],
        "all",
        &["*"],
        "#c8ff3e",
        &[
            "roles:manage",
            "accounts:manage",
            "connectors:manage",
            "connectors:approve",
            "audit:read",
        ],
    ),
    (
        "vp",
        "VP",
        "executive",
        90,
        &["director"],
        "all",
        &["*"],
        "#ffd83d",
        &[
            "executive:view",
            "connectors:manage",
            "connectors:approve",
            "audit:read",
        ],
    ),
    (
        "director",
        "Director",
        "executive",
        80,
        &["manager"],
        "all",
        &["*"],
        "#ff9b92",
        &[
            "executive:view",
            "team:manage",
            "connectors:manage",
            "connectors:approve",
        ],
    ),
    (
        "manager",
        "Manager",
        "leadership",
        60,
        &["team_lead"],
        "all",
        &["manager", "team_lead", "team"],
        "#b8beff",
        &[
            "insights:filter_all",
            "team:read_all",
            "calls:read_all",
            "calls:initiate",
            "commitments:verify",
            "connectors:read",
            "connectors:manage",
            "connectors:dispatch",
            "skills:run",
        ],
    ),
    (
        "team_lead",
        "Team Lead",
        "leadership",
        40,
        &["team"],
        "team",
        &["team_lead", "team"],
        "#9ce8ff",
        &[
            "team:read_own",
            "calls:read_own",
            "calls:initiate",
            "commitments:verify",
            "connectors:read",
            "connectors:dispatch",
            "skills:run",
        ],
    ),
    (
        "team",
        "Team",
        "contributor",
        20,
        &[],
        "self",
        &["team"],
        "#24d18e",
        &[
            "dashboard:view",
            "brief:read",
            "voice:use",
            "insights:read",
            "calls:read_own",
        ],
    ),
];

pub const DEFAULT_ROLE_RULES: &[(&str, &[&str], i64)] = &[
    (
        "c_level",
        &["chief", "ceo", "cto", "coo", "cpo", "c-level", "founder"],
        10,
    ),
    ("vp", &["vp", "vice president", "svp", "evp"], 20),
    ("director", &["director", "head of"], 30),
    ("manager", &["manager"], 40),
    ("team_lead", &["tech lead", "team lead", "lead"], 50),
];

#[allow(clippy::type_complexity)]
pub const DEFAULT_DEMO_ACCOUNTS: &[(&str, &str, &str, &str, &str, &str, &str)] = &[
    (
        "org-exec-01",
        "Meenakshi Rao",
        "cto@technova.example",
        "Chief Technology Officer",
        "Executive Leadership",
        "c_level",
        "exec-cto",
    ),
    (
        "org-exec-02",
        "Siddharth Malhotra",
        "vp.eng@technova.example",
        "VP of Engineering",
        "Executive Leadership",
        "vp",
        "exec-vp",
    ),
    (
        "org-exec-03",
        "Kavita Desai",
        "director.platform@technova.example",
        "Director of Platform Engineering",
        "Executive Leadership",
        "director",
        "exec-dir",
    ),
    (
        "org-mgr-01",
        "Vikramaditya Bose",
        "em.platform@technova.example",
        "Engineering Manager",
        "Engineering Management",
        "manager",
        "mgr-eng",
    ),
    (
        "org-lead-01",
        "Rahul Sharma",
        "rahul.sharma@technova.example",
        "Tech Lead · Backend Development",
        "Backend Development",
        "team_lead",
        "lead-be",
    ),
    (
        "org-team-01",
        "Divya Rao",
        "divya.rao@technova.example",
        "Frontend Developer · Frontend Development",
        "Frontend Development",
        "team",
        "team-fe",
    ),
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PermissionDef {
    pub key: String,
    pub label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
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

    pub fn to_user_json(&self) -> serde_json::Value {
        serde_json::json!({
            "accountId": self.account_id,
            "email": self.email,
            "name": self.name,
            "title": self.title,
            "team": self.team,
            "roleId": self.role.id,
            "roleLabel": self.role.label,
            "roleGroup": self.role.group,
            "roleTone": self.role.tone,
            "scope": self.role.scope,
            "permissions": self.role.effective_permissions,
            "visibleRoleIds": self.role.effective_visible_role_ids,
        })
    }
}

#[async_trait]
impl FromRequestParts<AppState> for AuthUser {
    type Rejection = AppError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let raw_token = sessions::extract_cookie(&parts.headers, sessions::SESSION_COOKIE)
            .or_else(|| sessions::extract_bearer_token(&parts.headers))
            .ok_or_else(|| AppError::Unauthorized("Authentication required".into()))?;

        let token_hash = sessions::hash_token(&raw_token);
        let row = sqlx::query(
            "SELECT s.id AS session_id, a.id AS account_id, a.email, a.name, a.title, a.team, a.role_id, a.active
             FROM sessions s
             JOIN auth_accounts a ON a.id = s.account_id
             WHERE s.token_hash = ? AND s.revoked_at IS NULL AND s.expires_at > datetime('now')",
        )
        .bind(&token_hash)
        .fetch_optional(&state.pool)
        .await?
        .ok_or_else(|| AppError::Unauthorized("Session expired or revoked".into()))?;

        let active: i64 = row.get("active");
        if active == 0 {
            return Err(AppError::Unauthorized("Account is deactivated".into()));
        }

        let session_id: String = row.get("session_id");
        let role_id: String = row.get("role_id");
        let role = resolve_role(&state.pool, &role_id)
            .await?
            .ok_or_else(|| AppError::Unauthorized("Role no longer exists".into()))?;

        let _ = sqlx::query("UPDATE sessions SET last_seen_at = datetime('now') WHERE id = ?")
            .bind(&session_id)
            .execute(&state.pool)
            .await;

        Ok(AuthUser {
            session_id,
            account_id: row.get("account_id"),
            email: row.get("email"),
            name: row.get("name"),
            title: row.get("title"),
            team: row.get("team"),
            role,
        })
    }
}

pub async fn seed_rbac_defaults(pool: &SqlitePool, is_production: bool) -> AppResult<()> {
    for (key, label) in DEFAULT_PERMISSIONS {
        sqlx::query("INSERT OR IGNORE INTO permissions (key, label) VALUES (?, ?)")
            .bind(key)
            .bind(label)
            .execute(pool)
            .await?;
    }

    for (id, label, grp, tier, inherits, scope, vis, tone, perms) in DEFAULT_ROLES {
        sqlx::query(
            "INSERT OR IGNORE INTO roles
             (id, label, role_group, tier, inherits, scope, visible_role_ids, tone, permissions)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(id)
        .bind(label)
        .bind(grp)
        .bind(tier)
        .bind(serde_json::to_string(inherits).unwrap_or_else(|_| "[]".into()))
        .bind(scope)
        .bind(serde_json::to_string(vis).unwrap_or_else(|_| "[]".into()))
        .bind(tone)
        .bind(serde_json::to_string(perms).unwrap_or_else(|_| "[]".into()))
        .execute(pool)
        .await?;
    }

    let (rules_count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM role_rules")
        .fetch_one(pool)
        .await?;
    if rules_count == 0 {
        for (role_id, terms, prio) in DEFAULT_ROLE_RULES {
            sqlx::query("INSERT INTO role_rules (role_id, match_terms, priority) VALUES (?, ?, ?)")
                .bind(role_id)
                .bind(serde_json::to_string(terms).unwrap_or_else(|_| "[]".into()))
                .bind(prio)
                .execute(pool)
                .await?;
        }
    }

    // Never seed published demo accounts in production mode.
    if !is_production {
        for (id, name, email, title, team, role_id, raw_passcode) in DEFAULT_DEMO_ACCOUNTS {
            let exists: Option<(i64,)> =
                sqlx::query_as("SELECT 1 FROM auth_accounts WHERE email = ?")
                    .bind(email.to_lowercase())
                    .fetch_optional(pool)
                    .await?;
            if exists.is_none() {
                let hash = password::hash_passcode(raw_passcode)
                    .map_err(|e| AppError::Internal(format!("password hash failed: {e}")))?;
                sqlx::query(
                    "INSERT INTO auth_accounts (id, name, email, title, team, role_id, passcode_hash, active, source)
                     VALUES (?, ?, ?, ?, ?, ?, ?, 1, 'policy_directory')",
                )
                .bind(id)
                .bind(name)
                .bind(email.to_lowercase())
                .bind(title)
                .bind(team)
                .bind(role_id)
                .bind(hash)
                .execute(pool)
                .await?;
            }
        }
    }
    Ok(())
}

#[derive(Debug, Clone)]
struct RawRole {
    id: String,
    label: String,
    group: String,
    tier: i64,
    inherits: Vec<String>,
    scope: String,
    visible_role_ids: Vec<String>,
    tone: String,
    permissions: Vec<String>,
}

async fn load_raw_roles(pool: &SqlitePool) -> AppResult<HashMap<String, RawRole>> {
    let rows = sqlx::query("SELECT * FROM roles ORDER BY tier DESC, label ASC")
        .fetch_all(pool)
        .await?;
    let mut map = HashMap::new();
    for r in rows {
        let id: String = r.get("id");
        let inherits_s: String = r.get("inherits");
        let vis_s: String = r.get("visible_role_ids");
        let perms_s: String = r.get("permissions");
        map.insert(
            id.clone(),
            RawRole {
                id,
                label: r.get("label"),
                group: r.get("role_group"),
                tier: r.get("tier"),
                inherits: serde_json::from_str(&inherits_s).unwrap_or_default(),
                scope: r.get("scope"),
                visible_role_ids: serde_json::from_str(&vis_s).unwrap_or_default(),
                tone: r.get("tone"),
                permissions: serde_json::from_str(&perms_s).unwrap_or_default(),
            },
        );
    }
    Ok(map)
}

fn resolve_from_map(roles: &HashMap<String, RawRole>, role_id: &str) -> Option<ResolvedRole> {
    let base = roles.get(role_id)?;
    let mut perms = HashSet::new();
    let mut vis = HashSet::new();
    let mut visited = HashSet::new();

    fn walk(
        rid: &str,
        roles: &HashMap<String, RawRole>,
        perms: &mut HashSet<String>,
        vis: &mut HashSet<String>,
        visited: &mut HashSet<String>,
    ) {
        if !visited.insert(rid.to_string()) {
            return;
        }
        if let Some(r) = roles.get(rid) {
            for p in &r.permissions {
                perms.insert(p.clone());
            }
            for v in &r.visible_role_ids {
                vis.insert(v.clone());
            }
            for parent in &r.inherits {
                walk(parent, roles, perms, vis, visited);
            }
        }
    }

    walk(role_id, roles, &mut perms, &mut vis, &mut visited);

    let mut effective_permissions: Vec<String> = perms.into_iter().collect();
    effective_permissions.sort();

    let effective_visible_role_ids = if vis.contains("*") {
        vec!["*".to_string()]
    } else {
        let mut v: Vec<String> = vis.into_iter().collect();
        v.sort();
        v
    };

    Some(ResolvedRole {
        id: base.id.clone(),
        label: base.label.clone(),
        group: base.group.clone(),
        tier: base.tier,
        inherits: base.inherits.clone(),
        scope: base.scope.clone(),
        visible_role_ids: base.visible_role_ids.clone(),
        tone: base.tone.clone(),
        permissions: base.permissions.clone(),
        effective_permissions,
        effective_visible_role_ids,
    })
}

pub async fn resolve_role(pool: &SqlitePool, role_id: &str) -> AppResult<Option<ResolvedRole>> {
    let map = load_raw_roles(pool).await?;
    Ok(resolve_from_map(&map, role_id))
}

pub async fn resolve_all_roles(pool: &SqlitePool) -> AppResult<Vec<ResolvedRole>> {
    let map = load_raw_roles(pool).await?;
    let mut out: Vec<ResolvedRole> = map
        .keys()
        .filter_map(|k| resolve_from_map(&map, k))
        .collect();
    out.sort_by(|a, b| b.tier.cmp(&a.tier).then_with(|| a.label.cmp(&b.label)));
    Ok(out)
}

pub async fn list_permissions(pool: &SqlitePool) -> AppResult<Vec<PermissionDef>> {
    let rows = sqlx::query("SELECT key, label FROM permissions ORDER BY key")
        .fetch_all(pool)
        .await?;
    Ok(rows
        .into_iter()
        .map(|r| PermissionDef {
            key: r.get("key"),
            label: r.get("label"),
        })
        .collect())
}

pub fn parse_team(role_text: Option<&str>) -> String {
    let Some(text) = role_text else {
        return String::new();
    };
    let parts: Vec<&str> = text
        .split('·')
        .map(|p| p.trim())
        .filter(|p| !p.is_empty())
        .collect();
    if parts.len() > 1 {
        parts[parts.len() - 1].to_string()
    } else {
        String::new()
    }
}

#[derive(Debug, Clone, Serialize)]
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
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HiddenRoleSummary {
    pub role_id: String,
    pub role_label: String,
    pub role_group: String,
    pub count: usize,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize)]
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

fn evaluate_visibility(actor: &AuthUser, target: &DirectoryUser) -> (bool, Option<String>) {
    let role = &actor.role;
    let sees_all_roles = role.effective_visible_role_ids.iter().any(|r| r == "*");
    if !sees_all_roles
        && !role
            .effective_visible_role_ids
            .iter()
            .any(|r| r == &target.role_id)
    {
        return (
            false,
            Some(format!(
                "Not permitted for role \"{}\" — requires visibility of \"{}\"",
                role.label, target.role_label
            )),
        );
    }

    match role.scope.as_str() {
        "all" => (true, None),
        "team" => {
            if !target.team.is_empty()
                && !actor.team.is_empty()
                && target.team.eq_ignore_ascii_case(&actor.team)
            {
                return (true, None);
            }
            if target.name.eq_ignore_ascii_case(&actor.name) {
                return (true, None);
            }
            (
                false,
                Some(format!(
                    "Not permitted for scope \"team\" ({}) — record belongs to \"{}\"",
                    if actor.team.is_empty() {
                        "unassigned"
                    } else {
                        &actor.team
                    },
                    if target.team.is_empty() {
                        "other team"
                    } else {
                        &target.team
                    }
                )),
            )
        }
        _ => {
            if target.name.eq_ignore_ascii_case(&actor.name) {
                (true, None)
            } else {
                (
                    false,
                    Some(format!(
                        "Not permitted for scope \"self\" — \"{}\" can only view their own record",
                        role.label
                    )),
                )
            }
        }
    }
}

pub async fn build_directory(pool: &SqlitePool, actor: &AuthUser) -> AppResult<DirectoryResult> {
    let roles_map = load_raw_roles(pool).await?;
    let rules_rows =
        sqlx::query("SELECT role_id, match_terms FROM role_rules ORDER BY priority ASC, id ASC")
            .fetch_all(pool)
            .await?;
    let rules: Vec<(String, Vec<String>)> = rules_rows
        .into_iter()
        .map(|r| {
            let rid: String = r.get("role_id");
            let terms_s: String = r.get("match_terms");
            let terms: Vec<String> = serde_json::from_str(&terms_s).unwrap_or_default();
            (rid, terms)
        })
        .collect();

    let classify = |role_text: Option<&str>| -> RawRole {
        let hay = role_text.unwrap_or("").to_lowercase();
        for (rid, terms) in &rules {
            if terms.iter().any(|t| hay.contains(&t.to_lowercase())) {
                if let Some(r) = roles_map.get(rid) {
                    return r.clone();
                }
            }
        }
        roles_map.get("team").cloned().unwrap_or_else(|| {
            roles_map
                .values()
                .next()
                .cloned()
                .expect("at least one role")
        })
    };

    let mut merged: HashMap<String, DirectoryUser> = HashMap::new();

    let emp_rows = sqlx::query("SELECT * FROM employees ORDER BY id")
        .fetch_all(pool)
        .await?;
    for row in emp_rows {
        let id: i64 = row.get("id");
        let name: String = row.get("name");
        let role_opt: Option<String> = row.get("role");
        let phone: String = row.get("phone");
        let consent: i64 = row.get("consent");
        let cw_start: String = row.get("calling_window_start");
        let cw_end: String = row.get("calling_window_end");
        let matched = classify(role_opt.as_deref());
        let key = name.trim().to_lowercase();
        merged.insert(
            key,
            DirectoryUser {
                id: format!("emp-{id}"),
                name,
                title: role_opt.clone().unwrap_or_else(|| matched.label.clone()),
                team: parse_team(role_opt.as_deref()),
                role_id: matched.id,
                role_label: matched.label,
                role_group: matched.group,
                role_tier: matched.tier,
                role_tone: matched.tone,
                source: "backend_api".into(),
                email: None,
                phone: Some(phone),
                consent: Some(consent != 0),
                calling_window: Some(format!("{cw_start}–{cw_end}")),
                backend_employee_id: Some(id),
            },
        );
    }

    let acc_rows = sqlx::query(
        "SELECT id, name, email, title, team, role_id FROM auth_accounts WHERE active = 1 ORDER BY id",
    )
    .fetch_all(pool)
    .await?;
    for acc in acc_rows {
        let aid: String = acc.get("id");
        let name: String = acc.get("name");
        let email: String = acc.get("email");
        let title: String = acc.get("title");
        let team: String = acc.get("team");
        let rid: String = acc.get("role_id");
        let r = roles_map
            .get(&rid)
            .cloned()
            .unwrap_or_else(|| classify(Some(&title)));
        let key = name.trim().to_lowercase();
        if let Some(existing) = merged.get_mut(&key) {
            let take_acc_role = r.tier >= existing.role_tier;
            existing.email = Some(email);
            existing.source = "both".into();
            if take_acc_role {
                existing.role_id = r.id;
                existing.role_label = r.label;
                existing.role_group = r.group;
                existing.role_tone = r.tone;
            }
            existing.role_tier = existing.role_tier.max(r.tier);
            if existing.team.is_empty() {
                existing.team = team;
            }
        } else {
            merged.insert(
                key,
                DirectoryUser {
                    id: aid,
                    name,
                    title,
                    team,
                    role_id: r.id,
                    role_label: r.label,
                    role_group: r.group,
                    role_tier: r.tier,
                    role_tone: r.tone,
                    source: "policy_directory".into(),
                    email: Some(email),
                    phone: None,
                    consent: None,
                    calling_window: None,
                    backend_employee_id: None,
                },
            );
        }
    }

    let mut all_users: Vec<DirectoryUser> = merged.into_values().collect();
    all_users.sort_by(|a, b| {
        b.role_tier
            .cmp(&a.role_tier)
            .then_with(|| a.name.cmp(&b.name))
    });

    let mut visible = Vec::new();
    let mut totals_by_role: HashMap<String, usize> = HashMap::new();
    let mut visible_by_role: HashMap<String, usize> = HashMap::new();
    let mut hidden_by_role: HashMap<String, (usize, HashSet<String>)> = HashMap::new();

    for u in &all_users {
        *totals_by_role.entry(u.role_id.clone()).or_insert(0) += 1;
        let (allowed, reason) = evaluate_visibility(actor, u);
        if allowed {
            visible.push(u.clone());
            *visible_by_role.entry(u.role_id.clone()).or_insert(0) += 1;
        } else {
            let entry = hidden_by_role.entry(u.role_id.clone()).or_default();
            entry.0 += 1;
            if let Some(rsn) = reason {
                entry.1.insert(rsn);
            }
        }
    }

    let mut hidden_roles: Vec<HiddenRoleSummary> = hidden_by_role
        .into_iter()
        .filter_map(|(rid, (count, reasons))| {
            let r = roles_map.get(&rid)?;
            let mut rsn_vec: Vec<String> = reasons.into_iter().collect();
            rsn_vec.sort();
            Some(HiddenRoleSummary {
                role_id: r.id.clone(),
                role_label: r.label.clone(),
                role_group: r.group.clone(),
                count,
                reason: rsn_vec.join(" · "),
            })
        })
        .collect();
    hidden_roles.sort_by(|a, b| {
        let ta = roles_map.get(&a.role_id).map(|r| r.tier).unwrap_or(0);
        let tb = roles_map.get(&b.role_id).map(|r| r.tier).unwrap_or(0);
        tb.cmp(&ta)
    });

    let sees_all_roles = actor
        .role
        .effective_visible_role_ids
        .iter()
        .any(|r| r == "*");
    let mut sorted_roles: Vec<&RawRole> = roles_map.values().collect();
    sorted_roles.sort_by(|a, b| b.tier.cmp(&a.tier).then_with(|| a.label.cmp(&b.label)));

    let role_coverage = sorted_roles
        .into_iter()
        .map(|r| {
            let total_c = *totals_by_role.get(&r.id).unwrap_or(&0);
            let vis_c = *visible_by_role.get(&r.id).unwrap_or(&0);
            let role_allowed = sees_all_roles
                || actor
                    .role
                    .effective_visible_role_ids
                    .iter()
                    .any(|id| id == &r.id);
            let reason = if !role_allowed {
                Some(format!("Not permitted for role \"{}\"", actor.role.label))
            } else if total_c > 0 && vis_c == 0 {
                let scope_target = if actor.team.is_empty() {
                    &actor.name
                } else {
                    &actor.team
                };
                Some(format!(
                    "Not permitted for scope \"{}\" ({})",
                    actor.role.scope, scope_target
                ))
            } else if total_c == 0 {
                Some("No user records assigned to this role yet".into())
            } else {
                None
            };
            RoleCoverageRow {
                role_id: r.id.clone(),
                role_label: r.label.clone(),
                role_group: r.group.clone(),
                role_tier: r.tier,
                role_tone: r.tone.clone(),
                total_count: total_c,
                visible_count: vis_c,
                hidden_count: total_c.saturating_sub(vis_c),
                visible: role_allowed && (total_c == 0 || vis_c > 0),
                reason,
            }
        })
        .collect();

    let allowed_names = visible.iter().map(|u| u.name.to_lowercase()).collect();
    let allowed_backend_ids = visible
        .iter()
        .filter_map(|u| u.backend_employee_id)
        .collect();
    let total_users_in_source = all_users.len();
    let hidden_users_count = total_users_in_source.saturating_sub(visible.len());

    Ok(DirectoryResult {
        total_users_in_source,
        visible_users: visible,
        hidden_users_count,
        hidden_roles,
        role_coverage,
        allowed_names,
        allowed_backend_ids,
    })
}
