use axum::{
    extract::{Path, State},
    http::{HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, patch, post},
    Json, Router,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use sqlx::Row;
use std::collections::HashMap;
use std::time::Instant;
use uuid::Uuid;

use crate::auth::rbac::ApiAuthUser;
use crate::connectors::crypto::{
    decrypt_secrets_with_fallback, encrypt_secrets, mask_secrets, MASKED_SECRET,
};
use crate::db::audit_log;
use crate::error::{AppError, AppResult};
use crate::mcp::protocol::DiscoverySnapshot;
use crate::mcp::schema::validate_against_schema;
use crate::mcp::transport::{validate_stdio_command, McpServerRuntime, McpTransportError};
use crate::middleware::REQUEST_ID_HEADER;
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/mcp", post(external_mcp_endpoint))
        .route("/api/mcp/info", get(mcp_info))
        .route("/api/mcp/rpc", post(mcp_rpc))
        .route("/api/mcp/servers", get(list_servers).post(create_server))
        .route(
            "/api/mcp/servers/:id",
            get(get_server).patch(update_server).delete(delete_server),
        )
        .route("/api/mcp/servers/:id/test", post(test_server))
        .route("/api/mcp/servers/:id/refresh", post(refresh_server))
        .route(
            "/api/mcp/servers/:id/tools/:tool_name/policy",
            patch(update_tool_policy),
        )
        .route(
            "/api/mcp/servers/:id/tools/:tool_name/call",
            post(call_server_tool),
        )
        .route(
            "/api/mcp/invocations/:invocation_id/cancel",
            post(cancel_invocation),
        )
}

#[derive(Debug, Serialize)]
struct McpToolView {
    name: String,
    description: String,
    input_schema: Value,
    output_schema: Value,
    annotations: Value,
    required_permission: String,
    require_approval: bool,
    is_mutating: bool,
    discovered_at: String,
}

#[derive(Debug, Serialize)]
struct McpResourceView {
    uri: String,
    name: String,
    description: String,
    mime_type: Option<String>,
    discovered_at: String,
}

#[derive(Debug, Serialize)]
struct McpPromptView {
    name: String,
    description: String,
    arguments: Value,
    discovered_at: String,
}

#[derive(Debug, Serialize)]
struct McpServerView {
    id: String,
    name: String,
    transport: String,
    enabled: bool,
    url: Option<String>,
    command: Option<String>,
    args: Vec<String>,
    env_keys: Vec<String>,
    headers: HashMap<String, String>,
    secrets: HashMap<String, String>,
    timeout_ms: u64,
    default_permission: String,
    require_approval_for_writes: bool,
    protocol_version: Option<String>,
    server_info: Value,
    capabilities: Value,
    last_tested_at: Option<String>,
    last_test_ok: Option<bool>,
    last_test_message: Option<String>,
    last_refreshed_at: Option<String>,
    created_at: String,
    updated_at: String,
    tools: Vec<McpToolView>,
    resources: Vec<McpResourceView>,
    prompts: Vec<McpPromptView>,
}

