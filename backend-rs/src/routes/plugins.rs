use axum::{
    extract::{Path, State},
    routing::{get, post},
    Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::auth::rbac::ApiAuthUser;
use crate::db::audit_log;
use crate::error::AppResult;
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/plugins", get(list_plugins))
        .route("/api/plugins/:plugin_id", get(describe_plugin))
        .route("/api/plugins/:plugin_id/health", get(plugin_health))
        .route("/api/plugins/:plugin_id/configure", post(configure_plugin))
        .route("/api/plugins/:plugin_id/toggle", post(toggle_plugin))
        .route("/api/plugins/:plugin_id/execute", post(execute_plugin))
}

async fn list_plugins(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
) -> AppResult<Json<Value>> {
    if !user.has_permission("connectors:manage") && !user.has_permission("skills:run") {
        user.require_permission("skills:run")?;
    }
    match state.ai.list_plugins().await {
        Ok(plugins) => Ok(Json(json!({ "plugins": plugins, "reachable": true }))),
        Err(err) => {
            super::log_ai_fallback("list_plugins", &err);
            Ok(Json(json!({ "plugins": [], "reachable": false })))
        }
    }
}

async fn describe_plugin(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Path(plugin_id): Path<String>,
) -> AppResult<Json<Value>> {
    if !user.has_permission("connectors:manage") && !user.has_permission("skills:run") {
        user.require_permission("skills:run")?;
    }
    let plugin = state.ai.describe_plugin(&plugin_id).await?;
    Ok(Json(plugin))
}

async fn plugin_health(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Path(plugin_id): Path<String>,
) -> AppResult<Json<Value>> {
    if !user.has_permission("connectors:manage") && !user.has_permission("skills:run") {
        user.require_permission("skills:run")?;
    }
    let health = state.ai.plugin_health(&plugin_id).await?;
    Ok(Json(health))
}

#[derive(Debug, Deserialize)]
struct ConfigurePluginIn {
    #[serde(default)]
    config: Value,
}

async fn configure_plugin(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Path(plugin_id): Path<String>,
    Json(body): Json<ConfigurePluginIn>,
) -> AppResult<Json<Value>> {
    user.require_permission("connectors:manage")?;
    let cfg = if body.config.is_null() {
        json!({})
    } else {
        body.config
    };
    let updated = state.ai.configure_plugin(&plugin_id, cfg).await?;
    audit_log(
        &state.pool,
        &user.name,
        "plugin_configured",
        "plugin",
        Some(&plugin_id),
        None,
    )
    .await;
    Ok(Json(updated))
}

#[derive(Debug, Deserialize)]
struct TogglePluginIn {
    enabled: bool,
}

async fn toggle_plugin(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Path(plugin_id): Path<String>,
    Json(body): Json<TogglePluginIn>,
) -> AppResult<Json<Value>> {
    user.require_permission("connectors:manage")?;
    let updated = state.ai.toggle_plugin(&plugin_id, body.enabled).await?;
    audit_log(
        &state.pool,
        &user.name,
        if body.enabled {
            "plugin_enabled"
        } else {
            "plugin_disabled"
        },
        "plugin",
        Some(&plugin_id),
        None,
    )
    .await;
    Ok(Json(updated))
}

#[derive(Debug, Deserialize)]
struct ExecutePluginIn {
    #[serde(default)]
    input: Value,
    #[serde(default)]
    human_approved: bool,
    approval_note: Option<String>,
}

async fn execute_plugin(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Path(plugin_id): Path<String>,
    Json(body): Json<ExecutePluginIn>,
) -> AppResult<Json<Value>> {
    user.require_permission("skills:run")?;
    let input = if body.input.is_null() {
        json!({})
    } else {
        body.input
    };
    // Only credit human approval to the authenticated caller (never spoofable).
    let approved_by = if body.human_approved {
        Some(user.name.clone())
    } else {
        None
    };
    let ctx = json!({
        "actor": user.name,
        "permissions": user.role.effective_permissions,
        "approved_by": approved_by,
        "approval_note": body.approval_note,
    });
    let result = state
        .ai
        .execute_plugin(&plugin_id, input, Some(ctx))
        .await?;
    audit_log(
        &state.pool,
        &user.name,
        "plugin_executed",
        "plugin",
        Some(&plugin_id),
        Some(&format!("human_approved={}", body.human_approved)),
    )
    .await;
    Ok(Json(result))
}
