use axum::{
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    routing::{get, patch, post},
    Json, Router,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::Row;
use std::collections::HashMap;
use uuid::Uuid;

use crate::auth::rbac::ApiAuthUser;
use crate::connectors::crypto::{
    decrypt_secrets, encrypt_secrets, mask_secrets, resolve_secret_value, MASKED_SECRET,
};
use crate::db::audit_log;
use crate::error::{AppError, AppResult};
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/mcp/servers", get(list_servers).post(create_server))
        .route(
            "/api/mcp/servers/:id",
            patch(update_server).delete(delete_server),
        )
        .route("/api/mcp/servers/:id/test", post(test_server))
        .route("/api/mcp/servers/:id/tools", get(list_server_tools))
        .route(
            "/api/mcp/servers/:id/tools/:tool_name/call",
            post(call_server_tool),
        )
        .route("/api/mcp/calls/:call_id/cancel", post(cancel_call))
        .route("/api/mcp/approvals", get(list_approvals))
        .route(
            "/api/mcp/approvals/:approval_id/decide",
            post(decide_approval),
        )
        .route("/api/mcp/rpc", post(proxy_skills_mcp_rpc))
}

#[derive(Debug, Serialize)]
struct McpServerView {
    id: String,
    name: String,
    transport: String,
    enabled: bool,
    endpoint_url: Option<String>,
    command: Option<String>,
    args: Vec<String>,
    headers: HashMap<String, String>,
    secrets: HashMap<String, String>,
    timeout_seconds: i64,
    approval_required_tools: Vec<String>,
    discovered_tools: Vec<Value>,
    server_info: Value,
    last_tested_at: Option<String>,
    last_test_ok: Option<bool>,
    last_test_message: Option<String>,
    created_at: String,
    updated_at: String,
}

#[derive(Debug, Serialize)]
struct McpApprovalView {
    id: String,
    server_id: String,
    tool_name: String,
    arguments: Value,
    requested_by: String,
    status: String,
    decided_by: Option<String>,
    decided_at: Option<String>,
    decision_note: Option<String>,
    created_at: String,
}

fn resolve_secrets_for_bridge(raw: &HashMap<String, String>) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for (k, v) in raw {
        if let Some(resolved) = resolve_secret_value(v) {
            out.insert(k.clone(), resolved);
        }
    }
    out
}

fn validate_server_spec(
    name: &str,
    transport: &str,
    endpoint_url: Option<&str>,
    command: Option<&str>,
) -> AppResult<()> {
    if name.trim().is_empty() {
        return Err(AppError::Unprocessable("MCP server name is required".into()).into());
    }
    match transport {
        "streamable_http" => {
            let url = endpoint_url.unwrap_or("").trim();
            if !(url.starts_with("http://") || url.starts_with("https://")) {
                return Err(AppError::Unprocessable(
                    "streamable_http transport requires a valid http(s) endpoint_url".into(),
                )
                .into());
            }
        }
        "stdio" => {
            let cmd = command.unwrap_or("").trim();
            if cmd.is_empty() {
                return Err(AppError::Unprocessable(
                    "stdio transport requires a non-empty command".into(),
                )
                .into());
            }
        }
        _ => {
            return Err(AppError::Unprocessable(format!(
                "Unsupported MCP transport '{transport}'. Expected 'streamable_http' or 'stdio'"
            ))
            .into());
        }
    }
    Ok(())
}

