use axum::{body::Bytes, extract::State, http::HeaderMap, routing::post, Json, Router};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use sqlx::Row;
use subtle::ConstantTimeEq;

use crate::connectors::builtins::sign_hmac;
use crate::error::{AppError, AppResult};
use crate::middleware::extract_client_ip;
use crate::seed::redact_pii;
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new().route("/api/webhooks/bolna", post(bolna_webhook))
}

fn verify_webhook_auth(state: &AppState, headers: &HeaderMap, body: &[u8]) -> bool {
    if !state.config.bolna_webhook_allowed_ips.is_empty() {
        let ip = extract_client_ip(headers, state.config.proxy_hops);
        if !state
            .config
            .bolna_webhook_allowed_ips
            .iter()
            .any(|a| a == &ip)
        {
            return false;
        }
    }
    let Some(secret) = state.config.bolna_webhook_secret.as_deref() else {
        return false;
    };

    if let Some(sig) = headers
        .get("x-standly-signature")
        .or_else(|| headers.get("x-bolna-signature"))
        .and_then(|v| v.to_str().ok())
    {
        let expected = sign_hmac(secret, body);
        let provided = sig.trim().strip_prefix("sha256=").unwrap_or(sig.trim());
        if expected.len() == provided.len()
            && bool::from(expected.as_bytes().ct_eq(provided.as_bytes()))
        {
            return true;
        }
    }

    if let Some(hdr) = headers
        .get("x-standly-webhook-secret")
        .and_then(|v| v.to_str().ok())
    {
        if secret.len() == hdr.len() && bool::from(secret.as_bytes().ct_eq(hdr.as_bytes())) {
            return true;
        }
    }

    false
}

