use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, patch, post},
    Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::{Row, SqlitePool};
use standly_domain::{
    AppError, ConnectorCatalogResponse, ConnectorDeletedResponse, ConnectorDispatchResponse,
    ConnectorSingleResponse, ConnectorTestResponse, ConnectorView, ConnectorsListResponse,
    CreateConnectorRequest, DispatchConnectorRequest, UpdateConnectorRequest,
};
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};
use uuid::Uuid;

use crate::auth::rbac::ApiAuthUser;
use crate::connectors::crypto::{decrypt_secrets, encrypt_secrets, mask_secrets, MASKED_SECRET};
use crate::connectors::ConnectorTestResult;
use crate::db::audit_log;
use crate::error::AppResult;
use crate::mcp::client::McpHttpClient;
use crate::mcp::connector::{build_mcp_client_config, MCP_HTTP_KIND};
use crate::mcp::protocol::McpToolDefinition;
use crate::mcp::schema::validate_arguments;
use crate::mcp::{McpError, McpToolApprovalView, McpToolView};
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
        .route("/api/connectors/:id/mcp/refresh", post(refresh_mcp_tools))
        .route("/api/connectors/:id/mcp/tools", get(list_mcp_tools))
        .route(
            "/api/connectors/:id/mcp/tools/:tool_name",
            patch(update_mcp_tool_policy),
        )
        .route("/api/connectors/:id/mcp/call", post(call_mcp_tool))
        .route("/api/connectors/:id/mcp/approvals", get(list_mcp_approvals))
        .route(
            "/api/connectors/:id/mcp/approvals/:approval_id/decision",
            post(decide_mcp_approval),
        )
}

async fn load_mcp_tools(pool: &SqlitePool, connector_id: &str) -> AppResult<Vec<McpToolView>> {
    let rows = sqlx::query(
        "SELECT tool_name, description, input_schema_json, required_permission, requires_approval, enabled, discovered_at, updated_at
         FROM mcp_tools
         WHERE connector_id = ?
         ORDER BY tool_name ASC",
    )
    .bind(connector_id)
    .fetch_all(pool)
    .await?;

    Ok(rows
        .into_iter()
        .map(|r| {
            let schema_s: String = r.get("input_schema_json");
            McpToolView {
                tool_name: r.get("tool_name"),
                description: r.get("description"),
                input_schema: serde_json::from_str(&schema_s).unwrap_or_else(|_| json!({})),
                required_permission: r.get("required_permission"),
                requires_approval: r.get::<i64, _>("requires_approval") != 0,
                enabled: r.get::<i64, _>("enabled") != 0,
                discovered_at: r.get("discovered_at"),
                updated_at: r.get("updated_at"),
            }
        })
        .collect())
}

