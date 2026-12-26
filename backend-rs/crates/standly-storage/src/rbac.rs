use sqlx::{Row, SqlitePool};
use standly_domain::{
    AppError, AppResult, AuthUser, CreateRoleRequest, PermissionDef, ResolvedRole,
};
use std::collections::{HashMap, HashSet};

pub use crate::rbac_defaults::{
    DEFAULT_DEMO_ACCOUNTS, DEFAULT_PERMISSIONS, DEFAULT_ROLES, DEFAULT_ROLE_RULES,
};
pub use crate::rbac_directory::{build_directory, parse_team};
use crate::{db::audit_log, map_sqlx_err, password};

pub async fn seed_rbac_defaults(pool: &SqlitePool, is_production: bool) -> AppResult<()> {
    for (key, label) in DEFAULT_PERMISSIONS {
        sqlx::query("INSERT OR IGNORE INTO permissions (key, label) VALUES (?, ?)")
            .bind(key)
            .bind(label)
            .execute(pool)
            .await
            .map_err(map_sqlx_err)?;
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
        .await
        .map_err(map_sqlx_err)?;
    }

    let (rules_count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM role_rules")
        .fetch_one(pool)
        .await
        .map_err(map_sqlx_err)?;
    if rules_count == 0 {
        for (role_id, terms, prio) in DEFAULT_ROLE_RULES {
            sqlx::query("INSERT INTO role_rules (role_id, match_terms, priority) VALUES (?, ?, ?)")
                .bind(role_id)
                .bind(serde_json::to_string(terms).unwrap_or_else(|_| "[]".into()))
                .bind(prio)
                .execute(pool)
                .await
                .map_err(map_sqlx_err)?;
        }
    }

    if !is_production {
        for (id, name, email, title, team, role_id, raw_passcode) in DEFAULT_DEMO_ACCOUNTS {
            let exists: Option<(i64,)> =
                sqlx::query_as("SELECT 1 FROM auth_accounts WHERE email = ?")
                    .bind(email.to_lowercase())
                    .fetch_optional(pool)
                    .await
                    .map_err(map_sqlx_err)?;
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
                .await
                .map_err(map_sqlx_err)?;
            }
        }
    }
    Ok(())
}

#[derive(Debug, Clone)]
pub(crate) struct RawRole {
    pub(crate) id: String,
    pub(crate) label: String,
    pub(crate) group: String,
    pub(crate) tier: i64,
    pub(crate) inherits: Vec<String>,
    pub(crate) scope: String,
    pub(crate) visible_role_ids: Vec<String>,
    pub(crate) tone: String,
    pub(crate) permissions: Vec<String>,
}