async fn load_server_row(
    state: &AppState,
    id: &str,
) -> AppResult<(McpServerView, McpServerRuntime, HashMap<String, String>)> {
    let r = sqlx::query("SELECT * FROM mcp_servers WHERE id = ?")
        .bind(id)
        .fetch_optional(&state.pool)
        .await?
        .ok_or_else(|| AppError::NotFound("MCP server not found".into()))?;

    let args_s: String = r.get("args_json");
    let env_keys_s: String = r.get("env_keys_json");
    let headers_s: String = r.get("headers_json");
    let enc_s: String = r.get("secrets_encrypted");
    let server_info_s: String = r.get("server_info_json");
    let caps_s: String = r.get("capabilities_json");

    let args: Vec<String> = serde_json::from_str(&args_s).unwrap_or_default();
    let env_keys: Vec<String> = serde_json::from_str(&env_keys_s).unwrap_or_default();
    let headers: HashMap<String, String> = serde_json::from_str(&headers_s).unwrap_or_default();
    let secrets = decrypt_secrets_with_fallback(
        &state.config.connector_encryption_key,
        Some(&state.config.session_secret),
        &enc_s,
    )
    .map(|(s, _)| s)
    .unwrap_or_default();
    let masked = mask_secrets(&secrets);
    let last_test_ok: Option<i64> = r.get("last_test_ok");
    let timeout_ms: i64 = r.get("timeout_ms");

    let tool_rows =
        sqlx::query("SELECT * FROM mcp_server_tools WHERE server_id = ? ORDER BY name ASC")
            .bind(id)
            .fetch_all(&state.pool)
            .await?;
    let tools: Vec<McpToolView> = tool_rows
        .into_iter()
        .map(|tr| {
            let in_s: String = tr.get("input_schema_json");
            let out_s: String = tr.get("output_schema_json");
            let ann_s: String = tr.get("annotations_json");
            McpToolView {
                name: tr.get("name"),
                description: tr.get("description"),
                input_schema: serde_json::from_str(&in_s).unwrap_or_else(|_| json!({})),
                output_schema: serde_json::from_str(&out_s).unwrap_or_else(|_| json!({})),
                annotations: serde_json::from_str(&ann_s).unwrap_or_else(|_| json!({})),
                required_permission: tr.get("required_permission"),
                require_approval: tr.get::<i64, _>("require_approval") != 0,
                is_mutating: tr.get::<i64, _>("is_mutating") != 0,
                discovered_at: tr.get("discovered_at"),
            }
        })
        .collect();

    let res_rows =
        sqlx::query("SELECT * FROM mcp_server_resources WHERE server_id = ? ORDER BY uri ASC")
            .bind(id)
            .fetch_all(&state.pool)
            .await?;
    let resources: Vec<McpResourceView> = res_rows
        .into_iter()
        .map(|rr| McpResourceView {
            uri: rr.get("uri"),
            name: rr.get("name"),
            description: rr.get("description"),
            mime_type: rr.get("mime_type"),
            discovered_at: rr.get("discovered_at"),
        })
        .collect();

    let prompt_rows =
        sqlx::query("SELECT * FROM mcp_server_prompts WHERE server_id = ? ORDER BY name ASC")
            .bind(id)
            .fetch_all(&state.pool)
            .await?;
    let prompts: Vec<McpPromptView> = prompt_rows
        .into_iter()
        .map(|pr| {
            let a_s: String = pr.get("arguments_json");
            McpPromptView {
                name: pr.get("name"),
                description: pr.get("description"),
                arguments: serde_json::from_str(&a_s).unwrap_or_else(|_| json!([])),
                discovered_at: pr.get("discovered_at"),
            }
        })
        .collect();

    let transport: String = r.get("transport");
    let url: Option<String> = r.get("url");
    let command: Option<String> = r.get("command");
    let name: String = r.get("name");

    let runtime = McpServerRuntime {
        id: id.to_string(),
        name: name.clone(),
        transport: transport.clone(),
        url: url.clone(),
        command: command.clone(),
        args: args.clone(),
        env_keys: env_keys.clone(),
        headers: headers.clone(),
        secrets: secrets.clone(),
        timeout_ms: (timeout_ms.max(500) as u64).min(state.config.mcp_max_timeout_ms),
    };

    let view = McpServerView {
        id: r.get("id"),
        name,
        transport,
        enabled: r.get::<i64, _>("enabled") != 0,
        url,
        command,
        args,
        env_keys,
        headers,
        secrets: masked,
        timeout_ms: timeout_ms.max(500) as u64,
        default_permission: r.get("default_permission"),
        require_approval_for_writes: r.get::<i64, _>("require_approval_for_writes") != 0,
        protocol_version: r.get("protocol_version"),
        server_info: serde_json::from_str(&server_info_s).unwrap_or_else(|_| json!({})),
        capabilities: serde_json::from_str(&caps_s).unwrap_or_else(|_| json!({})),
        last_tested_at: r.get("last_tested_at"),
        last_test_ok: last_test_ok.map(|v| v != 0),
        last_test_message: r.get("last_test_message"),
        last_refreshed_at: r.get("last_refreshed_at"),
        created_at: r.get("created_at"),
        updated_at: r.get("updated_at"),
        tools,
        resources,
        prompts,
    };

    Ok((view, runtime, secrets))
}