async fn load_server_row(
    state: &AppState,
    id: &str,
) -> AppResult<(McpServerView, HashMap<String, String>)> {
    let r = sqlx::query("SELECT * FROM mcp_servers WHERE id = ?")
        .bind(id)
        .fetch_optional(&state.pool)
        .await?
        .ok_or_else(|| AppError::NotFound("MCP server not found".into()))?;

    let args_s: String = r.get("args_json");
    let headers_s: String = r.get("headers_json");
    let enc_s: String = r.get("secrets_encrypted");
    let approval_s: String = r.get("approval_required_tools_json");
    let tools_s: String = r.get("discovered_tools_json");
    let info_s: String = r.get("server_info_json");

    let secrets = decrypt_secrets(&state.config.session_secret, &enc_s).unwrap_or_default();
    let masked = mask_secrets(&secrets);
    let last_test_ok: Option<i64> = r.get("last_test_ok");

    let view = McpServerView {
        id: r.get("id"),
        name: r.get("name"),
        transport: r.get("transport"),
        enabled: r.get::<i64, _>("enabled") != 0,
        endpoint_url: r.get("endpoint_url"),
        command: r.get("command"),
        args: serde_json::from_str(&args_s).unwrap_or_default(),
        headers: serde_json::from_str(&headers_s).unwrap_or_default(),
        secrets: masked,
        timeout_seconds: r.get("timeout_seconds"),
        approval_required_tools: serde_json::from_str(&approval_s).unwrap_or_default(),
        discovered_tools: serde_json::from_str(&tools_s).unwrap_or_default(),
        server_info: serde_json::from_str(&info_s).unwrap_or_else(|_| json!({})),
        last_tested_at: r.get("last_tested_at"),
        last_test_ok: last_test_ok.map(|v| v != 0),
        last_test_message: r.get("last_test_message"),
        created_at: r.get("created_at"),
        updated_at: r.get("updated_at"),
    };
    Ok((view, secrets))
}

fn build_bridge_spec(
    view: &McpServerView,
    raw_secrets: &HashMap<String, String>,
    timeout_secs: u64,
) -> Value {
    json!({
        "server_id": view.id,
        "transport": view.transport,
        "endpoint_url": view.endpoint_url,
        "command": view.command,
        "args": view.args,
        "headers": view.headers,
        "secrets": resolve_secrets_for_bridge(raw_secrets),
        "timeout_seconds": timeout_secs,
    })
}

async fn list_servers(State(state): State<AppState>, user: ApiAuthUser) -> AppResult<Json<Value>> {
    user.require_permission("connectors:manage")?;
    let rows = sqlx::query("SELECT id FROM mcp_servers ORDER BY created_at DESC")
        .fetch_all(&state.pool)
        .await?;
    let mut out = Vec::with_capacity(rows.len());
    for r in rows {
        let id: String = r.get("id");
        let (view, _) = load_server_row(&state, &id).await?;
        out.push(view);
    }
    Ok(Json(json!({ "servers": out })))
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
    endpoint_url: Option<String>,
    command: Option<String>,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default)]
    headers: HashMap<String, String>,
    #[serde(default)]
    secrets: HashMap<String, String>,
    timeout_seconds: Option<u64>,
    #[serde(default)]
    approval_required_tools: Vec<String>,
}

