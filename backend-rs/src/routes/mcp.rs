use axum::{
    extract::State,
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
        .route("/api/mcp/info", get(mcp_info))
        .route("/api/mcp/rpc", post(mcp_rpc))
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
        Err(_) => Ok(Json(json!({
            "name": "standly-mcp",
            "reachable": false,
            "tools": [],
            "resources": [],
            "tools_count": 0,
            "resources_count": 0,
        }))),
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
    let perms: Vec<String> = user.role.permissions.to_vec();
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
        "permissions": perms,
        "approved_by": approved_by,
        "approval_note": body.approval_note,
    });
    let res = state.ai.mcp_rpc(req, Some(ctx)).await?;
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