async fn persist_discovery(
    state: &AppState,
    server_id: &str,
    default_permission: &str,
    require_approval_for_writes: bool,
    snap: &DiscoverySnapshot,
) -> AppResult<()> {
    sqlx::query(
        "UPDATE mcp_servers
         SET protocol_version = ?, server_info_json = ?, capabilities_json = ?,
             last_refreshed_at = datetime('now'), updated_at = datetime('now')
         WHERE id = ?",
    )
    .bind(&snap.protocol_version)
    .bind(serde_json::to_string(&snap.server_info).unwrap_or_else(|_| "{}".into()))
    .bind(serde_json::to_string(&snap.capabilities).unwrap_or_else(|_| "{}".into()))
    .bind(server_id)
    .execute(&state.pool)
    .await?;

    // Preserve existing per-tool policy settings when refreshing
    let existing_policies: HashMap<String, (String, i64, i64)> = sqlx::query(
        "SELECT name, required_permission, require_approval, is_mutating
         FROM mcp_server_tools WHERE server_id = ?",
    )
    .bind(server_id)
    .fetch_all(&state.pool)
    .await?
    .into_iter()
    .map(|r| {
        (
            r.get::<String, _>("name"),
            (
                r.get::<String, _>("required_permission"),
                r.get::<i64, _>("require_approval"),
                r.get::<i64, _>("is_mutating"),
            ),
        )
    })
    .collect();

    sqlx::query("DELETE FROM mcp_server_tools WHERE server_id = ?")
        .bind(server_id)
        .execute(&state.pool)
        .await?;

    for tool in &snap.tools {
        let inferred_mut = tool.inferred_mutating();
        let (perm, req_appr, is_mut) =
            existing_policies
                .get(&tool.name)
                .cloned()
                .unwrap_or_else(|| {
                    (
                        default_permission.to_string(),
                        if inferred_mut && require_approval_for_writes {
                            1
                        } else {
                            0
                        },
                        if inferred_mut { 1 } else { 0 },
                    )
                });

        sqlx::query(
            "INSERT INTO mcp_server_tools
             (server_id, name, description, input_schema_json, output_schema_json, annotations_json,
              required_permission, require_approval, is_mutating)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(server_id)
        .bind(&tool.name)
        .bind(&tool.description)
        .bind(serde_json::to_string(&tool.input_schema).unwrap_or_else(|_| "{}".into()))
        .bind(
            tool.output_schema
                .as_ref()
                .and_then(|v| serde_json::to_string(v).ok())
                .unwrap_or_else(|| "{}".into()),
        )
        .bind(
            tool.annotations
                .as_ref()
                .and_then(|v| serde_json::to_string(v).ok())
                .unwrap_or_else(|| "{}".into()),
        )
        .bind(perm)
        .bind(req_appr)
        .bind(is_mut)
        .execute(&state.pool)
        .await?;
    }

    sqlx::query("DELETE FROM mcp_server_resources WHERE server_id = ?")
        .bind(server_id)
        .execute(&state.pool)
        .await?;
    for res in &snap.resources {
        sqlx::query(
            "INSERT INTO mcp_server_resources (server_id, uri, name, description, mime_type)
             VALUES (?, ?, ?, ?, ?)",
        )
        .bind(server_id)
        .bind(&res.uri)
        .bind(&res.name)
        .bind(&res.description)
        .bind(&res.mime_type)
        .execute(&state.pool)
        .await?;
    }

    sqlx::query("DELETE FROM mcp_server_prompts WHERE server_id = ?")
        .bind(server_id)
        .execute(&state.pool)
        .await?;
    for prompt in &snap.prompts {
        sqlx::query(
            "INSERT INTO mcp_server_prompts (server_id, name, description, arguments_json)
             VALUES (?, ?, ?, ?)",
        )
        .bind(server_id)
        .bind(&prompt.name)
        .bind(&prompt.description)
        .bind(serde_json::to_string(&prompt.arguments).unwrap_or_else(|_| "[]".into()))
        .execute(&state.pool)
        .await?;
    }

    Ok(())
}

async fn list_servers(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
) -> AppResult<Json<Value>> {
    user.require_permission("connectors:manage")?;
    let rows = sqlx::query("SELECT id FROM mcp_servers ORDER BY created_at DESC")
        .fetch_all(&state.pool)
        .await?;
    let mut servers = Vec::with_capacity(rows.len());
    for r in rows {
        let id: String = r.get("id");
        let (view, _, _) = load_server_row(&state, &id).await?;
        servers.push(view);
    }
    Ok(Json(json!({
        "servers": servers,
        "policy": {
            "stdio_allowlist_configured": !state.config.mcp_stdio_allowlist.is_empty(),
            "stdio_allowlist": state.config.mcp_stdio_allowlist,
            "default_timeout_ms": state.config.mcp_default_timeout_ms,
            "max_timeout_ms": state.config.mcp_max_timeout_ms,
            "require_approval_writes_default": state.config.mcp_require_approval_writes,
        }
    })))
}

async fn get_server(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    user.require_permission("connectors:manage")?;
    let (view, _, _) = load_server_row(&state, &id).await?;
    Ok(Json(json!({ "server": view })))
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Deserialize)]
struct CreateServerIn {
    name: String,
    transport: String,
    #[serde(default = "default_true")]
    enabled: bool,
    url: Option<String>,
    command: Option<String>,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default)]
    env_keys: Vec<String>,
    #[serde(default)]
    headers: HashMap<String, String>,
    #[serde(default)]
    secrets: HashMap<String, String>,
    timeout_ms: Option<u64>,
    default_permission: Option<String>,
    require_approval_for_writes: Option<bool>,
}

fn validate_server_fields(
    transport: &str,
    url: Option<&str>,
    command: Option<&str>,
    allowlist: &[String],
) -> AppResult<()> {
    match transport {
        "streamable_http" => {
            let u = url.map(|s| s.trim()).unwrap_or("");
            if !(u.starts_with("http://") || u.starts_with("https://")) {
                return Err(AppError::Unprocessable(
                    "Streamable HTTP MCP server requires an http:// or https:// url".into(),
                )
                .into());
            }
            Ok(())
        }
        "stdio" => {
            let cmd = command.unwrap_or("");
            validate_stdio_command(cmd, allowlist).map_err(AppError::Unprocessable)?;
            Ok(())
        }
        other => Err(AppError::Unprocessable(format!(
            "Unsupported transport '{other}' (expected 'streamable_http' or 'stdio')"
        ))
        .into()),
    }
}