async fn create_server(
    State(state): State<AppState>,
    user: ApiAuthUser,
    Json(body): Json<CreateServerIn>,
) -> AppResult<(StatusCode, Json<Value>)> {
    user.require_permission("connectors:manage")?;
    let transport = body.transport.trim().to_lowercase();
    validate_server_spec(
        &body.name,
        &transport,
        body.endpoint_url.as_deref(),
        body.command.as_deref(),
    )?;

    let timeout_secs = body
        .timeout_seconds
        .unwrap_or(state.config.mcp_default_timeout_secs)
        .clamp(1, state.config.mcp_max_timeout_secs) as i64;
    let encrypted = encrypt_secrets(&state.config.session_secret, &body.secrets)
        .map_err(|e| AppError::Internal(format!("MCP secret encryption failed: {e}")))?;
    let id = format!("mcp-{}", &Uuid::new_v4().to_string()[..8]);

    sqlx::query(
        "INSERT INTO mcp_servers
         (id, name, transport, enabled, endpoint_url, command, args_json, headers_json,
          secrets_encrypted, timeout_seconds, approval_required_tools_json)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(body.name.trim())
    .bind(&transport)
    .bind(if body.enabled { 1 } else { 0 })
    .bind(body.endpoint_url.as_deref().map(|s| s.trim().to_string()))
    .bind(body.command.as_deref().map(|s| s.trim().to_string()))
    .bind(serde_json::to_string(&body.args).unwrap_or_else(|_| "[]".into()))
    .bind(serde_json::to_string(&body.headers).unwrap_or_else(|_| "{}".into()))
    .bind(encrypted)
    .bind(timeout_secs)
    .bind(serde_json::to_string(&body.approval_required_tools).unwrap_or_else(|_| "[]".into()))
    .execute(&state.pool)
    .await?;

    audit_log(
        &state.pool,
        &user.name,
        "mcp_server_created",
        "mcp_server",
        Some(&id),
        Some(&transport),
    )
    .await;

    let (view, _) = load_server_row(&state, &id).await?;
    Ok((StatusCode::CREATED, Json(json!({ "server": view }))))
}

#[derive(Debug, Deserialize)]
struct UpdateServerIn {
    name: Option<String>,
    enabled: Option<bool>,
    endpoint_url: Option<String>,
    command: Option<String>,
    args: Option<Vec<String>>,
    headers: Option<HashMap<String, String>>,
    secrets: Option<HashMap<String, String>>,
    timeout_seconds: Option<u64>,
    approval_required_tools: Option<Vec<String>>,
}

async fn update_server(
    State(state): State<AppState>,
    user: ApiAuthUser,
    Path(id): Path<String>,
    Json(body): Json<UpdateServerIn>,
) -> AppResult<Json<Value>> {
    user.require_permission("connectors:manage")?;
    let (existing, mut existing_secrets) = load_server_row(&state, &id).await?;

    let new_name = body
        .name
        .as_deref()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .unwrap_or(&existing.name)
        .to_string();
    let new_enabled = body.enabled.unwrap_or(existing.enabled);
    let new_endpoint = body.endpoint_url.or(existing.endpoint_url);
    let new_command = body.command.or(existing.command);
    let new_args = body.args.unwrap_or(existing.args);
    let new_headers = body.headers.unwrap_or(existing.headers);
    let new_timeout = body
        .timeout_seconds
        .map(|t| t.clamp(1, state.config.mcp_max_timeout_secs) as i64)
        .unwrap_or(existing.timeout_seconds);
    let new_approval_tools = body
        .approval_required_tools
        .unwrap_or(existing.approval_required_tools);

    validate_server_spec(
        &new_name,
        &existing.transport,
        new_endpoint.as_deref(),
        new_command.as_deref(),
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

    let encrypted = encrypt_secrets(&state.config.session_secret, &existing_secrets)
        .map_err(|e| AppError::Internal(format!("MCP secret encryption failed: {e}")))?;

    sqlx::query(
        "UPDATE mcp_servers
         SET name = ?, enabled = ?, endpoint_url = ?, command = ?, args_json = ?,
             headers_json = ?, secrets_encrypted = ?, timeout_seconds = ?,
             approval_required_tools_json = ?, updated_at = datetime('now')
         WHERE id = ?",
    )
    .bind(&new_name)
    .bind(if new_enabled { 1 } else { 0 })
    .bind(&new_endpoint)
    .bind(&new_command)
    .bind(serde_json::to_string(&new_args).unwrap_or_else(|_| "[]".into()))
    .bind(serde_json::to_string(&new_headers).unwrap_or_else(|_| "{}".into()))
    .bind(encrypted)
    .bind(new_timeout)
    .bind(serde_json::to_string(&new_approval_tools).unwrap_or_else(|_| "[]".into()))
    .bind(&id)
    .execute(&state.pool)
    .await?;

    let _ = state.ai.mcp_disconnect_server(&id).await;

    audit_log(
        &state.pool,
        &user.name,
        "mcp_server_updated",
        "mcp_server",
        Some(&id),
        Some(&format!("enabled={new_enabled}")),
    )
    .await;

    let (view, _) = load_server_row(&state, &id).await?;
    Ok(Json(json!({ "server": view })))
}

async fn delete_server(
    State(state): State<AppState>,
    user: ApiAuthUser,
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
    let _ = state.ai.mcp_disconnect_server(&id).await;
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
    user: ApiAuthUser,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    user.require_permission("connectors:manage")?;
    let (view, raw_secrets) = load_server_row(&state, &id).await?;
    let timeout_secs = (view.timeout_seconds.max(1) as u64).min(state.config.mcp_max_timeout_secs);
    let spec = build_bridge_spec(&view, &raw_secrets, timeout_secs);

    let test_res = state.ai.mcp_test_server(spec, timeout_secs + 5).await;
    match test_res {
        Ok(result) => {
            let ok = result.get("ok").and_then(|v| v.as_bool()).unwrap_or(true);
            let message = result
                .get("message")
                .and_then(|v| v.as_str())
                .unwrap_or("Connected")
                .to_string();
            let tools = result.get("tools").cloned().unwrap_or_else(|| json!([]));
            let server_info = result
                .get("server_info")
                .cloned()
                .unwrap_or_else(|| json!({}));

            sqlx::query(
                "UPDATE mcp_servers
                 SET discovered_tools_json = ?, server_info_json = ?,
                     last_tested_at = datetime('now'), last_test_ok = ?,
                     last_test_message = ?, updated_at = datetime('now')
                 WHERE id = ?",
            )
            .bind(serde_json::to_string(&tools).unwrap_or_else(|_| "[]".into()))
            .bind(serde_json::to_string(&server_info).unwrap_or_else(|_| "{}".into()))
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
                Some(&format!("ok={ok}")),
            )
            .await;

            let (updated, _) = load_server_row(&state, &id).await?;
            Ok(Json(json!({ "result": result, "server": updated })))
        }
        Err(err) => {
            let err_msg = err.to_string();
            let _ = sqlx::query(
                "UPDATE mcp_servers
                 SET last_tested_at = datetime('now'), last_test_ok = 0,
                     last_test_message = ?, updated_at = datetime('now')
                 WHERE id = ?",
            )
            .bind(&err_msg)
            .bind(&id)
            .execute(&state.pool)
            .await;

            audit_log(
                &state.pool,
                &user.name,
                "mcp_server_tested",
                "mcp_server",
                Some(&id),
                Some("ok=false"),
            )
            .await;

            let (updated, _) = load_server_row(&state, &id).await?;
            Ok(Json(json!({
                "result": { "ok": false, "message": err_msg },
                "server": updated,
            })))
        }
    }
}

#[derive(Debug, Deserialize)]
struct ToolsQuery {
    #[serde(default)]
    refresh: bool,
}

async fn list_server_tools(
    State(state): State<AppState>,
    user: ApiAuthUser,
    Path(id): Path<String>,
    Query(query): Query<ToolsQuery>,
) -> AppResult<Json<Value>> {
    user.require_permission("skills:run")?;
    let (view, raw_secrets) = load_server_row(&state, &id).await?;

    let tools = if query.refresh || view.discovered_tools.is_empty() {
        let timeout_secs =
            (view.timeout_seconds.max(1) as u64).min(state.config.mcp_max_timeout_secs);
        let payload = json!({
            "server": build_bridge_spec(&view, &raw_secrets, timeout_secs),
            "refresh": query.refresh,
        });
        let resp = state.ai.mcp_list_tools(payload, timeout_secs + 5).await?;
        let discovered = resp
            .get("tools")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        let _ = sqlx::query(
            "UPDATE mcp_servers SET discovered_tools_json = ?, updated_at = datetime('now') WHERE id = ?",
        )
        .bind(serde_json::to_string(&discovered).unwrap_or_else(|_| "[]".into()))
        .bind(&id)
        .execute(&state.pool)
        .await;
        discovered
    } else {
        view.discovered_tools
    };

    audit_log(
        &state.pool,
        &user.name,
        "mcp_tools_listed",
        "mcp_server",
        Some(&id),
        Some(&format!("count={}", tools.len())),
    )
    .await;

    Ok(Json(json!({ "server_id": id, "tools": tools })))
}

#[derive(Debug, Deserialize)]
struct CallToolIn {
    #[serde(default)]
    arguments: Value,
    call_id: Option<String>,
    timeout_seconds: Option<u64>,
    approval_id: Option<String>,
}

fn tool_requires_approval(rules: &[String], tool_name: &str) -> bool {
    rules.iter().any(|r| r == "*" || r == tool_name)
}

async fn call_server_tool(
    State(state): State<AppState>,
    user: ApiAuthUser,
    Path((id, tool_name)): Path<(String, String)>,
    Json(body): Json<CallToolIn>,
) -> AppResult<(StatusCode, Json<Value>)> {
    user.require_permission("skills:run")?;
    let (view, raw_secrets) = load_server_row(&state, &id).await?;
    if !view.enabled {
        return Err(AppError::Conflict("MCP server is disabled".into()).into());
    }

    let arguments = if body.arguments.is_null() {
        json!({})
    } else {
        body.arguments
    };

    let mut approved_id: Option<String> = None;
    if tool_requires_approval(&view.approval_required_tools, &tool_name) {
        let valid_approval = if let Some(ref aid) = body.approval_id {
            let row: Option<(String,)> = sqlx::query_as(
                "SELECT status FROM mcp_tool_approvals
                 WHERE id = ? AND server_id = ? AND tool_name = ?",
            )
            .bind(aid)
            .bind(&id)
            .bind(&tool_name)
            .fetch_optional(&state.pool)
            .await?;
            matches!(row.as_ref().map(|(s,)| s.as_str()), Some("approved"))
        } else {
            false
        };

        if !valid_approval {
            let new_approval_id = format!("mcpa-{}", &Uuid::new_v4().to_string()[..8]);
            sqlx::query(
                "INSERT INTO mcp_tool_approvals (id, server_id, tool_name, arguments_json, requested_by, status)
                 VALUES (?, ?, ?, ?, ?, 'pending')",
            )
            .bind(&new_approval_id)
            .bind(&id)
            .bind(&tool_name)
            .bind(serde_json::to_string(&arguments).unwrap_or_else(|_| "{}".into()))
            .bind(&user.name)
            .execute(&state.pool)
            .await?;

            audit_log(
                &state.pool,
                &user.name,
                "mcp_tool_approval_requested",
                "mcp_tool",
                Some(&format!("{id}:{tool_name}")),
                Some(&new_approval_id),
            )
            .await;

            return Ok((
                StatusCode::CONFLICT,
                Json(json!({
                    "detail": format!("Tool '{tool_name}' requires human approval before execution"),
                    "code": "approval_required",
                    "approval_required": true,
                    "approval_id": new_approval_id,
                })),
            ));
        }
        approved_id = body.approval_id.clone();
    }

    let effective_timeout = body
        .timeout_seconds
        .unwrap_or(view.timeout_seconds.max(1) as u64)
        .clamp(1, state.config.mcp_max_timeout_secs);
    let call_id = body
        .call_id
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| format!("mcpc-{}", &Uuid::new_v4().to_string()[..12]));

    let cached_schema = view.discovered_tools.iter().find_map(|t| {
        if t.get("name").and_then(|v| v.as_str()) == Some(tool_name.as_str()) {
            t.get("input_schema").cloned()
        } else {
            None
        }
    });

    audit_log(
        &state.pool,
        &user.name,
        "mcp_tool_invoked",
        "mcp_tool",
        Some(&format!("{id}:{tool_name}")),
        Some(&format!("call_id={call_id}")),
    )
    .await;

    let payload = json!({
        "server": build_bridge_spec(&view, &raw_secrets, effective_timeout),
        "tool_name": tool_name,
        "arguments": arguments,
        "call_id": call_id,
        "timeout_seconds": effective_timeout,
        "input_schema": cached_schema,
    });

    let result = state
        .ai
        .mcp_call_tool(payload, effective_timeout + 5)
        .await?;

    if let Some(aid) = approved_id {
        let _ = sqlx::query("UPDATE mcp_tool_approvals SET status = 'executed' WHERE id = ?")
            .bind(&aid)
            .execute(&state.pool)
            .await;
    }

    Ok((StatusCode::OK, Json(result)))
}

