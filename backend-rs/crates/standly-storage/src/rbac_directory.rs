use sqlx::{Row, SqlitePool};
use standly_domain::{
    AppError, AppResult, AuthUser, DirectoryResult, DirectoryUser, HiddenRoleSummary,
    RoleCoverageRow,
};
use std::collections::{HashMap, HashSet};

use crate::{
    map_sqlx_err,
    rbac::{load_raw_roles, RawRole},
};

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

async fn load_role_rules(pool: &SqlitePool) -> AppResult<Vec<(String, Vec<String>)>> {
    let rules_rows =
        sqlx::query("SELECT role_id, match_terms FROM role_rules ORDER BY priority ASC, id ASC")
            .fetch_all(pool)
            .await
            .map_err(map_sqlx_err)?;
    Ok(rules_rows
        .into_iter()
        .map(|r| {
            let rid: String = r.get("role_id");
            let terms_s: String = r.get("match_terms");
            let terms: Vec<String> = serde_json::from_str(&terms_s).unwrap_or_default();
            (rid, terms)
        })
        .collect())
}

fn classify_role(
    roles_map: &HashMap<String, RawRole>,
    rules: &[(String, Vec<String>)],
    role_text: Option<&str>,
) -> RawRole {
    let hay = role_text.unwrap_or("").to_lowercase();
    for (rid, terms) in rules {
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

pub async fn require_role_update_in_scope(
    pool: &SqlitePool,
    actor: &AuthUser,
    role_text: Option<&str>,
    employee_name: &str,
) -> AppResult<()> {
    let roles_map = load_raw_roles(pool).await?;
    let rules = load_role_rules(pool).await?;
    let matched = classify_role(&roles_map, &rules, role_text);
    let target = DirectoryUser {
        id: String::new(),
        name: employee_name.to_string(),
        title: role_text
            .map(ToString::to_string)
            .unwrap_or_else(|| matched.label.clone()),
        team: parse_team(role_text),
        role_id: matched.id,
        role_label: matched.label,
        role_group: matched.group,
        role_tier: matched.tier,
        role_tone: matched.tone,
        source: "backend_api".into(),
        email: None,
        phone: None,
        consent: None,
        calling_window: None,
        backend_employee_id: None,
    };
    let (allowed, reason) = evaluate_visibility(actor, &target);
    if !allowed {
        return Err(AppError::Forbidden(reason.unwrap_or_else(|| {
            "Forbidden: target role is outside your RBAC scope".into()
        })));
    }
    Ok(())
}

pub async fn build_directory(pool: &SqlitePool, actor: &AuthUser) -> AppResult<DirectoryResult> {
    let roles_map = load_raw_roles(pool).await?;
    let rules = load_role_rules(pool).await?;

    let classify =
        |role_text: Option<&str>| -> RawRole { classify_role(&roles_map, &rules, role_text) };

    let mut merged: HashMap<String, DirectoryUser> = HashMap::new();
    let emp_rows = sqlx::query("SELECT * FROM employees ORDER BY id")
        .fetch_all(pool)
        .await
        .map_err(map_sqlx_err)?;
    for row in emp_rows {
        let id: i64 = row.get("id");
        let name: String = row.get("name");
        let role_opt: Option<String> = row.get("role");
        let phone: String = row.get("phone");
        let consent: i64 = row.get("consent");
        let cw_start: String = row.get("calling_window_start");
        let cw_end: String = row.get("calling_window_end");
        let matched = classify(role_opt.as_deref());
        merged.insert(
            name.trim().to_lowercase(),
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
    .await
    .map_err(map_sqlx_err)?;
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
