use axum::{
    extract::{Path, State},
    http::StatusCode,
    routing::{get, patch, post},
    Json, Router,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::Row;
use std::collections::HashMap;
use uuid::Uuid;

use crate::auth::rbac::AuthUser;
use crate::connectors::crypto::{decrypt_secrets, encrypt_secrets, mask_secrets, MASKED_SECRET};
use crate::db::audit_log;
use crate::error::{AppError, AppResult};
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
}

#[derive(Debug, Serialize)]
struct ConnectorView {
    id: String,
    kind: String,
    name: String,
    enabled: bool,
    config: Value,
    secrets: HashMap<String, String>,
    last_tested_at: Option<String>,
    last_test_ok: Option<bool>,
    last_test_message: Option<String>,
    created_at: String,
    updated_at: String,
}

struct LoadedConnector {
    view: ConnectorView,
    secrets: Result<HashMap<String, String>, String>,
}

async fn load_connector_row(state: &AppState, id: &str) -> AppResult<LoadedConnector> {
    let r = sqlx::query("SELECT * FROM connectors WHERE id = ?")
        .bind(id)
        .fetch_optional(&state.pool)
        .await?
        .ok_or_else(|| AppError::NotFound("connector not found".into()))?;
    let cfg_s: String = r.get("config_json");
    let enc_s: String = r.get("secrets_encrypted");
    let config: Value = serde_json::from_str(&cfg_s).unwrap_or_else(|_| json!({}));
    let secrets = match decrypt_secrets(&state.config.session_secret, &enc_s) {
        Ok(map) => Ok(map),
        Err(err) => {
            tracing::error!(
                connector_id = %id,
                error = %err,
                "failed to decrypt connector secrets"
            );
            Err(err)
        }
    };
    let masked = match &secrets {
        Ok(map) => mask_secrets(map),
        Err(_) => HashMap::new(),
    };
    let last_test_ok: Option<i64> = r.get("last_test_ok");
    let view = ConnectorView {
        id: r.get("id"),
        kind: r.get("kind"),
        name: r.get("name"),
        enabled: r.get::<i64, _>("enabled") != 0,
        config,
        secrets: masked,
        last_tested_at: r.get("last_tested_at"),
        last_test_ok: last_test_ok.map(|v| v != 0),
        last_test_message: r.get("last_test_message"),
        created_at: r.get("created_at"),
        updated_at: r.get("updated_at"),
    };
    Ok(LoadedConnector { view, secrets })
}

async fn catalog(State(state): State<AppState>, _user: AuthUser) -> Json<Value> {
    Json(json!({ "catalog": state.connectors.catalog() }))
}

async fn list_connectors(State(state): State<AppState>, user: AuthUser) -> AppResult<Json<Value>> {
    user.require_permission("connectors:manage")?;
    let rows = sqlx::query("SELECT id FROM connectors ORDER BY created_at DESC")
        .fetch_all(&state.pool)
        .await?;
    let mut out = Vec::with_capacity(rows.len());
    for r in rows {
        let id: String = r.get("id");
        let loaded = load_connector_row(&state, &id).await?;
        out.push(loaded.view);
    }
    Ok(Json(json!({
        "connectors": out,
        "catalog": state.connectors.catalog(),
    })))
}

#[derive(Debug, Deserialize)]
struct CreateConnectorIn {
    kind: String,
    name: String,
    #[serde(default = "default_true")]
    enabled: bool,
    #[serde(default)]
    config: Value,
    #[serde(default)]
    secrets: HashMap<String, String>,
}

fn default_true() -> bool {
    true
}

async fn create_connector(
    State(state): State<AppState>,
    user: AuthUser,
    Json(body): Json<CreateConnectorIn>,
) -> AppResult<(StatusCode, Json<Value>)> {
    user.require_permission("connectors:manage")?;
    let impl_conn = state.connectors.get(&body.kind).ok_or_else(|| {
        AppError::Unprocessable(format!("Unknown connector kind '{}'", body.kind))
    })?;
    let name = body.name.trim();
    if name.is_empty() {
        return Err(AppError::Unprocessable("Connector name is required".into()));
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

    let loaded = load_connector_row(&state, &id).await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({ "connector": loaded.view })),
    ))
}

#[derive(Debug, Deserialize)]
struct UpdateConnectorIn {
    name: Option<String>,
    enabled: Option<bool>,
    config: Option<Value>,
    secrets: Option<HashMap<String, String>>,
}

async fn update_connector(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
    Json(body): Json<UpdateConnectorIn>,
) -> AppResult<Json<Value>> {
    user.require_permission("connectors:manage")?;
    let loaded = load_connector_row(&state, &id).await?;
    let existing = loaded.view;
    let mut existing_secrets = match loaded.secrets {
        Ok(map) => map,
        Err(_) => {
            if body.secrets.is_none() {
                return Err(AppError::Unprocessable(
                    "Connector secrets could not be decrypted; re-enter credentials to update"
                        .into(),
                ));
            }
            HashMap::new()
        }
    };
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
    let new_config = body.config.unwrap_or(existing.config);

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

    let loaded = load_connector_row(&state, &id).await?;
    Ok(Json(json!({ "connector": loaded.view })))
}

async fn delete_connector(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    user.require_permission("connectors:manage")?;
    let res = sqlx::query("DELETE FROM connectors WHERE id = ?")
        .bind(&id)
        .execute(&state.pool)
        .await?;
    if res.rows_affected() == 0 {
        return Err(AppError::NotFound("connector not found".into()));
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
    Ok(Json(json!({ "deleted": id })))
}

async fn test_connector(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    user.require_permission("connectors:manage")?;
    let loaded = load_connector_row(&state, &id).await?;
    let view = loaded.view;
    let secrets = match loaded.secrets {
        Ok(map) => map,
        Err(_) => {
            let msg = "Connector secrets could not be decrypted; re-enter credentials to recover";
            sqlx::query(
                "UPDATE connectors
                 SET last_tested_at = datetime('now'), last_test_ok = 0, last_test_message = ?, updated_at = datetime('now')
                 WHERE id = ?",
            )
            .bind(msg)
            .bind(&id)
            .execute(&state.pool)
            .await?;
            return Err(AppError::Unprocessable(msg.into()));
        }
    };
    let impl_conn = state
        .connectors
        .get(&view.kind)
        .ok_or_else(|| AppError::Internal("connector kind missing".into()))?;

    let result = impl_conn.health_check(&view.config, &secrets).await;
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

    let updated = load_connector_row(&state, &id).await?;
    Ok(Json(json!({ "result": result, "connector": updated.view })))
}

#[derive(Debug, Deserialize)]
struct DispatchIn {
    event: String,
    #[serde(default)]
    payload: Value,
}

async fn dispatch_connector(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
    Json(body): Json<DispatchIn>,
) -> AppResult<Json<Value>> {
    user.require_permission("connectors:manage")?;
    let loaded = load_connector_row(&state, &id).await?;
    let view = loaded.view;
    if !view.enabled {
        return Err(AppError::Conflict("Connector is disabled".into()));
    }
    let secrets = loaded.secrets.map_err(|_| {
        AppError::Unprocessable(
            "Connector secrets could not be decrypted; re-enter credentials to recover".into(),
        )
    })?;
    let impl_conn = state
        .connectors
        .get(&view.kind)
        .ok_or_else(|| AppError::Internal("connector kind missing".into()))?;
    let result = impl_conn
        .dispatch(&view.config, &secrets, &body.event, &body.payload)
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
    Ok(Json(json!({ "result": result })))
}