async fn create_server(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Json(body): Json<CreateServerIn>,
) -> AppResult<(StatusCode, Json<Value>)> {
    user.require_permission("connectors:manage")?;
    let name = body.name.trim();
    if name.is_empty() {
        return Err(AppError::Unprocessable("MCP server name is required".into()).into());
    }
    let transport = body.transport.trim().to_lowercase();
    validate_server_fields(
        &transport,
        body.url.as_deref(),
        body.command.as_deref(),
        &state.config.mcp_stdio_allowlist,
    )?;

    let timeout_ms = body
        .timeout_ms
        .unwrap_or(state.config.mcp_default_timeout_ms)
        .clamp(500, state.config.mcp_max_timeout_ms);
    let default_perm = body
        .default_permission
        .as_deref()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .unwrap_or("skills:run")
        .to_string();
    let require_appr = body
        .require_approval_for_writes
        .unwrap_or(state.config.mcp_require_approval_writes);

    let encrypted = encrypt_secrets(&state.config.connector_encryption_key, &body.secrets)
        .map_err(|e| AppError::Internal(format!("secret encryption failed: {e}")))?;
    let id = format!("mcp-{}", &Uuid::new_v4().to_string()[..8]);

    sqlx::query(
        "INSERT INTO mcp_servers
         (id, name, transport, enabled, url, command, args_json, env_keys_json, headers_json,
          secrets_encrypted, timeout_ms, default_permission, require_approval_for_writes)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(name)
    .bind(&transport)
    .bind(if body.enabled { 1 } else { 0 })
    .bind(body.url.as_deref().map(|s| s.trim().to_string()))
    .bind(body.command.as_deref().map(|s| s.trim().to_string()))
    .bind(serde_json::to_string(&body.args).unwrap_or_else(|_| "[]".into()))
    .bind(serde_json::to_string(&body.env_keys).unwrap_or_else(|_| "[]".into()))
    .bind(serde_json::to_string(&body.headers).unwrap_or_else(|_| "{}".into()))
    .bind(encrypted)
    .bind(timeout_ms as i64)
    .bind(&default_perm)
    .bind(if require_appr { 1 } else { 0 })
    .execute(&state.pool)
    .await?;

    audit_log(
        &state.pool,
        &user.name,
        "mcp_server_created",
        "mcp_server",
        Some(&id),
        Some(&format!("transport={transport}")),
    )
    .await;

    let (view, _, _) = load_server_row(&state, &id).await?;
    Ok((StatusCode::CREATED, Json(json!({ "server": view }))))
}

#[derive(Debug, Deserialize)]
struct UpdateServerIn {
    name: Option<String>,
    enabled: Option<bool>,
    url: Option<String>,
    command: Option<String>,
    args: Option<Vec<String>>,
    env_keys: Option<Vec<String>>,
    headers: Option<HashMap<String, String>>,
    secrets: Option<HashMap<String, String>>,
    timeout_ms: Option<u64>,
    default_permission: Option<String>,
    require_approval_for_writes: Option<bool>,
}

async fn update_server(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Path(id): Path<String>,
    Json(body): Json<UpdateServerIn>,
) -> AppResult<Json<Value>> {
    user.require_permission("connectors:manage")?;
    let (existing, _, mut existing_secrets) = load_server_row(&state, &id).await?;

    let new_name = body
        .name
        .as_deref()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .unwrap_or(&existing.name);
    let new_enabled = body.enabled.unwrap_or(existing.enabled);
    let new_url = body.url.or(existing.url);
    let new_command = body.command.or(existing.command);
    let new_args = body.args.unwrap_or(existing.args);
    let new_env_keys = body.env_keys.unwrap_or(existing.env_keys);
    let new_headers = body.headers.unwrap_or(existing.headers);
    let new_timeout = body
        .timeout_ms
        .unwrap_or(existing.timeout_ms)
        .clamp(500, state.config.mcp_max_timeout_ms);
    let new_default_perm = body
        .default_permission
        .as_deref()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .unwrap_or(&existing.default_permission);
    let new_require_appr = body
        .require_approval_for_writes
        .unwrap_or(existing.require_approval_for_writes);

    validate_server_fields(
        &existing.transport,
        new_url.as_deref(),
        new_command.as_deref(),
        &state.config.mcp_stdio_allowlist,
    )?;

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

    let encrypted = encrypt_secrets(&state.config.connector_encryption_key, &existing_secrets)
        .map_err(|e| AppError::Internal(format!("secret encryption failed: {e}")))?;

    sqlx::query(
        "UPDATE mcp_servers
         SET name = ?, enabled = ?, url = ?, command = ?, args_json = ?, env_keys_json = ?,
             headers_json = ?, secrets_encrypted = ?, timeout_ms = ?, default_permission = ?,
             require_approval_for_writes = ?, updated_at = datetime('now')
         WHERE id = ?",
    )
    .bind(new_name)
    .bind(if new_enabled { 1 } else { 0 })
    .bind(new_url)
    .bind(new_command)
    .bind(serde_json::to_string(&new_args).unwrap_or_else(|_| "[]".into()))
    .bind(serde_json::to_string(&new_env_keys).unwrap_or_else(|_| "[]".into()))
    .bind(serde_json::to_string(&new_headers).unwrap_or_else(|_| "{}".into()))
    .bind(encrypted)
    .bind(new_timeout as i64)
    .bind(new_default_perm)
    .bind(if new_require_appr { 1 } else { 0 })
    .bind(&id)
    .execute(&state.pool)
    .await?;

    audit_log(
        &state.pool,
        &user.name,
        "mcp_server_updated",
        "mcp_server",
        Some(&id),
        Some(&format!("enabled={new_enabled}")),
    )
    .await;

    let (view, _, _) = load_server_row(&state, &id).await?;
    Ok(Json(json!({ "server": view })))
}

async fn delete_server(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    user.require_permission("connectors:manage")?;
    let res = sqlx::query("DELETE FROM mcp_servers WHERE id = ?")
        .bind(&id)
        .execute(&state.pool)
        .await?;
    if res.rows_affected() == 0 {
        return Err(AppError::NotFound("MCP server not found".into()).into());
    }
    audit_log(
        &state.pool,
        &user.name,
        "mcp_server_deleted",
        "mcp_server",
        Some(&id),
        None,
    )
    .await;
    Ok(Json(json!({ "deleted": id })))
}

async fn test_server(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    user.require_permission("connectors:manage")?;
    let (view, runtime, _) = load_server_row(&state, &id).await?;
    let req_id = headers.get(REQUEST_ID_HEADER).and_then(|v| v.to_str().ok());
    let started = Instant::now();

    let (ok, message, tools_count) = match state
        .mcp
        .discover(&runtime, &state.config.mcp_stdio_allowlist, req_id)
        .await
    {
        Ok(snap) => {
            let tc = snap.tools.len();
            let rc = snap.resources.len();
            let pc = snap.prompts.len();
            persist_discovery(
                &state,
                &id,
                &view.default_permission,
                view.require_approval_for_writes,
                &snap,
            )
            .await?;
            (
                true,
                format!(
                    "MCP initialize OK (protocol {}): {} tools, {} resources, {} prompts",
                    snap.protocol_version, tc, rc, pc
                ),
                tc,
            )
        }
        Err(e) => (false, e.to_string(), 0),
    };
    let latency_ms = started.elapsed().as_millis() as u64;

    sqlx::query(
        "UPDATE mcp_servers
         SET last_tested_at = datetime('now'), last_test_ok = ?, last_test_message = ?, updated_at = datetime('now')
         WHERE id = ?",
    )
    .bind(if ok { 1 } else { 0 })
    .bind(&message)
    .bind(&id)
    .execute(&state.pool)
    .await?;

    audit_log(
        &state.pool,
        &user.name,
        "mcp_server_tested",
        "mcp_server",
        Some(&id),
        Some(&format!("ok={ok},tools={tools_count}")),
    )
    .await;

    let (updated, _, _) = load_server_row(&state, &id).await?;
    Ok(Json(json!({
        "result": {
            "ok": ok,
            "message": message,
            "latency_ms": latency_ms,
            "tools_discovered": tools_count,
        },
        "server": updated,
    })))
}

async fn refresh_server(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    user.require_permission("connectors:manage")?;
    let (view, runtime, _) = load_server_row(&state, &id).await?;
    let req_id = headers.get(REQUEST_ID_HEADER).and_then(|v| v.to_str().ok());

    let snap = state
        .mcp
        .discover(&runtime, &state.config.mcp_stdio_allowlist, req_id)
        .await
        .map_err(map_transport_error)?;

    persist_discovery(
        &state,
        &id,
        &view.default_permission,
        view.require_approval_for_writes,
        &snap,
    )
    .await?;

    audit_log(
        &state.pool,
        &user.name,
        "mcp_server_refreshed",
        "mcp_server",
        Some(&id),
        Some(&format!(
            "tools={},resources={},prompts={}",
            snap.tools.len(),
            snap.resources.len(),
            snap.prompts.len()
        )),
    )
    .await;

    let (updated, _, _) = load_server_row(&state, &id).await?;
    Ok(Json(json!({ "server": updated })))
}

#[derive(Debug, Deserialize)]
struct UpdateToolPolicyIn {
    required_permission: Option<String>,
    require_approval: Option<bool>,
    is_mutating: Option<bool>,
}

async fn update_tool_policy(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Path((id, tool_name)): Path<(String, String)>,
    Json(body): Json<UpdateToolPolicyIn>,
) -> AppResult<Json<Value>> {
    user.require_permission("connectors:manage")?;
    let row = sqlx::query(
        "SELECT required_permission, require_approval, is_mutating
         FROM mcp_server_tools WHERE server_id = ? AND name = ?",
    )
    .bind(&id)
    .bind(&tool_name)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(|| AppError::NotFound("MCP tool not found on server".into()))?;

    let cur_perm: String = row.get("required_permission");
    let cur_appr: i64 = row.get("require_approval");
    let cur_mut: i64 = row.get("is_mutating");

    let new_perm = body
        .required_permission
        .as_deref()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .unwrap_or(&cur_perm);
    let new_appr = body.require_approval.unwrap_or(cur_appr != 0);
    let new_mut = body.is_mutating.unwrap_or(cur_mut != 0);

    sqlx::query(
        "UPDATE mcp_server_tools
         SET required_permission = ?, require_approval = ?, is_mutating = ?
         WHERE server_id = ? AND name = ?",
    )
    .bind(new_perm)
    .bind(if new_appr { 1 } else { 0 })
    .bind(if new_mut { 1 } else { 0 })
    .bind(&id)
    .bind(&tool_name)
    .execute(&state.pool)
    .await?;

    audit_log(
        &state.pool,
        &user.name,
        "mcp_tool_policy_updated",
        "mcp_tool",
        Some(&format!("{id}/{tool_name}")),
        Some(&format!(
            "permission={new_perm},require_approval={new_appr},is_mutating={new_mut}"
        )),
    )
    .await;

    let (server, _, _) = load_server_row(&state, &id).await?;
    Ok(Json(json!({ "server": server })))
}

#[derive(Debug, Deserialize)]
struct CallToolIn {
    #[serde(default)]
    arguments: Value,
    invocation_id: Option<String>,
    approval_action_id: Option<i64>,
}

fn hash_arguments(args: &Value) -> String {
    let serialized = serde_json::to_string(args).unwrap_or_default();
    let mut hasher = Sha256::new();
    hasher.update(serialized.as_bytes());
    hex::encode(hasher.finalize())
}

async fn call_server_tool(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    headers: HeaderMap,
    Path((id, tool_name)): Path<(String, String)>,
    Json(body): Json<CallToolIn>,
) -> AppResult<Response> {
    let (server, runtime, _) = load_server_row(&state, &id).await?;
    if !server.enabled {
        return Err(AppError::Conflict("MCP server is disabled".into()).into());
    }
    let tool = server
        .tools
        .iter()
        .find(|t| t.name == tool_name)
        .ok_or_else(|| {
            AppError::NotFound(format!(
                "Tool '{tool_name}' not found on MCP server '{id}' (refresh capabilities first)"
            ))
        })?;

    // 1. Per-tool RBAC permission check
    user.require_permission(&tool.required_permission)?;

    // 2. JSON Schema argument validation BEFORE upstream dispatch
    let arguments = if body.arguments.is_null() {
        json!({})
    } else {
        body.arguments
    };
    if let Err(errs) = validate_against_schema(&tool.input_schema, &arguments) {
        return Err(AppError::Unprocessable(format!(
            "Tool argument schema validation failed: {}",
            errs.join("; ")
        ))
        .into());
    }

    let invocation_id = body
        .invocation_id
        .as_deref()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty() && s.len() <= 64)
        .map(|s| s.to_string())
        .unwrap_or_else(|| format!("inv-{}", &Uuid::new_v4().to_string()[..12]));

    // 3. Human-in-the-loop approval policy for write/mutating tools
    let needs_approval =
        tool.require_approval || (tool.is_mutating && server.require_approval_for_writes);
    let args_hash = hash_arguments(&arguments);

    if needs_approval {
        match body.approval_action_id {
            None => {
                // Queue a human approval action without storing raw PII/transcript payloads
                let action_payload = json!({
                    "server_id": id,
                    "server_name": server.name,
                    "tool_name": tool_name,
                    "arguments_hash": args_hash,
                    "requested_by": user.name,
                });
                let desc = format!(
                    "Execute MCP tool '{}' on server '{}' (requested by {})",
                    tool_name, server.name, user.name
                );
                let today = state.config.today_ist();
                let res = sqlx::query(
                    "INSERT INTO actions (kind, description, payload, state, created_date)
                     VALUES ('mcp_tool_call', ?, ?, 'proposed', ?)",
                )
                .bind(&desc)
                .bind(serde_json::to_string(&action_payload).unwrap_or_else(|_| "{}".into()))
                .bind(&today)
                .execute(&state.pool)
                .await?;
                let action_id = res.last_insert_rowid();

                sqlx::query(
                    "INSERT INTO mcp_invocations (id, server_id, tool_name, actor, status, approval_action_id)
                     VALUES (?, ?, ?, ?, 'pending_approval', ?)",
                )
                .bind(&invocation_id)
                .bind(&id)
                .bind(&tool_name)
                .bind(&user.name)
                .bind(action_id)
                .execute(&state.pool)
                .await?;

                audit_log(
                    &state.pool,
                    &user.name,
                    "mcp_tool_approval_queued",
                    "mcp_tool",
                    Some(&format!("{id}/{tool_name}")),
                    Some(&format!("action_id={action_id}")),
                )
                .await;

                return Ok((
                    StatusCode::ACCEPTED,
                    Json(json!({
                        "status": "pending_approval",
                        "invocation_id": invocation_id,
                        "approval_action_id": action_id,
                        "detail": "Human approval required before executing this MCP tool",
                    })),
                )
                    .into_response());
            }
            Some(action_id) => {
                let row = sqlx::query("SELECT kind, state, payload FROM actions WHERE id = ?")
                    .bind(action_id)
                    .fetch_optional(&state.pool)
                    .await?
                    .ok_or_else(|| AppError::NotFound("Approval action not found".into()))?;
                let kind: String = row.get("kind");
                let st: String = row.get("state");
                let payload_s: String = row.get("payload");
                let payload: Value = serde_json::from_str(&payload_s).unwrap_or_else(|_| json!({}));
                if kind != "mcp_tool_call"
                    || payload.get("server_id").and_then(|v| v.as_str()) != Some(&id)
                    || payload.get("tool_name").and_then(|v| v.as_str()) != Some(&tool_name)
                    || payload.get("arguments_hash").and_then(|v| v.as_str()) != Some(&args_hash)
                {
                    return Err(AppError::Unprocessable(
                        "Approval action does not match this MCP tool call".into(),
                    )
                    .into());
                }
                if st != "approved" {
                    return Err(AppError::Conflict(format!(
                        "Approval action {action_id} is '{st}', not 'approved'"
                    ))
                    .into());
                }
            }
        }
    }

    // 4. Record invocation start & dispatch
    sqlx::query(
        "INSERT INTO mcp_invocations (id, server_id, tool_name, actor, status, approval_action_id)
         VALUES (?, ?, ?, ?, 'running', ?)",
    )
    .bind(&invocation_id)
    .bind(&id)
    .bind(&tool_name)
    .bind(&user.name)
    .bind(body.approval_action_id)
    .execute(&state.pool)
    .await?;

    let req_id = headers.get(REQUEST_ID_HEADER).and_then(|v| v.to_str().ok());
    let started = Instant::now();
    let call_res = state
        .mcp
        .call_tool(
            &runtime,
            &state.config.mcp_stdio_allowlist,
            &tool_name,
            arguments,
            &invocation_id,
            req_id,
        )
        .await;
    let duration_ms = started.elapsed().as_millis() as i64;

    match call_res {
        Ok(result) => {
            sqlx::query(
                "UPDATE mcp_invocations
                 SET status = 'completed', duration_ms = ?, completed_at = datetime('now')
                 WHERE id = ?",
            )
            .bind(duration_ms)
            .bind(&invocation_id)
            .execute(&state.pool)
            .await?;

            audit_log(
                &state.pool,
                &user.name,
                "mcp_tool_invoked",
                "mcp_tool",
                Some(&format!("{id}/{tool_name}")),
                Some(&format!("status=completed,duration_ms={duration_ms}")),
            )
            .await;

            Ok((
                StatusCode::OK,
                Json(json!({
                    "invocation_id": invocation_id,
                    "status": "completed",
                    "duration_ms": duration_ms,
                    "result": result,
                })),
            )
                .into_response())
        }
        Err(err) => {
            let (status_label, audit_action) = match &err {
                McpTransportError::Cancelled(_) => ("cancelled", "mcp_tool_cancelled"),
                McpTransportError::Timeout(_) => ("timed_out", "mcp_tool_timed_out"),
                _ => ("failed", "mcp_tool_failed"),
            };
            let summary = err.to_string();
            let _ = sqlx::query(
                "UPDATE mcp_invocations
                 SET status = ?, duration_ms = ?, error_summary = ?, completed_at = datetime('now')
                 WHERE id = ?",
            )
            .bind(status_label)
            .bind(duration_ms)
            .bind(&summary)
            .bind(&invocation_id)
            .execute(&state.pool)
            .await;

            audit_log(
                &state.pool,
                &user.name,
                audit_action,
                "mcp_tool",
                Some(&format!("{id}/{tool_name}")),
                Some(&format!("status={status_label},duration_ms={duration_ms}")),
            )
            .await;

            Err(map_transport_error(err).into())
        }
    }
}

