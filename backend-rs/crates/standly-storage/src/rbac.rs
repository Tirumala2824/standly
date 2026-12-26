use sqlx::{Row, SqlitePool};
use standly_domain::{
    AppError, AppResult, AuthUser, CreateRoleRequest, PermissionDef, ResolvedRole,
};
use std::collections::{BTreeSet, HashMap, HashSet};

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

fn scope_rank(scope: &str) -> Option<u8> {
    match scope {
        "self" => Some(0),
        "team" => Some(1),
        "all" => Some(2),
        _ => None,
    }
}

fn has_inheritance_cycle(graph: &HashMap<&str, Vec<&str>>, start_role_id: &str) -> bool {
    fn dfs<'a>(
        node: &'a str,
        graph: &HashMap<&'a str, Vec<&'a str>>,
        visiting: &mut HashSet<&'a str>,
        visited: &mut HashSet<&'a str>,
    ) -> bool {
        if visiting.contains(node) {
            return true;
        }
        if visited.contains(node) {
            return false;
        }
        visiting.insert(node);
        if let Some(parents) = graph.get(node) {
            for parent in parents {
                if dfs(parent, graph, visiting, visited) {
                    return true;
                }
            }
        }
        visiting.remove(node);
        visited.insert(node);
        false
    }

    let mut visiting = HashSet::new();
    let mut visited = HashSet::new();
    dfs(start_role_id, graph, &mut visiting, &mut visited)
}

#[allow(clippy::too_many_arguments)]
pub async fn validate_role_creation(
    pool: &SqlitePool,
    actor: &AuthUser,
    role_id: &str,
    tier: i64,
    scope: &str,
    inherits: &[String],
    visible_role_ids: &[String],
    permissions: &[String],
) -> AppResult<()> {
    let requested_scope_rank = scope_rank(scope)
        .ok_or_else(|| AppError::Unprocessable("scope must be all, team, or self".into()))?;
    let actor_scope_rank = scope_rank(&actor.role.scope).unwrap_or(0);
    if requested_scope_rank > actor_scope_rank {
        return Err(AppError::Forbidden(format!(
            "Cannot create role with scope \"{scope}\" broader than caller scope \"{}\"",
            actor.role.scope
        )));
    }

    if tier > actor.role.tier {
        return Err(AppError::Forbidden(format!(
            "Cannot create role with tier {tier} exceeding caller tier {}",
            actor.role.tier
        )));
    }

    let perm_rows = sqlx::query("SELECT key FROM permissions")
        .fetch_all(pool)
        .await
        .map_err(map_sqlx_err)?;
    let known_permissions: HashSet<String> = perm_rows
        .into_iter()
        .map(|r| r.get::<String, _>("key"))
        .collect();
    let unknown_permissions: Vec<String> = permissions
        .iter()
        .filter(|p| !known_permissions.contains(p.as_str()))
        .cloned()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    if !unknown_permissions.is_empty() {
        return Err(AppError::BadRequest(format!(
            "Unknown permission(s): {}",
            unknown_permissions.join(", ")
        )));
    }

    let actor_perms: HashSet<&str> = actor
        .role
        .effective_permissions
        .iter()
        .map(String::as_str)
        .collect();
    let disallowed_permissions: Vec<String> = permissions
        .iter()
        .filter(|p| !actor_perms.contains(p.as_str()))
        .cloned()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    if !disallowed_permissions.is_empty() {
        return Err(AppError::Forbidden(format!(
            "Cannot grant permission(s) outside caller's effective permissions: {}",
            disallowed_permissions.join(", ")
        )));
    }

    let existing_roles = load_raw_roles(pool).await?;

    if inherits.iter().any(|rid| rid == role_id) {
        return Err(AppError::BadRequest(format!(
            "Role \"{role_id}\" cannot inherit from itself"
        )));
    }

    let unknown_inherits: Vec<String> = inherits
        .iter()
        .filter(|rid| !existing_roles.contains_key(rid.as_str()))
        .cloned()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    if !unknown_inherits.is_empty() {
        return Err(AppError::BadRequest(format!(
            "Unknown inherited role(s): {}",
            unknown_inherits.join(", ")
        )));
    }

    let mut graph: HashMap<&str, Vec<&str>> = existing_roles
        .iter()
        .map(|(rid, role)| {
            (
                rid.as_str(),
                role.inherits.iter().map(String::as_str).collect(),
            )
        })
        .collect();
    graph.insert(role_id, inherits.iter().map(String::as_str).collect());
    if has_inheritance_cycle(&graph, role_id) {
        return Err(AppError::BadRequest(format!(
            "Inheritance cycle detected for role \"{role_id}\""
        )));
    }

    let actor_has_wildcard = actor
        .role
        .effective_visible_role_ids
        .iter()
        .any(|v| v == "*");
    let actor_visible: HashSet<&str> = actor
        .role
        .effective_visible_role_ids
        .iter()
        .map(String::as_str)
        .collect();

    for parent_id in inherits {
        let Some(parent) = resolve_from_map(&existing_roles, parent_id) else {
            return Err(AppError::BadRequest(format!(
                "Unknown inherited role(s): {parent_id}"
            )));
        };
        if parent.tier > actor.role.tier {
            return Err(AppError::Forbidden(format!(
                "Cannot inherit from role \"{parent_id}\" with tier {} exceeding caller tier {}",
                parent.tier, actor.role.tier
            )));
        }
        let extra_perms: Vec<String> = parent
            .effective_permissions
            .iter()
            .filter(|p| !actor_perms.contains(p.as_str()))
            .cloned()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        if !extra_perms.is_empty() {
            return Err(AppError::Forbidden(format!(
                "Cannot inherit from role \"{parent_id}\" because it grants permission(s) outside caller's effective permissions: {}",
                extra_perms.join(", ")
            )));
        }
        if !actor_has_wildcard {
            let extra_vis: Vec<String> = parent
                .effective_visible_role_ids
                .iter()
                .filter(|v| *v == "*" || !actor_visible.contains(v.as_str()))
                .cloned()
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect();
            if !extra_vis.is_empty() {
                return Err(AppError::Forbidden(format!(
                    "Cannot inherit from role \"{parent_id}\" because it grants visibility outside caller's visible roles: {}",
                    extra_vis.join(", ")
                )));
            }
        }
    }

    let unknown_visible: Vec<String> = visible_role_ids
        .iter()
        .filter(|rid| {
            rid.as_str() != "*"
                && rid.as_str() != role_id
                && !existing_roles.contains_key(rid.as_str())
        })
        .cloned()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    if !unknown_visible.is_empty() {
        return Err(AppError::BadRequest(format!(
            "Unknown visible role(s): {}",
            unknown_visible.join(", ")
        )));
    }

    if !actor_has_wildcard {
        let disallowed_visible: Vec<String> = visible_role_ids
            .iter()
            .filter(|rid| {
                rid.as_str() == "*"
                    || (rid.as_str() != role_id && !actor_visible.contains(rid.as_str()))
            })
            .cloned()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        if !disallowed_visible.is_empty() {
            return Err(AppError::Forbidden(format!(
                "Cannot grant visibility to role(s) outside caller's visible roles: {}",
                disallowed_visible.join(", ")
            )));
        }
    }

    Ok(())
}

