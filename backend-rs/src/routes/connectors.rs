use axum::{
    extract::{Path, State},
    http::StatusCode,
    routing::{get, patch, post},
    Json, Router,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::Row;
use standly_domain::{
    AppError, ConnectorCatalogResponse, ConnectorDeletedResponse, ConnectorDispatchResponse,
    ConnectorSingleResponse, ConnectorTestResponse, ConnectorView, ConnectorsListResponse,
    CreateConnectorRequest, DispatchConnectorRequest, UpdateConnectorRequest,
};
use std::collections::HashMap;
use uuid::Uuid;

use crate::auth::rbac::{ApiAuthUser, AuthUser};
use crate::connectors::crypto::{
    decrypt_secrets_with_fallback, encrypt_secrets, mask_secrets, validate_secret_map,
    MASKED_SECRET,
};
use crate::db::audit_log;
use crate::error::AppResult;
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/connectors/catalog", get(catalog))
        .route(
            "/api/connectors",
            get(list_connectors).post(create_connector),
        )
        .route(
            "/api/connectors/:id",
            patch(update_connector).delete(delete_connector),
        )
        .route("/api/connectors/:id/test", post(test_connector))
        .route("/api/connectors/:id/dispatch", post(dispatch_connector))
        .route(
            "/api/connectors/:id/approvals",
            get(list_approvals).post(request_approval),
        )
        .route(
            "/api/connectors/:id/approvals/:approval_id/decide",
            post(decide_approval),
        )
}

#[derive(Debug, Serialize)]
struct ApprovalView {
    id: String,
    connector_id: String,
    event: String,
    payload: Value,
    requested_by: String,
    requested_by_account_id: String,
    team_id: String,
    state: String,
    decided_by: Option<String>,
    decided_at: Option<String>,
    decision_note: Option<String>,
    created_at: String,
}

fn is_workspace_connector_admin(user: &AuthUser) -> bool {
    user.role.group == "executive" || user.has_permission("connectors:approve")
}

fn can_access_connector(user: &AuthUser, view: &ConnectorView) -> bool {
    if !view.allowed_roles.is_empty()
        && !is_workspace_connector_admin(user)
        && !view.allowed_roles.iter().any(|r| r == &user.role.id)
    {
        return false;
    }

    if is_workspace_connector_admin(user) {
        return true;
    }

    // Non-executive roles (e.g., managers and team leads) are strictly scoped to their own team.
    !view.team_id.is_empty()
        && !user.team.is_empty()
        && view.team_id.eq_ignore_ascii_case(&user.team)
}

async fn enforce_connector_access(
    state: &AppState,
    user: &AuthUser,
    view: &ConnectorView,
    action: &str,
) -> AppResult<()> {
    if can_access_connector(user, view) {
        return Ok(());
    }
    audit_log(
        &state.pool,
        &user.name,
        "connector_access_denied",
        "connector",
        Some(&view.id),
        Some(&format!("action={action} scope_mismatch")),
    )
    .await;
    Err(
        AppError::Forbidden("Forbidden: connector is outside your team or role scope".into())
            .into(),
    )
}