async fn bolna_webhook(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> AppResult<Json<Value>> {
    if !verify_webhook_auth(&state, &headers, &body) {
        return Err(AppError::Unauthorized(
            "invalid or missing webhook credentials".into(),
        ));
    }

    let payload: Value = serde_json::from_slice(&body)
        .map_err(|_| AppError::Unauthorized("payload is not JSON".into()))?;
    let data = payload
        .get("data")
        .filter(|v| v.is_object())
        .unwrap_or(&payload);

    let execution_id = data
        .get("execution_id")
        .or_else(|| data.get("id"))
        .or_else(|| payload.get("execution_id"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let raw_status = data
        .get("status")
        .or_else(|| payload.get("status"))
        .and_then(|v| v.as_str())
        .unwrap_or("unknown")
        .to_lowercase();

    let event_key = payload
        .get("event_id")
        .or_else(|| data.get("event_id"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .or_else(|| execution_id.as_ref().map(|ex| format!("{ex}:{raw_status}")))
        .unwrap_or_else(|| {
            let mut h = Sha256::new();
            h.update(&body);
            hex::encode(h.finalize())
        });

    let inserted = sqlx::query(
        "INSERT OR IGNORE INTO webhook_events (event_id, execution_id, provider_status) VALUES (?, ?, ?)",
    )
    .bind(&event_key)
    .bind(&execution_id)
    .bind(&raw_status)
    .execute(&state.pool)
    .await?;

    if inserted.rows_affected() == 0 {
        return Ok(Json(json!({ "result": "duplicate" })));
    }

    let Some(ref exec_id) = execution_id else {
        let _ = sqlx::query("UPDATE webhook_events SET result = 'unknown_call' WHERE event_id = ?")
            .bind(&event_key)
            .execute(&state.pool)
            .await;
        return Ok(Json(json!({ "result": "unknown_call" })));
    };

    let call =
        sqlx::query("SELECT id, employee_id, call_date, status FROM calls WHERE execution_id = ?")
            .bind(exec_id)
            .fetch_optional(&state.pool)
            .await?;
    let Some(call) = call else {
        let _ = sqlx::query("UPDATE webhook_events SET result = 'unknown_call' WHERE event_id = ?")
            .bind(&event_key)
            .execute(&state.pool)
            .await;
        return Ok(Json(json!({ "result": "unknown_call" })));
    };

    let call_id: i64 = call.get("id");
    let employee_id: i64 = call.get("employee_id");
    let call_date: String = call
        .get::<Option<String>, _>("call_date")
        .unwrap_or_else(|| state.config.today_ist());
    let current_status: String = call.get("status");

    if crate::routes::calls::is_terminal_call_status(&current_status) {
        let _ = sqlx::query("UPDATE webhook_events SET result = 'ignored' WHERE event_id = ?")
            .bind(&event_key)
            .execute(&state.pool)
            .await;
        return Ok(Json(json!({ "result": "ignored" })));
    }

    let mapped_status = match raw_status.as_str() {
        "call-disconnected" => "disconnected",
        "in-progress" => "in_progress",
        "no-answer" => "no_answer",
        "completed" => "completed",
        "canceled" | "cancelled" | "stopped" => "cancelled",
        "balance-low" | "error" => "failed",
        other => other,
    };

    let raw_transcript = data
        .get("transcript")
        .or_else(|| payload.get("transcript"))
        .and_then(|v| v.as_str());
    let redacted = raw_transcript.map(redact_pii);

    sqlx::query(
        "UPDATE calls SET status = ?, provider_status = ?, transcript = COALESCE(?, transcript), updated_at = datetime('now') WHERE id = ?",
    )
    .bind(mapped_status)
    .bind(&raw_status)
    .bind(&redacted)
    .bind(call_id)
    .execute(&state.pool)
    .await?;

    if mapped_status != "completed" || redacted.as_deref().unwrap_or("").trim().is_empty() {
        if crate::routes::calls::is_terminal_call_status(mapped_status)
            && mapped_status != "completed"
        {
            let _ = sqlx::query("UPDATE calls SET processing_status = 'no_update' WHERE id = ?")
                .bind(call_id)
                .execute(&state.pool)
                .await;
        }
        let _ = sqlx::query("UPDATE webhook_events SET result = 'ignored' WHERE event_id = ?")
            .bind(&event_key)
            .execute(&state.pool)
            .await;
        return Ok(Json(json!({ "result": "ignored" })));
    }

    let emp_name: String = sqlx::query_scalar("SELECT name FROM employees WHERE id = ?")
        .bind(employee_id)
        .fetch_one(&state.pool)
        .await?;
    let roster: Vec<String> = sqlx::query_scalar("SELECT name FROM employees")
        .fetch_all(&state.pool)
        .await?;

    // Delegate structured extraction to Python AI service; fallback to storing redacted text if AI service is unavailable.
    let extracted = state
        .ai
        .extract_standup(json!({
            "transcript": redacted.as_deref().unwrap_or(""),
            "employee_name": emp_name,
            "known_names": roster,
            "extracted_data": data.get("extracted_data"),
            "today": call_date,
        }))
        .await
        .ok();

    let (yesterday, status, plan, blockers, deps, uncertain, method) =
        if let Some(ext_resp) = extracted {
            let u = ext_resp.get("update").cloned().unwrap_or_else(|| json!({}));
            (
                u.get("yesterday_update")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string()),
                u.get("previous_commitment_status")
                    .and_then(|v| v.as_str())
                    .unwrap_or("unknown")
                    .to_string(),
                u.get("today_plan")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string()),
                serde_json::to_string(u.get("blockers").unwrap_or(&json!([])))
                    .unwrap_or_else(|_| "[]".into()),
                serde_json::to_string(u.get("dependencies").unwrap_or(&json!([])))
                    .unwrap_or_else(|_| "[]".into()),
                serde_json::to_string(u.get("uncertain_dependencies").unwrap_or(&json!([])))
                    .unwrap_or_else(|_| "[]".into()),
                ext_resp
                    .get("method")
                    .and_then(|v| v.as_str())
                    .unwrap_or("ai-service")
                    .to_string(),
            )
        } else {
            (
                redacted.clone(),
                "unknown".to_string(),
                None,
                "[]".to_string(),
                "[]".to_string(),
                "[]".to_string(),
                "fallback".to_string(),
            )
        };

    sqlx::query(
        "INSERT INTO updates (employee_id, call_id, update_date, yesterday_update, previous_commitment_status, today_plan, blockers, dependencies, uncertain_dependencies, extraction_method)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(employee_id)
    .bind(call_id)
    .bind(&call_date)
    .bind(yesterday)
    .bind(status)
    .bind(plan)
    .bind(blockers)
    .bind(deps)
    .bind(uncertain)
    .bind(method)
    .execute(&state.pool)
    .await?;

    sqlx::query(
        "UPDATE calls SET processing_status = 'processed', processing_error = NULL WHERE id = ?",
    )
    .bind(call_id)
    .execute(&state.pool)
    .await?;
    sqlx::query("UPDATE webhook_events SET result = 'processed' WHERE event_id = ?")
        .bind(&event_key)
        .execute(&state.pool)
        .await?;

    Ok(Json(json!({ "result": "processed" })))
}