pub async fn validate_role_deletion(
    pool: &SqlitePool,
    actor: &AuthUser,
    role_id: &str,
) -> AppResult<()> {
    let roles = load_raw_roles(pool).await?;
    let target = roles
        .get(role_id)
        .ok_or_else(|| AppError::NotFound(format!("Role \"{role_id}\" not found")))?;

    if target.tier > actor.role.tier {
        return Err(AppError::Forbidden(format!(
            "Cannot delete role \"{role_id}\" with tier {} exceeding caller tier {}",
            target.tier, actor.role.tier
        )));
    }

    if DEFAULT_ROLES.iter().any(|(id, ..)| *id == role_id) {
        return Err(AppError::Conflict(format!(
            "Cannot delete built-in role \"{role_id}\""
        )));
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

    let inheriting: Vec<String> = roles
        .iter()
        .filter(|(rid, role)| rid.as_str() != role_id && role.inherits.iter().any(|p| p == role_id))
        .map(|(rid, _)| rid.clone())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    if !inheriting.is_empty() {
        return Err(AppError::Conflict(format!(
            "Cannot delete role \"{role_id}\" while inherited by: {}",
            inheriting.join(", ")
        )));
    }

    let visible_refs: Vec<String> = roles
        .iter()
        .filter(|(rid, role)| {
            rid.as_str() != role_id && role.visible_role_ids.iter().any(|v| v == role_id)
        })
        .map(|(rid, _)| rid.clone())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    if !visible_refs.is_empty() {
        return Err(AppError::Conflict(format!(
            "Cannot delete role \"{role_id}\" while referenced in visibleRoleIds by: {}",
            visible_refs.join(", ")
        )));
    }

    let rule_in_use: Option<(i64,)> = sqlx::query_as("SELECT 1 FROM role_rules WHERE role_id = ?")
        .bind(role_id)
        .fetch_optional(pool)
        .await
        .map_err(map_sqlx_err)?;
    if rule_in_use.is_some() {
        return Err(AppError::Conflict(format!(
            "Cannot delete role \"{role_id}\" while classification rules still reference it"
        )));
    }

    Ok(())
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

    validate_role_creation(
        pool,
        actor,
        &role_id,
        body.tier,
        &body.scope,
        &body.inherits,
        &vis,
        &perms,
    )
    .await?;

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
    validate_role_deletion(pool, actor, role_id).await?;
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

    #[test]
    fn scope_rank_orders_self_team_all() {
        assert_eq!(scope_rank("self"), Some(0));
        assert_eq!(scope_rank("team"), Some(1));
        assert_eq!(scope_rank("all"), Some(2));
        assert_eq!(scope_rank("org"), None);
    }

    #[test]
    fn inheritance_cycle_detection_catches_direct_and_indirect_cycles() {
        let mut acyclic = HashMap::new();
        acyclic.insert("c_level", vec!["vp"]);
        acyclic.insert("vp", vec!["director"]);
        acyclic.insert("director", vec![]);
        assert!(!has_inheritance_cycle(&acyclic, "c_level"));

        let mut direct = HashMap::new();
        direct.insert("a", vec!["a"]);
        assert!(has_inheritance_cycle(&direct, "a"));

        let mut indirect = HashMap::new();
        indirect.insert("a", vec!["b"]);
        indirect.insert("b", vec!["c"]);
        indirect.insert("c", vec!["a"]);
        assert!(has_inheritance_cycle(&indirect, "a"));
    }
}