async fn sync_mcp_tools_cache(
    pool: &SqlitePool,
    connector_id: &str,
    discovered: &[McpToolDefinition],
) -> AppResult<Vec<McpToolView>> {
    let discovered_names: HashSet<&str> = discovered.iter().map(|t| t.name.as_str()).collect();

    for tool in discovered {
        let schema_str = serde_json::to_string(&tool.input_schema)
            .unwrap_or_else(|_| r#"{"type":"object"}"#.into());
        let desc = tool.description.as_deref().unwrap_or("");
        sqlx::query(
            "INSERT INTO mcp_tools (connector_id, tool_name, description, input_schema_json, discovered_at, updated_at)
             VALUES (?, ?, ?, ?, datetime('now'), datetime('now'))
             ON CONFLICT(connector_id, tool_name) DO UPDATE SET
                 description = excluded.description,
                 input_schema_json = excluded.input_schema_json,
                 discovered_at = datetime('now'),
                 updated_at = datetime('now')",
        )
        .bind(connector_id)
        .bind(&tool.name)
        .bind(desc)
        .bind(schema_str)
        .execute(pool)
        .await?;
    }

    // Remove tools that the remote server no longer advertises
    let existing: Vec<(String,)> =
        sqlx::query_as("SELECT tool_name FROM mcp_tools WHERE connector_id = ?")
            .bind(connector_id)
            .fetch_all(pool)
            .await?;
    for (existing_name,) in existing {
        if !discovered_names.contains(existing_name.as_str()) {
            sqlx::query("DELETE FROM mcp_tools WHERE connector_id = ? AND tool_name = ?")
                .bind(connector_id)
                .bind(&existing_name)
                .execute(pool)
                .await?;
        }
    }

    load_mcp_tools(pool, connector_id).await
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
    let cfg_s: String = r.get("config_json");
    let enc_s: String = r.get("secrets_encrypted");
    let config_val: Value = serde_json::from_str(&cfg_s).unwrap_or_else(|_| json!({}));
    let config_map: HashMap<String, Value> = config_val
        .as_object()
        .map(|m| m.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
        .unwrap_or_default();
    let secrets = decrypt_secrets(&state.config.session_secret, &enc_s).unwrap_or_default();
    let masked = mask_secrets(&secrets);
    let last_test_ok: Option<i64> = r.get("last_test_ok");
    let kind: String = r.get("kind");
    let mcp_tools = if kind == MCP_HTTP_KIND {
        load_mcp_tools(&state.pool, id).await?
    } else {
        Vec::new()
    };
    let view = ConnectorView {
        id: r.get("id"),
        kind,
        name: r.get("name"),
        enabled: r.get::<i64, _>("enabled") != 0,
        config: config_map,
        secrets: masked,
        last_tested_at: r.get("last_tested_at"),
        last_test_ok: last_test_ok.map(|v| v != 0),
        last_test_message: r.get("last_test_message"),
        created_at: r.get("created_at"),
        updated_at: r.get("updated_at"),
        mcp_tools,
    };
    Ok((view, config_val, secrets))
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
    user.require_permission("connectors:manage")?;
    let rows = sqlx::query("SELECT id FROM connectors ORDER BY created_at DESC")
        .fetch_all(&state.pool)
        .await?;
    let mut connectors = Vec::with_capacity(rows.len());
    for r in rows {
        let id: String = r.get("id");
        let (view, _, _) = load_connector_row(&state, &id).await?;
        connectors.push(view);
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
    let cfg = if body.config.is_null() {
        json!({})
    } else {
        body.config
    };
    impl_conn
        .validate(&cfg, &body.secrets)
        .map_err(AppError::Unprocessable)?;

    let encrypted = encrypt_secrets(&state.config.session_secret, &body.secrets)
        .map_err(|e| AppError::Internal(format!("secret encryption failed: {e}")))?;
    let id = format!("conn-{}", &Uuid::new_v4().to_string()[..8]);

    sqlx::query(
        "INSERT INTO connectors (id, kind, name, enabled, config_json, secrets_encrypted)
         VALUES (?, ?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(&body.kind)
    .bind(name)
    .bind(if body.enabled { 1 } else { 0 })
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
        Some(&body.kind),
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

    impl_conn
        .validate(&new_config, &existing_secrets)
        .map_err(AppError::Unprocessable)?;

    let encrypted = encrypt_secrets(&state.config.session_secret, &existing_secrets)
        .map_err(|e| AppError::Internal(format!("secret encryption failed: {e}")))?;

    sqlx::query(
        "UPDATE connectors
         SET name = ?, enabled = ?, config_json = ?, secrets_encrypted = ?, updated_at = datetime('now')
         WHERE id = ?",
    )
    .bind(new_name)
    .bind(if new_enabled { 1 } else { 0 })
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
    let res = sqlx::query("DELETE FROM connectors WHERE id = ?")
        .bind(&id)
        .execute(&state.pool)
        .await?;
    if res.rows_affected() == 0 {
        return Err(AppError::NotFound("connector not found".into()).into());
    }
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

    let (result, discovered_tools) = if view.kind == MCP_HTTP_KIND {
        let (res, tools) = run_mcp_discovery(&state, &id, &cfg_val, &secrets).await;
        (res, Some(tools))
    } else {
        let impl_conn = state
            .connectors
            .get(&view.kind)
            .ok_or_else(|| AppError::Internal("connector kind missing".into()))?;
        (impl_conn.health_check(&cfg_val, &secrets).await, None)
    };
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

    let (connector, _, _) = load_connector_row(&state, &id).await?;
    Ok(Json(ConnectorTestResponse {
        result,
        connector,
        tools: discovered_tools,
    }))
}

async fn run_mcp_discovery(
    state: &AppState,
    connector_id: &str,
    config: &Value,
    secrets: &HashMap<String, String>,
) -> (ConnectorTestResult, Vec<McpToolView>) {
    let started = Instant::now();
    let client_cfg = match build_mcp_client_config(
        config,
        secrets,
        state.config.is_production(),
        state.config.mcp_timeout_ms,
    ) {
        Ok(c) => c,
        Err(e) => {
            return (
                ConnectorTestResult {
                    ok: false,
                    message: e,
                    latency_ms: started.elapsed().as_millis() as u64,
                },
                Vec::new(),
            );
        }
    };

    let client = match McpHttpClient::new(client_cfg) {
        Ok(c) => c,
        Err(e) => {
            return (
                ConnectorTestResult {
                    ok: false,
                    message: e.to_string(),
                    latency_ms: started.elapsed().as_millis() as u64,
                },
                Vec::new(),
            );
        }
    };

    match client.initialize().await {
        Ok(init) => match client.list_tools(init.session_id.as_deref()).await {
            Ok(tools) => {
                let cached = sync_mcp_tools_cache(&state.pool, connector_id, &tools)
                    .await
                    .unwrap_or_default();
                let server_label = init
                    .server_info
                    .map(|s| {
                        if s.version.is_empty() {
                            s.name
                        } else {
                            format!("{} {}", s.name, s.version)
                        }
                    })
                    .unwrap_or_else(|| "MCP server".into());
                (
                    ConnectorTestResult {
                        ok: true,
                        message: format!(
                            "Initialized {server_label} (protocol {}); discovered {} tool(s)",
                            init.protocol_version,
                            cached.len()
                        ),
                        latency_ms: started.elapsed().as_millis() as u64,
                    },
                    cached,
                )
            }
            Err(e) => (
                ConnectorTestResult {
                    ok: false,
                    message: format!("MCP tools/list failed: {e}"),
                    latency_ms: started.elapsed().as_millis() as u64,
                },
                Vec::new(),
            ),
        },
        Err(e) => (
            ConnectorTestResult {
                ok: false,
                message: format!("MCP initialize failed: {e}"),
                latency_ms: started.elapsed().as_millis() as u64,
            },
            Vec::new(),
        ),
    }
}

async fn dispatch_connector(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Path(id): Path<String>,
    Json(body): Json<DispatchConnectorRequest>,
) -> AppResult<Json<ConnectorDispatchResponse>> {
    user.require_permission("connectors:manage")?;
    let (view, cfg_val, secrets) = load_connector_row(&state, &id).await?;
    if !view.enabled {
        return Err(AppError::Conflict("Connector is disabled".into()).into());
    }
    let impl_conn = state
        .connectors
        .get(&view.kind)
        .ok_or_else(|| AppError::Internal("connector kind missing".into()))?;
    let result = impl_conn
        .dispatch(&cfg_val, &secrets, &body.event, &body.payload)
        .await;
    audit_log(
        &state.pool,
        &user.name,
        "connector_dispatched",
        "connector",
        Some(&id),
        Some(&body.event),
    )
    .await;
    Ok(Json(ConnectorDispatchResponse { result }))
}

async fn refresh_mcp_tools(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    user.require_permission("connectors:manage")?;
    let (view, cfg_val, secrets) = load_connector_row(&state, &id).await?;
    if view.kind != MCP_HTTP_KIND {
        return Err(AppError::BadRequest("Connector is not an mcp_http connector".into()).into());
    }

    let (result, tools) = run_mcp_discovery(&state, &id, &cfg_val, &secrets).await;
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
        "mcp_tools_refreshed",
        "connector",
        Some(&id),
        Some(&format!("ok={} tools={}", result.ok, tools.len())),
    )
    .await;

    if !result.ok {
        return Err(AppError::BadGateway(result.message).into());
    }

    let (updated, _, _) = load_connector_row(&state, &id).await?;
    Ok(Json(json!({
        "result": result,
        "connector": updated,
        "tools": tools,
    })))
}

async fn list_mcp_tools(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    user.require_permission("connectors:manage")?;
    let (view, _, _) = load_connector_row(&state, &id).await?;
    if view.kind != MCP_HTTP_KIND {
        return Err(AppError::BadRequest("Connector is not an mcp_http connector".into()).into());
    }
    Ok(Json(json!({ "tools": view.mcp_tools })))
}

#[derive(Debug, Deserialize)]
struct UpdateMcpToolPolicyIn {
    requires_approval: Option<bool>,
    required_permission: Option<String>,
    enabled: Option<bool>,
}

async fn update_mcp_tool_policy(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Path((id, tool_name)): Path<(String, String)>,
    Json(body): Json<UpdateMcpToolPolicyIn>,
) -> AppResult<Json<Value>> {
    user.require_permission("connectors:manage")?;
    let (view, _, _) = load_connector_row(&state, &id).await?;
    if view.kind != MCP_HTTP_KIND {
        return Err(AppError::BadRequest("Connector is not an mcp_http connector".into()).into());
    }

    let existing = view
        .mcp_tools
        .into_iter()
        .find(|t| t.tool_name == tool_name)
        .ok_or_else(|| AppError::NotFound(format!("MCP tool '{tool_name}' not found")))?;

    let new_requires_approval = body.requires_approval.unwrap_or(existing.requires_approval);
    let new_enabled = body.enabled.unwrap_or(existing.enabled);
    let new_permission = match body.required_permission {
        Some(p) => {
            let trimmed = p.trim().to_string();
            if trimmed.is_empty() {
                return Err(
                    AppError::Unprocessable("required_permission cannot be empty".into()).into(),
                );
            }
            trimmed
        }
        None => existing.required_permission,
    };

    sqlx::query(
        "UPDATE mcp_tools
         SET requires_approval = ?, required_permission = ?, enabled = ?, updated_at = datetime('now')
         WHERE connector_id = ? AND tool_name = ?",
    )
    .bind(if new_requires_approval { 1 } else { 0 })
    .bind(&new_permission)
    .bind(if new_enabled { 1 } else { 0 })
    .bind(&id)
    .bind(&tool_name)
    .execute(&state.pool)
    .await?;

    audit_log(
        &state.pool,
        &user.name,
        "mcp_tool_policy_updated",
        "mcp_tool",
        Some(&format!("{id}:{tool_name}")),
        Some(&format!(
            "requires_approval={new_requires_approval} required_permission={new_permission} enabled={new_enabled}"
        )),
    )
    .await;

    let updated = load_mcp_tools(&state.pool, &id)
        .await?
        .into_iter()
        .find(|t| t.tool_name == tool_name)
        .ok_or_else(|| AppError::NotFound("MCP tool not found".into()))?;

    Ok(Json(json!({ "tool": updated })))
}

#[derive(Debug, Deserialize)]
struct CallMcpToolIn {
    tool_name: String,
    #[serde(default)]
    arguments: Value,
    timeout_ms: Option<u64>,
    approval_id: Option<String>,
}

async fn call_mcp_tool(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Path(id): Path<String>,
    Json(body): Json<CallMcpToolIn>,
) -> AppResult<Response> {
    let (view, cfg_val, secrets) = load_connector_row(&state, &id).await?;
    if view.kind != MCP_HTTP_KIND {
        return Err(AppError::BadRequest("Connector is not an mcp_http connector".into()).into());
    }
    if !view.enabled {
        return Err(AppError::Conflict("Connector is disabled".into()).into());
    }

    let tool = view
        .mcp_tools
        .iter()
        .find(|t| t.tool_name == body.tool_name)
        .ok_or_else(|| {
            AppError::NotFound(format!(
                "MCP tool '{}' not found; test or refresh connector to discover tools",
                body.tool_name
            ))
        })?;

    if !tool.enabled {
        return Err(
            AppError::Conflict(format!("MCP tool '{}' is disabled", body.tool_name)).into(),
        );
    }

    // 1. Per-tool RBAC enforcement (returns HTTP 403 for unauthorized callers)
    user.require_permission(&tool.required_permission)?;

    // 2. JSON Schema validation BEFORE any outbound HTTP call
    let arguments = if body.arguments.is_null() {
        json!({})
    } else {
        body.arguments
    };
    if let Err(validation_errors) = validate_arguments(&tool.input_schema, &arguments) {
        return Err(AppError::Unprocessable(format!(
            "Invalid arguments for MCP tool '{}': {}",
            body.tool_name,
            validation_errors.join("; ")
        ))
        .into());
    }

    // 3. Optional human approval gate
    let args_canonical = serde_json::to_string(&arguments).unwrap_or_else(|_| "{}".into());
    if tool.requires_approval {
        match body.approval_id.as_deref() {
            None => {
                let approval_id = format!("mcpa-{}", &Uuid::new_v4().to_string()[..8]);
                sqlx::query(
                    "INSERT INTO mcp_tool_approvals
                     (id, connector_id, tool_name, arguments_json, requested_by, requested_by_account_id, status)
                     VALUES (?, ?, ?, ?, ?, ?, 'pending')",
                )
                .bind(&approval_id)
                .bind(&id)
                .bind(&body.tool_name)
                .bind(&args_canonical)
                .bind(&user.name)
                .bind(&user.account_id)
                .execute(&state.pool)
                .await?;

                audit_log(
                    &state.pool,
                    &user.name,
                    "mcp_tool_approval_requested",
                    "mcp_tool",
                    Some(&format!("{id}:{}", body.tool_name)),
                    Some(&format!("approval_id={approval_id}")),
                )
                .await;

                return Ok((
                    StatusCode::ACCEPTED,
                    Json(json!({
                        "status": "approval_required",
                        "approval_id": approval_id,
                        "tool_name": body.tool_name,
                        "message": "Tool invocation requires human approval before execution",
                    })),
                )
                    .into_response());
            }
            Some(aid) => {
                let row = sqlx::query(
                    "SELECT status, tool_name, arguments_json FROM mcp_tool_approvals
                     WHERE id = ? AND connector_id = ?",
                )
                .bind(aid)
                .bind(&id)
                .fetch_optional(&state.pool)
                .await?
                .ok_or_else(|| AppError::NotFound("MCP approval request not found".into()))?;

                let status: String = row.get("status");
                let approved_tool: String = row.get("tool_name");
                let approved_args_s: String = row.get("arguments_json");
                let approved_args: Value =
                    serde_json::from_str(&approved_args_s).unwrap_or_else(|_| json!({}));

                if status != "approved" {
                    return Err(AppError::Conflict(format!(
                        "Approval '{aid}' is in state '{status}', expected 'approved'"
                    ))
                    .into());
                }
                if approved_tool != body.tool_name || approved_args != arguments {
                    return Err(AppError::Conflict(
                        "Approval payload does not match requested tool or arguments".into(),
                    )
                    .into());
                }
            }
        }
    }

    // 4. Build MCP client (enforces HTTPS + SSRF rules in production)
    let client_cfg = build_mcp_client_config(
        &cfg_val,
        &secrets,
        state.config.is_production(),
        state.config.mcp_timeout_ms,
    )
    .map_err(AppError::Unprocessable)?;

    let timeout_override = match body.timeout_ms {
        Some(ms) if (50..=300_000).contains(&ms) => Some(Duration::from_millis(ms)),
        Some(_) => {
            return Err(
                AppError::Unprocessable("timeout_ms must be between 50 and 300000".into()).into(),
            );
        }
        None => None,
    };

    let client = McpHttpClient::new(client_cfg).map_err(|e| AppError::Internal(e.to_string()))?;
    let started = Instant::now();

    let init = match client.initialize().await {
        Ok(i) => i,
        Err(McpError::SecurityViolation(msg)) => return Err(AppError::Unprocessable(msg).into()),
        Err(McpError::Timeout {
            request_id,
            timeout_ms,
            cancelled_notified,
        }) => {
            audit_log(
                &state.pool,
                &user.name,
                "mcp_tool_call_timeout",
                "mcp_tool",
                Some(&format!("{id}:{}", body.tool_name)),
                Some(&format!("stage=initialize timeout_ms={timeout_ms}")),
            )
            .await;
            return Ok((
                StatusCode::GATEWAY_TIMEOUT,
                Json(json!({
                    "status": "timeout",
                    "code": "mcp_timeout",
                    "detail": format!("MCP initialize timed out after {timeout_ms}ms"),
                    "request_id": request_id,
                    "timeout_ms": timeout_ms,
                    "cancelled_notified": cancelled_notified,
                })),
            )
                .into_response());
        }
        Err(e) => return Err(AppError::BadGateway(format!("MCP initialize failed: {e}")).into()),
    };

    match client
        .call_tool(
            init.session_id.as_deref(),
            &body.tool_name,
            arguments,
            timeout_override,
        )
        .await
    {
        Ok(call_result) => {
            let latency_ms = started.elapsed().as_millis() as u64;
            if let Some(aid) = body.approval_id.as_deref() {
                let _ = sqlx::query(
                    "UPDATE mcp_tool_approvals SET status = 'executed' WHERE id = ? AND connector_id = ?",
                )
                .bind(aid)
                .bind(&id)
                .execute(&state.pool)
                .await;
            }

            audit_log(
                &state.pool,
                &user.name,
                "mcp_tool_called",
                "mcp_tool",
                Some(&format!("{id}:{}", body.tool_name)),
                Some(&format!(
                    "is_error={} latency_ms={latency_ms}",
                    call_result.is_error.unwrap_or(false)
                )),
            )
            .await;

            Ok((
                StatusCode::OK,
                Json(json!({
                    "status": "ok",
                    "tool_name": body.tool_name,
                    "result": call_result,
                    "latency_ms": latency_ms,
                })),
            )
                .into_response())
        }
        Err(McpError::Timeout {
            request_id,
            timeout_ms,
            cancelled_notified,
        }) => {
            audit_log(
                &state.pool,
                &user.name,
                "mcp_tool_call_timeout",
                "mcp_tool",
                Some(&format!("{id}:{}", body.tool_name)),
                Some(&format!(
                    "timeout_ms={timeout_ms} cancelled_notified={cancelled_notified}"
                )),
            )
            .await;
            Ok((
                StatusCode::GATEWAY_TIMEOUT,
                Json(json!({
                    "status": "timeout",
                    "code": "mcp_timeout",
                    "detail": format!("MCP tool '{}' timed out after {timeout_ms}ms", body.tool_name),
                    "request_id": request_id,
                    "timeout_ms": timeout_ms,
                    "cancelled_notified": cancelled_notified,
                })),
            )
                .into_response())
        }
        Err(McpError::Cancelled {
            request_id,
            cancelled_notified,
        }) => {
            audit_log(
                &state.pool,
                &user.name,
                "mcp_tool_call_cancelled",
                "mcp_tool",
                Some(&format!("{id}:{}", body.tool_name)),
                Some(&format!("cancelled_notified={cancelled_notified}")),
            )
            .await;
            Ok((
                StatusCode::REQUEST_TIMEOUT,
                Json(json!({
                    "status": "cancelled",
                    "code": "mcp_cancelled",
                    "detail": format!("MCP tool '{}' call was cancelled", body.tool_name),
                    "request_id": request_id,
                    "cancelled_notified": cancelled_notified,
                })),
            )
                .into_response())
        }
        Err(McpError::SecurityViolation(msg)) => Err(AppError::Unprocessable(msg).into()),
        Err(e) => {
            audit_log(
                &state.pool,
                &user.name,
                "mcp_tool_call_failed",
                "mcp_tool",
                Some(&format!("{id}:{}", body.tool_name)),
                Some(&e.to_string()),
            )
            .await;
            Err(AppError::BadGateway(format!("MCP tool call failed: {e}")).into())
        }
    }
}

async fn list_mcp_approvals(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    user.require_permission("connectors:manage")?;
    let (view, _, _) = load_connector_row(&state, &id).await?;
    if view.kind != MCP_HTTP_KIND {
        return Err(AppError::BadRequest("Connector is not an mcp_http connector".into()).into());
    }

    let rows = sqlx::query(
        "SELECT id, connector_id, tool_name, arguments_json, requested_by, requested_by_account_id,
                status, decided_by, decided_at, decision_note, created_at
         FROM mcp_tool_approvals
         WHERE connector_id = ?
         ORDER BY created_at DESC",
    )
    .bind(&id)
    .fetch_all(&state.pool)
    .await?;

    let approvals: Vec<McpToolApprovalView> = rows
        .into_iter()
        .map(|r| {
            let args_s: String = r.get("arguments_json");
            McpToolApprovalView {
                id: r.get("id"),
                connector_id: r.get("connector_id"),
                tool_name: r.get("tool_name"),
                arguments: serde_json::from_str(&args_s).unwrap_or_else(|_| json!({})),
                requested_by: r.get("requested_by"),
                requested_by_account_id: r.get("requested_by_account_id"),
                status: r.get("status"),
                decided_by: r.get("decided_by"),
                decided_at: r.get("decided_at"),
                decision_note: r.get("decision_note"),
                created_at: r.get("created_at"),
            }
        })
        .collect();

    Ok(Json(json!({ "approvals": approvals })))
}

#[derive(Debug, Deserialize)]
struct DecideMcpApprovalIn {
    decision: String,
    note: Option<String>,
}

async fn decide_mcp_approval(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Path((id, approval_id)): Path<(String, String)>,
    Json(body): Json<DecideMcpApprovalIn>,
) -> AppResult<Json<Value>> {
    user.require_permission("connectors:manage")?;
    let decision = body.decision.trim().to_lowercase();
    if decision != "approved" && decision != "rejected" {
        return Err(
            AppError::Unprocessable("decision must be 'approved' or 'rejected'".into()).into(),
        );
    }

    let res = sqlx::query(
        "UPDATE mcp_tool_approvals
         SET status = ?, decided_by = ?, decided_at = datetime('now'), decision_note = ?
         WHERE id = ? AND connector_id = ? AND status = 'pending'",
    )
    .bind(&decision)
    .bind(&user.name)
    .bind(body.note.as_deref())
    .bind(&approval_id)
    .bind(&id)
    .execute(&state.pool)
    .await?;

    if res.rows_affected() == 0 {
        return Err(AppError::NotFound("Pending MCP approval request not found".into()).into());
    }

    audit_log(
        &state.pool,
        &user.name,
        "mcp_tool_approval_decided",
        "mcp_tool_approval",
        Some(&approval_id),
        Some(&format!("decision={decision}")),
    )
    .await;

    let row = sqlx::query(
        "SELECT id, connector_id, tool_name, arguments_json, requested_by, requested_by_account_id,
                status, decided_by, decided_at, decision_note, created_at
         FROM mcp_tool_approvals
         WHERE id = ? AND connector_id = ?",
    )
    .bind(&approval_id)
    .bind(&id)
    .fetch_one(&state.pool)
    .await?;

    let args_s: String = row.get("arguments_json");
    let approval = McpToolApprovalView {
        id: row.get("id"),
        connector_id: row.get("connector_id"),
        tool_name: row.get("tool_name"),
        arguments: serde_json::from_str(&args_s).unwrap_or_else(|_| json!({})),
        requested_by: row.get("requested_by"),
        requested_by_account_id: row.get("requested_by_account_id"),
        status: row.get("status"),
        decided_by: row.get("decided_by"),
        decided_at: row.get("decided_at"),
        decision_note: row.get("decision_note"),
        created_at: row.get("created_at"),
    };

    Ok(Json(json!({ "approval": approval })))
}
