use axum::{body::Bytes, extract::State, http::HeaderMap, routing::post, Json, Router};
use serde_json::Value;
use sha2::{Digest, Sha256};
use standly_domain::{AppError, ExtractRequest, WebhookResultResponse};
use std::collections::HashMap;
use subtle::ConstantTimeEq;

use crate::connectors::builtins::sign_hmac;
use crate::error::AppResult;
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
) -> AppResult<Json<WebhookResultResponse>> {
    if !verify_webhook_auth(&state, &headers, &body) {
        return Err(AppError::Unauthorized("invalid or missing webhook credentials".into()).into());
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

    let inserted = standly_storage::webhooks::record_webhook_event(
        &state.pool,
        &event_key,
        execution_id.as_deref(),
        &raw_status,
    )
    .await?;
    if !inserted {
        return Ok(Json(WebhookResultResponse {
            result: "duplicate".into(),
        }));
    }

    let Some(ref exec_id) = execution_id else {
        standly_storage::webhooks::set_webhook_result(&state.pool, &event_key, "unknown_call")
            .await;
        return Ok(Json(WebhookResultResponse {
            result: "unknown_call".into(),
        }));
    };

    let Some(call) =
        standly_storage::webhooks::find_call_by_execution_id(&state.pool, exec_id).await?
    else {
        standly_storage::webhooks::set_webhook_result(&state.pool, &event_key, "unknown_call")
            .await;
        return Ok(Json(WebhookResultResponse {
            result: "unknown_call".into(),
        }));
    };

    if standly_storage::calls::is_terminal_call_status(&call.status) {
        standly_storage::webhooks::set_webhook_result(&state.pool, &event_key, "ignored").await;
        return Ok(Json(WebhookResultResponse {
            result: "ignored".into(),
        }));
    }

    let call_date = call.call_date.unwrap_or_else(|| state.config.today_ist());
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

    standly_storage::webhooks::update_call_status(
        &state.pool,
        call.id,
        mapped_status,
        &raw_status,
        redacted.as_deref(),
    )
    .await?;

    if mapped_status != "completed" || redacted.as_deref().unwrap_or("").trim().is_empty() {
        if standly_storage::calls::is_terminal_call_status(mapped_status)
            && mapped_status != "completed"
        {
            let _ = standly_storage::webhooks::mark_call_no_update(&state.pool, call.id).await;
        }
        standly_storage::webhooks::set_webhook_result(&state.pool, &event_key, "ignored").await;
        return Ok(Json(WebhookResultResponse {
            result: "ignored".into(),
        }));
    }

    let (emp_name, roster) =
        standly_storage::webhooks::load_employee_and_roster(&state.pool, call.employee_id).await?;
    let extracted_data: Option<HashMap<String, Value>> = data
        .get("extracted_data")
        .and_then(|v| v.as_object())
        .map(|m| m.iter().map(|(k, v)| (k.clone(), v.clone())).collect());

    let extracted = state
        .ai
        .extract_standup(&ExtractRequest {
            transcript: redacted.as_deref().unwrap_or("").to_string(),
            employee_name: emp_name,
            known_names: roster,
            roster: None,
            aliases: None,
            extracted_data,
            today: Some(call_date.clone()),
        })
        .await
        .ok();

    standly_storage::webhooks::insert_update_from_extraction(
        &state.pool,
        call.employee_id,
        call.id,
        &call_date,
        extracted.as_ref().map(|e| (&e.update, e.method.as_str())),
        redacted.as_deref(),
        "fallback",
    )
    .await?;

    standly_storage::webhooks::mark_call_processed(&state.pool, call.id).await?;
    standly_storage::webhooks::set_webhook_result(&state.pool, &event_key, "processed").await;

    Ok(Json(WebhookResultResponse {
        result: "processed".into(),
    }))
}