async fn cancel_invocation(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Path(invocation_id): Path<String>,
) -> AppResult<Json<Value>> {
    let signalled = state.mcp.cancel_invocation(&invocation_id);
    let _ = sqlx::query(
        "UPDATE mcp_invocations
         SET status = 'cancelled', completed_at = datetime('now')
         WHERE id = ? AND status = 'running'",
    )
    .bind(&invocation_id)
    .execute(&state.pool)
    .await;

    audit_log(
        &state.pool,
        &user.name,
        "mcp_tool_cancelled",
        "mcp_invocation",
        Some(&invocation_id),
        Some(&format!("signalled={signalled}")),
    )
    .await;

    Ok(Json(json!({
        "invocation_id": invocation_id,
        "cancelled": signalled,
    })))
}

/// Authenticated public MCP Streamable HTTP endpoint on `backend-rs`.
/// Exposes Standly's built-in AI skills from `ai-service` (`/internal/mcp`) behind
/// Standly session/Bearer auth, RBAC (`skills:run`), `X-Request-Id` propagation, and `audit_log`.
async fn external_mcp_endpoint(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    headers: HeaderMap,
    Json(payload): Json<Value>,
) -> AppResult<Response> {
    let method = payload.get("method").and_then(|v| v.as_str()).unwrap_or("");
    let session_id = headers.get("mcp-session-id").and_then(|v| v.to_str().ok());
    let request_id = headers.get(REQUEST_ID_HEADER).and_then(|v| v.to_str().ok());

    if method == "tools/call" {
        user.require_permission("skills:run")?;
    }

    let (status_code, out_sid, body_opt) = state
        .ai
        .mcp_rpc(payload.clone(), session_id, request_id)
        .await?;

    if method == "tools/call" {
        let tool_name = payload
            .get("params")
            .and_then(|p| p.get("name"))
            .and_then(|v| v.as_str())
            .unwrap_or("unknown");
        audit_log(
            &state.pool,
            &user.name,
            "mcp_skill_invoked",
            "skill",
            Some(tool_name),
            Some("via=/api/mcp"),
        )
        .await;
    } else if method == "notifications/cancelled" {
        audit_log(
            &state.pool,
            &user.name,
            "mcp_skill_cancelled",
            "mcp",
            None,
            Some("via=/api/mcp"),
        )
        .await;
    }

    let mut resp = if status_code == 202 || body_opt.is_none() {
        StatusCode::ACCEPTED.into_response()
    } else {
        (
            StatusCode::from_u16(status_code).unwrap_or(StatusCode::OK),
            Json(body_opt.unwrap_or_else(|| json!({}))),
        )
            .into_response()
    };

    if let Some(sid) = out_sid {
        if let Ok(hv) = HeaderValue::from_str(&sid) {
            resp.headers_mut().insert("mcp-session-id", hv);
        }
    }

    Ok(resp)
}