pub(crate) async fn load_raw_roles(pool: &SqlitePool) -> AppResult<HashMap<String, RawRole>> {
    let rows = sqlx::query("SELECT * FROM roles ORDER BY tier DESC, label ASC")
        .fetch_all(pool)
        .await
        .map_err(map_sqlx_err)?;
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

fn scope_rank(scope: &str) -> Option<u8> {
    match scope {
        "self" => Some(1),
        "team" => Some(2),
        "all" => Some(3),
        _ => None,
    }
}

pub fn check_role_domination(actor: &AuthUser, target: &ResolvedRole) -> AppResult<()> {
    let is_top_tier_superadmin = actor.role.id == "c_level"
        && actor.role.tier >= 100
        && actor.has_permission("roles:manage")
        && actor.has_permission("accounts:manage");

    let tier_ok = if is_top_tier_superadmin {
        actor.role.tier >= target.tier
    } else {
        actor.role.tier > target.tier
    };
    if !tier_ok {
        return Err(AppError::Forbidden(format!(
            "Forbidden: role \"{}\" (tier {}) cannot manage role \"{}\" (tier {})",
            actor.role.label, actor.role.tier, target.label, target.tier
        )));
    }

    let actor_perms: HashSet<&str> = actor
        .role
        .effective_permissions
        .iter()
        .map(String::as_str)
        .collect();
    if let Some(missing_perm) = target
        .effective_permissions
        .iter()
        .find(|perm| !actor_perms.contains(perm.as_str()))
    {
        return Err(AppError::Forbidden(format!(
            "Forbidden: role \"{}\" cannot manage role \"{}\" without permission \"{}\"",
            actor.role.label, target.label, missing_perm
        )));
    }

    let scope_ok = match (scope_rank(&actor.role.scope), scope_rank(&target.scope)) {
        (Some(actor_rank), Some(target_rank)) => actor_rank >= target_rank,
        _ => false,
    };
    if !scope_ok {
        return Err(AppError::Forbidden(format!(
            "Forbidden: role \"{}\" (scope \"{}\") cannot manage role \"{}\" (scope \"{}\")",
            actor.role.label, actor.role.scope, target.label, target.scope
        )));
    }

    let actor_sees_all = actor
        .role
        .effective_visible_role_ids
        .iter()
        .any(|id| id == "*");
    if !actor_sees_all {
        let actor_visible: HashSet<&str> = actor
            .role
            .effective_visible_role_ids
            .iter()
            .map(String::as_str)
            .collect();
        if target
            .effective_visible_role_ids
            .iter()
            .any(|id| id == "*" || !actor_visible.contains(id.as_str()))
        {
            return Err(AppError::Forbidden(format!(
                "Forbidden: role \"{}\" cannot manage role \"{}\" with broader role visibility",
                actor.role.label, target.label
            )));
        }
    }

    Ok(())
}

pub async fn require_can_manage_role(
    pool: &SqlitePool,
    actor: &AuthUser,
    target_role_id: &str,
) -> AppResult<ResolvedRole> {
    let target = resolve_role(pool, target_role_id).await?.ok_or_else(|| {
        AppError::Unprocessable(format!("Role '{target_role_id}' does not exist"))
    })?;
    check_role_domination(actor, &target)?;
    Ok(target)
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
        .await
        .map_err(map_sqlx_err)?;
    Ok(rows
        .into_iter()
        .map(|r| PermissionDef {
            key: r.get("key"),
            label: r.get("label"),
        })
        .collect())
}

pub async fn create_role(
    pool: &SqlitePool,
    actor: &AuthUser,
    body: CreateRoleRequest,
) -> AppResult<(Option<ResolvedRole>, Vec<ResolvedRole>)> {
    actor.require_permission("roles:manage")?;
    let role_id: String = body
        .id
        .trim()
        .to_lowercase()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect::<String>()
        .trim_matches('_')
        .to_string();
    let label = body.label.trim();
    if role_id.is_empty() || label.is_empty() {
        return Err(AppError::BadRequest(
            "Role id and label are required".into(),
        ));
    }
    if !matches!(body.scope.as_str(), "all" | "team" | "self") {
        return Err(AppError::Unprocessable(
            "scope must be all, team, or self".into(),
        ));
    }
    let exists: Option<(i64,)> = sqlx::query_as("SELECT 1 FROM roles WHERE id = ?")
        .bind(&role_id)
        .fetch_optional(pool)
        .await
        .map_err(map_sqlx_err)?;
    if exists.is_some() {
        return Err(AppError::Conflict(format!(
            "Role \"{role_id}\" already exists"
        )));
    }

    let vis = if body.visible_role_ids.is_empty() {
        vec![role_id.clone()]
    } else {
        body.visible_role_ids
    };
    let perms = if body.permissions.is_empty() {
        vec!["dashboard:view".into(), "brief:read".into()]
    } else {
        body.permissions
    };

    sqlx::query(
        "INSERT INTO roles (id, label, role_group, tier, inherits, scope, visible_role_ids, tone, permissions)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&role_id)
    .bind(label)
    .bind(if body.group.trim().is_empty() { "custom" } else { body.group.trim() })
    .bind(body.tier)
    .bind(serde_json::to_string(&body.inherits).unwrap_or_else(|_| "[]".into()))
    .bind(&body.scope)
    .bind(serde_json::to_string(&vis).unwrap_or_else(|_| "[]".into()))
    .bind(if body.tone.trim().is_empty() { "#c8ff3e" } else { body.tone.trim() })
    .bind(serde_json::to_string(&perms).unwrap_or_else(|_| "[]".into()))
    .execute(pool)
    .await
    .map_err(map_sqlx_err)?;

    audit_log(
        pool,
        &actor.name,
        "role_created",
        "role",
        Some(&role_id),
        None,
    )
    .await;
    Ok((
        resolve_role(pool, &role_id).await?,
        resolve_all_roles(pool).await?,
    ))
}

pub async fn delete_role(
    pool: &SqlitePool,
    actor: &AuthUser,
    role_id: &str,
) -> AppResult<Vec<ResolvedRole>> {
    actor.require_permission("roles:manage")?;
    let exists: Option<(i64,)> = sqlx::query_as("SELECT 1 FROM roles WHERE id = ?")
        .bind(role_id)
        .fetch_optional(pool)
        .await
        .map_err(map_sqlx_err)?;
    if exists.is_none() {
        return Err(AppError::NotFound(format!("Role \"{role_id}\" not found")));
    }
    let in_use: Option<(i64,)> = sqlx::query_as("SELECT 1 FROM auth_accounts WHERE role_id = ?")
        .bind(role_id)
        .fetch_optional(pool)
        .await
        .map_err(map_sqlx_err)?;
    if in_use.is_some() {
        return Err(AppError::Conflict(format!(
            "Cannot delete role \"{role_id}\" while accounts still reference it"
        )));
    }
    sqlx::query("DELETE FROM roles WHERE id = ?")
        .bind(role_id)
        .execute(pool)
        .await
        .map_err(map_sqlx_err)?;
    audit_log(
        pool,
        &actor.name,
        "role_deleted",
        "role",
        Some(role_id),
        None,
    )
    .await;
    resolve_all_roles(pool).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_role(
        id: &str,
        tier: i64,
        scope: &str,
        effective_permissions: &[&str],
        effective_visible_role_ids: &[&str],
    ) -> ResolvedRole {
        ResolvedRole {
            id: id.into(),
            label: id.into(),
            group: "custom".into(),
            tier,
            inherits: vec![],
            scope: scope.into(),
            visible_role_ids: effective_visible_role_ids
                .iter()
                .map(|s| (*s).to_string())
                .collect(),
            tone: "#c8ff3e".into(),
            permissions: effective_permissions
                .iter()
                .map(|s| (*s).to_string())
                .collect(),
            effective_permissions: effective_permissions
                .iter()
                .map(|s| (*s).to_string())
                .collect(),
            effective_visible_role_ids: effective_visible_role_ids
                .iter()
                .map(|s| (*s).to_string())
                .collect(),
        }
    }

    fn make_user(role: ResolvedRole) -> AuthUser {
        AuthUser {
            session_id: "sess-1".into(),
            account_id: "acc-1".into(),
            email: "actor@example.com".into(),
            name: "Actor".into(),
            title: "Admin".into(),
            team: "Platform".into(),
            role,
        }
    }

    #[test]
    fn domination_allows_lower_tier_subset() {
        let actor = make_user(make_role(
            "acct_subadmin",
            50,
            "team",
            &["dashboard:view", "brief:read", "accounts:manage"],
            &["acct_subadmin", "team"],
        ));
        let target = make_role(
            "team",
            20,
            "self",
            &["dashboard:view", "brief:read"],
            &["team"],
        );
        assert!(check_role_domination(&actor, &target).is_ok());
    }

    #[test]
    fn domination_blocks_non_top_tier_peer_and_higher_tier() {
        let actor = make_user(make_role(
            "acct_subadmin",
            50,
            "all",
            &["dashboard:view", "accounts:manage"],
            &["*"],
        ));
        let peer = make_role("peer_admin", 50, "self", &["dashboard:view"], &["team"]);
        let higher = make_role("vp", 90, "all", &["dashboard:view"], &["*"]);
        assert!(matches!(
            check_role_domination(&actor, &peer),
            Err(AppError::Forbidden(_))
        ));
        assert!(matches!(
            check_role_domination(&actor, &higher),
            Err(AppError::Forbidden(_))
        ));
    }

    #[test]
    fn domination_allows_c_level_peer_and_lower_tier() {
        let c_level = make_role(
            "c_level",
            100,
            "all",
            &["dashboard:view", "accounts:manage", "roles:manage"],
            &["*"],
        );
        let actor = make_user(c_level.clone());
        assert!(check_role_domination(&actor, &c_level).is_ok());
    }

    #[test]
    fn domination_blocks_unowned_permissions_scope_and_visibility() {
        let actor = make_user(make_role(
            "acct_subadmin",
            50,
            "team",
            &["dashboard:view", "accounts:manage"],
            &["acct_subadmin", "team"],
        ));
        let extra_perm = make_role(
            "team_plus",
            20,
            "self",
            &["dashboard:view", "calls:initiate"],
            &["team"],
        );
        let broader_scope = make_role("org_viewer", 20, "all", &["dashboard:view"], &["team"]);
        let broader_vis = make_role("wide_vis", 20, "self", &["dashboard:view"], &["*"]);
        let unknown_scope = make_role("weird", 20, "global", &["dashboard:view"], &["team"]);

        assert!(matches!(
            check_role_domination(&actor, &extra_perm),
            Err(AppError::Forbidden(_))
        ));
        assert!(matches!(
            check_role_domination(&actor, &broader_scope),
            Err(AppError::Forbidden(_))
        ));
        assert!(matches!(
            check_role_domination(&actor, &broader_vis),
            Err(AppError::Forbidden(_))
        ));
        assert!(matches!(
            check_role_domination(&actor, &unknown_scope),
            Err(AppError::Forbidden(_))
        ));
    }
}
