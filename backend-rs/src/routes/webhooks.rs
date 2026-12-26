use axum::{body::Bytes, extract::State, http::HeaderMap, routing::post, Json, Router};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use standly_domain::{AppError, ExtractRequest, SkillExecuteRequest, WebhookResultResponse};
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

fn verify_webhook_auth(
    state: &AppState,
    headers: &HeaderMap,
    body: &[u8],
    secret_override: Option<&str>,
) -> bool {
    if secret_override.is_none() && !state.config.bolna_webhook_allowed_ips.is_empty() {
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
    let Some(secret) = secret_override.or(state.config.bolna_webhook_secret.as_deref()) else {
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

fn extract_duration(data: &Value) -> Option<f64> {
    let parse = |v: &Value| -> Option<f64> {
        if let Some(n) = v.as_f64() {
            return Some(n);
        }
        if let Some(s) = v.as_str() {
            return s.parse::<f64>().ok();
        }
        None
    };
    data.get("conversation_duration")
        .and_then(parse)
        .or_else(|| {
            data.get("telephony_data")
                .and_then(|t| t.get("duration"))
                .and_then(parse)
        })
}

async fn bolna_webhook(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> AppResult<Json<WebhookResultResponse>> {
    let result = ingest_webhook_event(&state, &headers, &body, None).await?;
    Ok(Json(WebhookResultResponse { result }))
}

pub async fn ingest_webhook_event(
    state: &AppState,
    headers: &HeaderMap,
    body: &[u8],
    secret_override: Option<&str>,
) -> AppResult<String> {
    if !verify_webhook_auth(state, headers, body, secret_override) {
        return Err(AppError::Unauthorized("invalid or missing webhook credentials".into()).into());
    }

    let payload: Value = serde_json::from_slice(body)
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
            h.update(body);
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
        return Ok("duplicate".into());
    }

    let Some(ref exec_id) = execution_id else {
        standly_storage::webhooks::set_webhook_result(&state.pool, &event_key, "unknown_call")
            .await;
        return Ok("unknown_call".into());
    };

    let Some(call) =
        standly_storage::webhooks::find_call_by_execution_id(&state.pool, exec_id).await?
    else {
        standly_storage::webhooks::set_webhook_result(&state.pool, &event_key, "unknown_call")
            .await;
        return Ok("unknown_call".into());
    };

    let call_date = call.call_date.unwrap_or_else(|| state.config.today_ist());
    let mut mapped_status = match raw_status.as_str() {
        "call-disconnected" => "disconnected",
        "in-progress" => "in_progress",
        "no-answer" => "no_answer",
        "completed" => "completed",
        "balance-low" | "canceled" | "cancelled" | "failed" | "stopped" | "error" => "failed",
        other => other,
    };

    let raw_transcript = data
        .get("transcript")
        .or_else(|| data.get("transcription"))
        .or_else(|| payload.get("transcript"))
        .and_then(|v| v.as_str());
    // Privacy guardrail: always redact PII before database storage and before calling ai-service.
    let redacted = raw_transcript.map(redact_pii);

    if mapped_status == "completed" {
        let answered_vm = data
            .get("answered_by_voice_mail")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let has_speech = redacted
            .as_deref()
            .is_some_and(standly_storage::webhooks::has_user_turn);
        if answered_vm || !has_speech {
            mapped_status = "no_response";
        }
    }

    let duration_seconds = extract_duration(data);

    standly_storage::webhooks::update_call_status(
        &state.pool,
        call.id,
        mapped_status,
        &raw_status,
        redacted.as_deref(),
        duration_seconds,
    )
    .await?;

    if mapped_status != "completed" || redacted.as_deref().unwrap_or("").trim().is_empty() {
        if matches!(
            mapped_status,
            "no_answer" | "busy" | "failed" | "no_response"
        ) {
            standly_storage::webhooks::mark_call_no_update(&state.pool, call.id).await;
        }
        standly_storage::webhooks::set_webhook_result(&state.pool, &event_key, "ignored").await;
        return Ok("ignored".into());
    }

    if standly_storage::webhooks::find_existing_update_for_call(&state.pool, call.id)
        .await?
        .is_some()
    {
        standly_storage::webhooks::set_webhook_result(&state.pool, &event_key, "already_processed")
            .await;
        return Ok("already_processed".into());
    }

    process_completed_call(
        state,
        call.id,
        call.employee_id,
        &call_date,
        redacted.as_deref().unwrap_or(""),
        data.get("extracted_data"),
    )
    .await?;

    standly_storage::webhooks::mark_call_processed(&state.pool, call.id).await?;
    standly_storage::webhooks::set_webhook_result(&state.pool, &event_key, "processed").await;

    Ok("processed".into())
}

pub async fn process_completed_call(
    state: &AppState,
    call_id: i64,
    employee_id: i64,
    call_date: &str,
    redacted_transcript: &str,
    extracted_data: Option<&Value>,
) -> AppResult<i64> {
    let ctx = standly_storage::webhooks::load_extraction_context(&state.pool, employee_id).await?;
    let extracted_data_map: Option<HashMap<String, Value>> = extracted_data
        .and_then(|v| v.as_object())
        .map(|m| m.iter().map(|(k, v)| (k.clone(), v.clone())).collect());

    // Delegate structured extraction to Python AI service; fallback to storing redacted text if unreachable.
    let extracted = state
        .ai
        .extract_standup(&ExtractRequest {
            transcript: redacted_transcript.to_string(),
            employee_name: ctx.employee_name.clone(),
            known_names: ctx.known_names,
            roster: Some(ctx.roster),
            aliases: Some(ctx.aliases),
            extracted_data: extracted_data_map,
            today: Some(call_date.to_string()),
        })
        .await
        .ok();

    let update_id = standly_storage::webhooks::insert_update_from_extraction(
        &state.pool,
        employee_id,
        call_id,
        call_date,
        extracted.as_ref().map(|e| (&e.update, e.method.as_str())),
        Some(redacted_transcript),
        "fallback",
    )
    .await?;

    let (ext_update_json, today_plan, expected_date) = if let Some(ref ext) = extracted {
        let u = &ext.update;
        (
            serde_json::to_value(u).unwrap_or_else(|_| json!({})),
            u.today_plan.clone(),
            u.expected_date.clone(),
        )
    } else {
        (
            json!({
                "employee_name": ctx.employee_name,
                "yesterday_update": redacted_transcript,
                "previous_commitment_status": "unknown",
                "today_plan": null,
                "blockers": [],
                "dependencies": [],
                "uncertain_dependencies": [],
                "expected_date": null,
                "notes": null,
            }),
            None,
            None,
        )
    };

    // 1. Run commitment-matching skill against earlier open/in_progress commitments.
    let open_commitments = standly_storage::webhooks::load_open_commitments_before(
        &state.pool,
        employee_id,
        call_date,
    )
    .await?;
    if !open_commitments.is_empty() {
        let mut input = HashMap::new();
        input.insert("open_commitments".into(), json!(open_commitments));
        input.insert("update".into(), ext_update_json.clone());
        if let Ok(cm_res) = state
            .ai
            .execute_skill(
                "commitment-matching",
                &SkillExecuteRequest {
                    input,
                    config: None,
                },
            )
            .await
        {
            standly_storage::webhooks::apply_commitment_matching(
                &state.pool,
                update_id,
                call_date,
                &cm_res.output,
            )
            .await?;
        }
    }

    // 2. Create a new commitment from today's plan unless an open/in_progress commitment already covers it.
    standly_storage::webhooks::maybe_create_commitment_from_plan(
        &state.pool,
        employee_id,
        update_id,
        call_date,
        today_plan.as_deref(),
        expected_date.as_deref(),
    )
    .await?;

    // 3. Run eta-broker skill to extract promises and propose human-approved ETA relays.
    let hist_updates =
        standly_storage::webhooks::load_historical_updates_up_to(&state.pool, call_date).await?;
    let mut broker_input = HashMap::new();
    broker_input.insert("employee_id".into(), json!(employee_id));
    broker_input.insert("update".into(), ext_update_json);
    broker_input.insert("update_date".into(), json!(call_date));
    broker_input.insert("roster".into(), Value::Object(ctx.roster_str_map));
    broker_input.insert("updates".into(), json!(hist_updates));

    if let Ok(broker_res) = state
        .ai
        .execute_skill(
            "eta-broker",
            &SkillExecuteRequest {
                input: broker_input,
                config: None,
            },
        )
        .await
    {
        standly_storage::webhooks::persist_eta_broker_promises(
            &state.pool,
            employee_id,
            &ctx.employee_name,
            update_id,
            call_date,
            &broker_res.output,
        )
        .await?;
    }

    Ok(update_id)
}