fn map_transport_error(err: McpTransportError) -> AppError {
    match err {
        McpTransportError::Validation(m) => AppError::Unprocessable(m),
        McpTransportError::Cancelled(m) => AppError::Conflict(m),
        McpTransportError::Timeout(ms) => {
            AppError::BadGateway(format!("MCP server timed out after {ms} ms"))
        }
        McpTransportError::Upstream(m) => AppError::BadGateway(m),
    }
}

async fn mcp_info(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
) -> AppResult<Json<Value>> {
    user.require_permission("skills:run")?;
    match state.ai.mcp_info().await {
        Ok(mut info) => {
            if let Some(obj) = info.as_object_mut() {
                obj.insert("reachable".into(), json!(true));
            }
            Ok(Json(info))
        }
        Err(err) => {
            super::log_ai_fallback("mcp_info", &err);
            Ok(Json(json!({
                "name": "standly-mcp",
                "reachable": false,
                "tools": [],
                "resources": [],
                "tools_count": 0,
                "resources_count": 0,
            })))
        }
    }
}

#[derive(Debug, Deserialize)]
struct McpRpcIn {
    method: String,
    #[serde(default)]
    params: Value,
    id: Option<Value>,
    #[serde(default)]
    human_approved: bool,
    approval_note: Option<String>,
}

async fn mcp_rpc(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Json(body): Json<McpRpcIn>,
) -> AppResult<Json<Value>> {
    user.require_permission("skills:run")?;
    let approved_by = if body.human_approved {
        Some(user.name.clone())
    } else {
        None
    };
    let req = json!({
        "jsonrpc": "2.0",
        "id": body.id.unwrap_or_else(|| json!(1)),
        "method": body.method,
        "params": if body.params.is_null() { json!({}) } else { body.params },
    });
    let ctx = json!({
        "actor": user.name,
        "permissions": user.role.effective_permissions,
        "approved_by": approved_by,
        "approval_note": body.approval_note,
    });
    let res = state.ai.tool_rpc(req, Some(ctx)).await?;
    audit_log(
        &state.pool,
        &user.name,
        "mcp_rpc",
        "mcp",
        Some(&body.method),
        Some(&format!("human_approved={}", body.human_approved)),
    )
    .await;
    Ok(Json(res))
}