fn map_connector_row(
    encryption_key: &str,
    session_secret: &str,
    r: &sqlx::sqlite::SqliteRow,
) -> (ConnectorView, Value, HashMap<String, String>) {
    let id: String = r.get("id");
    let cfg_s: String = r.get("config_json");
    let enc_s: String = r.get("secrets_encrypted");
    let scopes_s: String = r.get("scopes");
    let allowed_roles_s: String = r.get("allowed_roles");
    let config_val: Value = serde_json::from_str(&cfg_s).unwrap_or_else(|_| json!({}));
    let config_map: HashMap<String, Value> = config_val
        .as_object()
        .map(|m| m.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
        .unwrap_or_default();
    let (secrets, _used_fallback) =
        match decrypt_secrets_with_fallback(encryption_key, Some(session_secret), &enc_s) {
            Ok(s) => s,
            Err(err) => {
                tracing::error!(
                    route = "/api/connectors",
                    connector_id = %id,
                    error = %err,
                    "failed to decrypt connector secrets; returning empty secrets"
                );
                (HashMap::new(), false)
            }
        };
    let masked = mask_secrets(&secrets);
    let last_test_ok: Option<i64> = r.get("last_test_ok");
    let view = ConnectorView {
        id,
        kind: r.get("kind"),
        name: r.get("name"),
        enabled: r.get::<i64, _>("enabled") != 0,
        team_id: r.get("team_id"),
        scopes: serde_json::from_str(&scopes_s).unwrap_or_default(),
        allowed_roles: serde_json::from_str(&allowed_roles_s).unwrap_or_default(),
        require_approval: r.get::<i64, _>("require_approval") != 0,
        config: config_map,
        secrets: masked,
        last_tested_at: r.get("last_tested_at"),
        last_test_ok: last_test_ok.map(|v| v != 0),
        last_test_message: r.get("last_test_message"),
        created_at: r.get("created_at"),
        updated_at: r.get("updated_at"),
    };
    (view, config_val, secrets)
}

async fn load_connector_row(
    state: &AppState,
    id: &str,
) -> AppResult<(ConnectorView, Value, HashMap<String, String>)> {
    let r = sqlx::query("SELECT * FROM connectors WHERE id = ?")
        .bind(id)
        .fetch_optional(&state.pool)
        .await?
        .ok_or_else(|| AppError::NotFound("connector not found".into()))?;
    Ok(map_connector_row(
        &state.config.connector_encryption_key,
        &state.config.session_secret,
        &r,
    ))
}

async fn catalog(
    State(state): State<AppState>,
    _user: ApiAuthUser,
) -> Json<ConnectorCatalogResponse> {
    Json(ConnectorCatalogResponse {
        catalog: state.connectors.catalog(),
    })
}

async fn list_connectors(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
) -> AppResult<Json<ConnectorsListResponse>> {
    user.require_permission("connectors:read")?;
    let rows = sqlx::query("SELECT * FROM connectors ORDER BY created_at DESC")
        .fetch_all(&state.pool)
        .await?;
    let mut connectors = Vec::with_capacity(rows.len());
    for r in rows {
        let (view, _, _) = map_connector_row(
            &state.config.connector_encryption_key,
            &state.config.session_secret,
            &r,
        );
        if can_access_connector(&user, &view) {
            connectors.push(view);
        }
    }
    Ok(Json(ConnectorsListResponse {
        connectors,
        catalog: state.connectors.catalog(),
    }))
}

async fn create_connector(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Json(body): Json<CreateConnectorRequest>,
) -> AppResult<(StatusCode, Json<ConnectorSingleResponse>)> {
    user.require_permission("connectors:manage")?;
    let impl_conn = state.connectors.get(&body.kind).ok_or_else(|| {
        AppError::Unprocessable(format!("Unknown connector kind '{}'", body.kind))
    })?;
    let name = body.name.trim();
    if name.is_empty() {
        return Err(AppError::Unprocessable("Connector name is required".into()).into());
    }

    let requested_team = body
        .team_id
        .as_deref()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let effective_team_id = if is_workspace_connector_admin(&user) {
        requested_team.unwrap_or_default()
    } else {
        if user.team.trim().is_empty() {
            return Err(AppError::Forbidden(
                "Forbidden: non-executive accounts must belong to a team to create connectors"
                    .into(),
            )
            .into());
        }
        if let Some(req_team) = requested_team {
            if !req_team.eq_ignore_ascii_case(&user.team) {
                return Err(AppError::Forbidden(
                    "Forbidden: cannot create a connector scoped to another team".into(),
                )
                .into());
            }
        }
        user.team.clone()
    };

    let cfg = if body.config.is_null() {
        json!({})
    } else {
        body.config
    };

    validate_secret_map(&body.secrets).map_err(AppError::Unprocessable)?;
    impl_conn
        .validate(&cfg, &body.secrets, &state.config.mode)
        .map_err(AppError::Unprocessable)?;

    let manifest = impl_conn.manifest();
    let scopes = body.scopes.unwrap_or_default();
    let scopes = if scopes.is_empty() {
        manifest.allowed_operations.clone()
    } else {
        scopes
    };
    let allowed_roles = body.allowed_roles.unwrap_or_default();
    let require_approval = body
        .require_approval
        .unwrap_or(manifest.default_require_approval);

    let encrypted = encrypt_secrets(&state.config.connector_encryption_key, &body.secrets)
        .map_err(|e| AppError::Internal(format!("secret encryption failed: {e}")))?;
    let id = format!("conn-{}", &Uuid::new_v4().to_string()[..8]);

    sqlx::query(
        "INSERT INTO connectors (id, kind, name, enabled, team_id, scopes, allowed_roles, require_approval, config_json, secrets_encrypted)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(&body.kind)
    .bind(name)
    .bind(if body.enabled { 1 } else { 0 })
    .bind(&effective_team_id)
    .bind(serde_json::to_string(&scopes).unwrap_or_else(|_| "[]".into()))
    .bind(serde_json::to_string(&allowed_roles).unwrap_or_else(|_| "[]".into()))
    .bind(if require_approval { 1 } else { 0 })
    .bind(serde_json::to_string(&cfg).unwrap_or_else(|_| "{}".into()))
    .bind(encrypted)
    .execute(&state.pool)
    .await?;

    audit_log(
        &state.pool,
        &user.name,
        "connector_created",
        "connector",
        Some(&id),
        Some(&format!("kind={} team={}", body.kind, effective_team_id)),
    )
    .await;

    let (connector, _, _) = load_connector_row(&state, &id).await?;
    Ok((
        StatusCode::CREATED,
        Json(ConnectorSingleResponse { connector }),
    ))
}

async fn update_connector(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Path(id): Path<String>,
    Json(body): Json<UpdateConnectorRequest>,
) -> AppResult<Json<ConnectorSingleResponse>> {
    user.require_permission("connectors:manage")?;
    let (existing, existing_cfg, mut existing_secrets) = load_connector_row(&state, &id).await?;
    enforce_connector_access(&state, &user, &existing, "update").await?;

    let impl_conn = state
        .connectors
        .get(&existing.kind)
        .ok_or_else(|| AppError::Internal("connector kind missing from registry".into()))?;

    let new_name = body
        .name
        .as_deref()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .unwrap_or(&existing.name);
    let new_enabled = body.enabled.unwrap_or(existing.enabled);
    let new_team_id = if let Some(ref requested) = body.team_id {
        let trimmed = requested.trim();
        if !is_workspace_connector_admin(&user) && !trimmed.eq_ignore_ascii_case(&user.team) {
            return Err(AppError::Forbidden(
                "Forbidden: cannot reassign connector to another team".into(),
            )
            .into());
        }
        trimmed.to_string()
    } else {
        existing.team_id.clone()
    };
    let new_scopes = body.scopes.unwrap_or(existing.scopes);
    let new_allowed_roles = body.allowed_roles.unwrap_or(existing.allowed_roles);
    let new_require_approval = body.require_approval.unwrap_or(existing.require_approval);
    let new_config = body.config.unwrap_or(existing_cfg);

    if let Some(incoming) = body.secrets {
        for (k, v) in incoming {
            if v != MASKED_SECRET {
                if v.trim().is_empty() {
                    existing_secrets.remove(&k);
                } else {
                    existing_secrets.insert(k, v);
                }
            }
        }
    }

    validate_secret_map(&existing_secrets).map_err(AppError::Unprocessable)?;
    impl_conn
        .validate(&new_config, &existing_secrets, &state.config.mode)
        .map_err(AppError::Unprocessable)?;

    // Always re-encrypt with the dedicated connector encryption key on write.
    let encrypted = encrypt_secrets(&state.config.connector_encryption_key, &existing_secrets)
        .map_err(|e| AppError::Internal(format!("secret encryption failed: {e}")))?;

    sqlx::query(
        "UPDATE connectors
         SET name = ?, enabled = ?, team_id = ?, scopes = ?, allowed_roles = ?, require_approval = ?, config_json = ?, secrets_encrypted = ?, updated_at = datetime('now')
         WHERE id = ?",
    )
    .bind(new_name)
    .bind(if new_enabled { 1 } else { 0 })
    .bind(&new_team_id)
    .bind(serde_json::to_string(&new_scopes).unwrap_or_else(|_| "[]".into()))
    .bind(serde_json::to_string(&new_allowed_roles).unwrap_or_else(|_| "[]".into()))
    .bind(if new_require_approval { 1 } else { 0 })
    .bind(serde_json::to_string(&new_config).unwrap_or_else(|_| "{}".into()))
    .bind(encrypted)
    .bind(&id)
    .execute(&state.pool)
    .await?;

    audit_log(
        &state.pool,
        &user.name,
        "connector_updated",
        "connector",
        Some(&id),
        Some(&format!("enabled={new_enabled}")),
    )
    .await;

    let (connector, _, _) = load_connector_row(&state, &id).await?;
    Ok(Json(ConnectorSingleResponse { connector }))
}

async fn delete_connector(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Path(id): Path<String>,
) -> AppResult<Json<ConnectorDeletedResponse>> {
    user.require_permission("connectors:manage")?;
    let (existing, _, _) = load_connector_row(&state, &id).await?;
    enforce_connector_access(&state, &user, &existing, "delete").await?;

    sqlx::query("DELETE FROM connectors WHERE id = ?")
        .bind(&id)
        .execute(&state.pool)
        .await?;

    audit_log(
        &state.pool,
        &user.name,
        "connector_deleted",
        "connector",
        Some(&id),
        None,
    )
    .await;
    Ok(Json(ConnectorDeletedResponse { deleted: id }))
}

async fn test_connector(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Path(id): Path<String>,
) -> AppResult<Json<ConnectorTestResponse>> {
    user.require_permission("connectors:manage")?;
    let (view, cfg_val, secrets) = load_connector_row(&state, &id).await?;
    enforce_connector_access(&state, &user, &view, "test").await?;

    validate_secret_map(&secrets).map_err(AppError::Unprocessable)?;

    let impl_conn = state
        .connectors
        .get(&view.kind)
        .ok_or_else(|| AppError::Internal("connector kind missing".into()))?;

    let result = impl_conn
        .health_check(&cfg_val, &secrets, &state.config.mode)
        .await;
    sqlx::query(
        "UPDATE connectors
         SET last_tested_at = datetime('now'), last_test_ok = ?, last_test_message = ?, updated_at = datetime('now')
         WHERE id = ?",
    )
    .bind(if result.ok { 1 } else { 0 })
    .bind(&result.message)
    .bind(&id)
    .execute(&state.pool)
    .await?;

    audit_log(
        &state.pool,
        &user.name,
        "connector_tested",
        "connector",
        Some(&id),
        Some(&format!("ok={}", result.ok)),
    )
    .await;

    if !result.ok && result.message.starts_with("SSRF blocked:") {
        return Err(AppError::Unprocessable(result.message).into());
    }

    let (connector, _, _) = load_connector_row(&state, &id).await?;
    Ok(Json(ConnectorTestResponse { result, connector }))
}

async fn dispatch_connector(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Path(id): Path<String>,
    Json(body): Json<DispatchConnectorRequest>,
) -> AppResult<Json<ConnectorDispatchResponse>> {
    user.require_permission("connectors:dispatch")?;
    let (view, cfg_val, secrets) = load_connector_row(&state, &id).await?;
    enforce_connector_access(&state, &user, &view, "dispatch").await?;

    if !view.enabled {
        return Err(AppError::Conflict("Connector is disabled".into()).into());
    }
    if !view.scopes.is_empty() && !view.scopes.iter().any(|s| s == "dispatch") {
        audit_log(
            &state.pool,
            &user.name,
            "connector_dispatch_denied",
            "connector",
            Some(&id),
            Some("dispatch_scope_not_granted"),
        )
        .await;
        return Err(AppError::Forbidden(
            "Forbidden: connector scopes do not permit dispatch".into(),
        )
        .into());
    }

    validate_secret_map(&secrets).map_err(AppError::Unprocessable)?;

    if view.require_approval {
        let Some(ref approval_id) = body.approval_id else {
            audit_log(
                &state.pool,
                &user.name,
                "connector_dispatch_denied",
                "connector",
                Some(&id),
                Some(&format!("missing_approval event={}", body.event)),
            )
            .await;
            return Err(AppError::Forbidden(
                "Forbidden: connector requires an approved dispatch queue item".into(),
            )
            .into());
        };

        let approved = sqlx::query(
            "SELECT id FROM connector_dispatch_approvals
             WHERE id = ? AND connector_id = ? AND event = ? AND state = 'approved'",
        )
        .bind(approval_id)
        .bind(&id)
        .bind(&body.event)
        .fetch_optional(&state.pool)
        .await?;

        if approved.is_none() {
            audit_log(
                &state.pool,
                &user.name,
                "connector_dispatch_denied",
                "connector",
                Some(&id),
                Some(&format!("unapproved_or_invalid approval_id={approval_id}")),
            )
            .await;
            return Err(AppError::Forbidden(
                "Forbidden: dispatch approval record not found or not approved".into(),
            )
            .into());
        }

        sqlx::query(
            "UPDATE connector_dispatch_approvals SET state = 'consumed' WHERE id = ? AND state = 'approved'",
        )
        .bind(approval_id)
        .execute(&state.pool)
        .await?;
    }

    let impl_conn = state
        .connectors
        .get(&view.kind)
        .ok_or_else(|| AppError::Internal("connector kind missing".into()))?;
    let result = impl_conn
        .dispatch(
            &cfg_val,
            &secrets,
            &body.event,
            &body.payload,
            &state.config.mode,
        )
        .await;

    audit_log(
        &state.pool,
        &user.name,
        "connector_dispatched",
        "connector",
        Some(&id),
        Some(&format!(
            "event={} delivered={}",
            body.event, result.delivered
        )),
    )
    .await;

    if !result.delivered && result.message.starts_with("SSRF blocked:") {
        return Err(AppError::Unprocessable(result.message).into());
    }

    Ok(Json(ConnectorDispatchResponse { result }))
}

#[derive(Debug, Deserialize)]
struct RequestApprovalIn {
    event: String,
    #[serde(default)]
    payload: Value,
}

async fn request_approval(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Path(id): Path<String>,
    Json(body): Json<RequestApprovalIn>,
) -> AppResult<(StatusCode, Json<Value>)> {
    user.require_permission("connectors:dispatch")?;
    let (view, _, _) = load_connector_row(&state, &id).await?;
    enforce_connector_access(&state, &user, &view, "request_approval").await?;

    let event = body.event.trim();
    if event.is_empty() {
        return Err(AppError::Unprocessable("event is required".into()).into());
    }

    let approval_id = format!("appr-{}", &Uuid::new_v4().to_string()[..8]);
    let payload_json = serde_json::to_string(&body.payload).unwrap_or_else(|_| "{}".into());

    sqlx::query(
        "INSERT INTO connector_dispatch_approvals
         (id, connector_id, event, payload_json, requested_by, requested_by_account_id, team_id, state)
         VALUES (?, ?, ?, ?, ?, ?, ?, 'pending')",
    )
    .bind(&approval_id)
    .bind(&id)
    .bind(event)
    .bind(&payload_json)
    .bind(&user.name)
    .bind(&user.account_id)
    .bind(&view.team_id)
    .execute(&state.pool)
    .await?;

    audit_log(
        &state.pool,
        &user.name,
        "connector_dispatch_requested",
        "connector",
        Some(&id),
        Some(&format!("approval_id={approval_id} event={event}")),
    )
    .await;

    let approval = load_approval_row(&state, &approval_id).await?;
    Ok((StatusCode::CREATED, Json(json!({ "approval": approval }))))
}

async fn list_approvals(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    user.require_permission("connectors:read")?;
    let (view, _, _) = load_connector_row(&state, &id).await?;
    enforce_connector_access(&state, &user, &view, "list_approvals").await?;

    let rows = sqlx::query(
        "SELECT * FROM connector_dispatch_approvals WHERE connector_id = ? ORDER BY created_at DESC",
    )
    .bind(&id)
    .fetch_all(&state.pool)
    .await?;

    let approvals: Vec<ApprovalView> = rows.into_iter().map(row_to_approval_view).collect();
    Ok(Json(json!({ "approvals": approvals })))
}

#[derive(Debug, Deserialize)]
struct DecideApprovalIn {
    decision: String,
    note: Option<String>,
}

async fn decide_approval(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Path((id, approval_id)): Path<(String, String)>,
    Json(body): Json<DecideApprovalIn>,
) -> AppResult<Json<Value>> {
    user.require_permission("connectors:approve")?;
    let (view, _, _) = load_connector_row(&state, &id).await?;
    enforce_connector_access(&state, &user, &view, "decide_approval").await?;

    if body.decision != "approved" && body.decision != "rejected" {
        return Err(
            AppError::Unprocessable("decision must be 'approved' or 'rejected'".into()).into(),
        );
    }

    let res = sqlx::query(
        "UPDATE connector_dispatch_approvals
         SET state = ?, decided_by = ?, decided_at = datetime('now'), decision_note = ?
         WHERE id = ? AND connector_id = ? AND state = 'pending'",
    )
    .bind(&body.decision)
    .bind(&user.name)
    .bind(&body.note)
    .bind(&approval_id)
    .bind(&id)
    .execute(&state.pool)
    .await?;

    if res.rows_affected() == 0 {
        return Err(
            AppError::NotFound("approval request not found or already decided".into()).into(),
        );
    }

    audit_log(
        &state.pool,
        &user.name,
        if body.decision == "approved" {
            "connector_dispatch_approved"
        } else {
            "connector_dispatch_rejected"
        },
        "connector",
        Some(&id),
        Some(&format!("approval_id={approval_id}")),
    )
    .await;

    let approval = load_approval_row(&state, &approval_id).await?;
    Ok(Json(json!({ "approval": approval })))
}

async fn load_approval_row(state: &AppState, approval_id: &str) -> AppResult<ApprovalView> {
    let r = sqlx::query("SELECT * FROM connector_dispatch_approvals WHERE id = ?")
        .bind(approval_id)
        .fetch_optional(&state.pool)
        .await?
        .ok_or_else(|| AppError::NotFound("approval not found".into()))?;
    Ok(row_to_approval_view(r))
}

fn row_to_approval_view(r: sqlx::sqlite::SqliteRow) -> ApprovalView {
    let payload_s: String = r.get("payload_json");
    ApprovalView {
        id: r.get("id"),
        connector_id: r.get("connector_id"),
        event: r.get("event"),
        payload: serde_json::from_str(&payload_s).unwrap_or_else(|_| json!({})),
        requested_by: r.get("requested_by"),
        requested_by_account_id: r.get("requested_by_account_id"),
        team_id: r.get("team_id"),
        state: r.get("state"),
        decided_by: r.get("decided_by"),
        decided_at: r.get("decided_at"),
        decision_note: r.get("decision_note"),
        created_at: r.get("created_at"),
    }
}