#[derive(Debug, Deserialize)]
struct CancelCallIn {
    reason: Option<String>,
}

async fn cancel_call(
    State(state): State<AppState>,
    user: ApiAuthUser,
    Path(call_id): Path<String>,
    body: Option<Json<CancelCallIn>>,
) -> AppResult<Json<Value>> {
    user.require_permission("skills:run")?;
    let reason = body.and_then(|b| b.0.reason);
    audit_log(
        &state.pool,
        &user.name,
        "mcp_call_cancelled",
        "mcp_call",
        Some(&call_id),
        reason.as_deref(),
    )
    .await;
    let res = state
        .ai
        .mcp_cancel_call(&call_id, reason.as_deref())
        .await?;
    Ok(Json(res))
}

async fn list_approvals(
    State(state): State<AppState>,
    user: ApiAuthUser,
) -> AppResult<Json<Value>> {
    user.require_permission("connectors:manage")?;
    let rows = sqlx::query("SELECT * FROM mcp_tool_approvals ORDER BY created_at DESC LIMIT 100")
        .fetch_all(&state.pool)
        .await?;
    let approvals: Vec<McpApprovalView> = rows
        .into_iter()
        .map(|r| {
            let args_s: String = r.get("arguments_json");
            McpApprovalView {
                id: r.get("id"),
                server_id: r.get("server_id"),
                tool_name: r.get("tool_name"),
                arguments: serde_json::from_str(&args_s).unwrap_or_else(|_| json!({})),
                requested_by: r.get("requested_by"),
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
struct DecideApprovalIn {
    decision: String, // "approved" | "rejected"
    note: Option<String>,
}

async fn decide_approval(
    State(state): State<AppState>,
    user: ApiAuthUser,
    Path(approval_id): Path<String>,
    Json(body): Json<DecideApprovalIn>,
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
         WHERE id = ? AND status = 'pending'",
    )
    .bind(&decision)
    .bind(&user.name)
    .bind(&body.note)
    .bind(&approval_id)
    .execute(&state.pool)
    .await?;
    if res.rows_affected() == 0 {
        return Err(AppError::NotFound("Pending MCP tool approval not found".into()).into());
    }
    audit_log(
        &state.pool,
        &user.name,
        "mcp_approval_decided",
        "mcp_approval",
        Some(&approval_id),
        Some(&decision),
    )
    .await;
    Ok(Json(json!({
        "approval_id": approval_id,
        "status": decision,
        "decided_by": user.name,
    })))
}

async fn proxy_skills_mcp_rpc(
    State(state): State<AppState>,
    user: ApiAuthUser,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> AppResult<(StatusCode, Json<Value>)> {
    user.require_permission("skills:run")?;
    let method = body
        .get("method")
        .and_then(|v| v.as_str())
        .unwrap_or("unknown");
    audit_log(
        &state.pool,
        &user.name,
        "mcp_server_rpc",
        "mcp_server",
        Some("standly-skills"),
        Some(method),
    )
    .await;

    let protocol_version = headers
        .get("mcp-protocol-version")
        .and_then(|v| v.to_str().ok());
    let session_id = headers.get("mcp-session-id").and_then(|v| v.to_str().ok());

    let (status, payload) = state
        .ai
        .mcp_proxy_server_rpc(
            body,
            protocol_version,
            session_id,
            state.config.mcp_default_timeout_secs,
        )
        .await?;
    let axum_status = StatusCode::from_u16(status.as_u16()).unwrap_or(StatusCode::OK);
    Ok((axum_status, Json(payload)))
}
