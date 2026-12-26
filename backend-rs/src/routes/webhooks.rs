use axum::{
    body::Bytes,
    extract::{Path, State},
    http::HeaderMap,
    routing::post,
    Json, Router,
};
use serde_json::{json, Value};
use sqlx::Row;
use standly_domain::{AppError, ExtractRequest, SkillExecuteRequest, WebhookResultResponse};
use std::collections::HashMap;

use crate::connectors::builtins::resolve_webhook_voice_providers;
use crate::db::propose_action;
use crate::error::AppResult;
use crate::middleware::extract_client_ip;
use crate::seed::redact_pii;
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/webhooks/voice/:provider", post(voice_webhook))
        .route("/api/webhooks/bolna", post(bolna_webhook_alias))
}

async fn bolna_webhook_alias(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> AppResult<Json<WebhookResultResponse>> {
    handle_voice_webhook(state, "bolna".to_string(), headers, body).await
}

async fn voice_webhook(
    State(state): State<AppState>,
    Path(provider): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> AppResult<Json<WebhookResultResponse>> {
    handle_voice_webhook(state, provider, headers, body).await
}

pub struct WebhookEventMeta<'a> {
    pub event_id: &'a str,
    pub execution_id: Option<&'a str>,
    pub provider_status: &'a str,
}

pub struct CallExecutionInput<'a> {
    pub call_id: i64,
    pub employee_id: i64,
    pub call_date: &'a str,
    pub status: &'a str,
    pub provider_status: &'a str,
    pub raw_transcript: Option<&'a str>,
    pub duration_seconds: Option<f64>,
    pub error: Option<&'a str>,
    pub extracted_data: Option<&'a Value>,
    pub webhook_event: Option<WebhookEventMeta<'a>>,
}

/// Runs post-extraction `commitment-matching` and `eta-broker` skills and persists
/// commitment transitions/events, promises, and idempotent `relay_eta` action proposals.
pub async fn process_update_skills(
    state: &AppState,
    employee_id: i64,
    emp_name: &str,
    update_id: i64,
    call_date: &str,
    ext_update_json: &Value,
) -> AppResult<()> {
    let open_rows = sqlx::query(
        "SELECT c.id, c.status, c.description, c.blocker
         FROM commitments c
         JOIN updates u ON u.id = c.source_update_id
         WHERE c.employee_id = ? AND c.status IN ('open', 'in_progress') AND u.update_date < ?
         ORDER BY c.id",
    )
    .bind(employee_id)
    .bind(call_date)
    .fetch_all(&state.pool)
    .await?;

    if !open_rows.is_empty() {
        let open_commitments: Vec<Value> = open_rows
            .iter()
            .map(|r| {
                json!({
                    "id": r.get::<i64, _>("id"),
                    "status": r.get::<String, _>("status"),
                    "description": r.get::<String, _>("description"),
                    "blocker": r.get::<Option<String>, _>("blocker"),
                })
            })
            .collect();

        let mut cm_input = HashMap::new();
        cm_input.insert("open_commitments".into(), Value::Array(open_commitments));
        cm_input.insert("update".into(), ext_update_json.clone());

        match state
            .ai
            .execute_skill(
                "commitment-matching",
                &SkillExecuteRequest {
                    input: cm_input,
                    config: None,
                    context: None,
                },
            )
            .await
        {
            Ok(cm_res) => {
                if let Some(changed) = cm_res.output.get("changed").and_then(|v| v.as_array()) {
                    for ch in changed {
                        let Some(cid) = ch.get("commitment_id").and_then(|v| v.as_i64()) else {
                            continue;
                        };
                        let new_status = ch
                            .get("new_status")
                            .and_then(|v| v.as_str())
                            .unwrap_or("open");
                        let reported_done = ch
                            .get("reported_done")
                            .and_then(|v| v.as_bool())
                            .unwrap_or(false);
                        let blocker = ch.get("blocker").and_then(|v| v.as_str());
                        let cue = ch.get("cue").and_then(|v| v.as_str()).unwrap_or(new_status);
                        let clause = ch.get("clause").and_then(|v| v.as_str()).unwrap_or("");

                        sqlx::query(
                            "UPDATE commitments
                             SET status = ?, reported_done = ?, blocker = ?, updated_at = datetime('now')
                             WHERE id = ?",
                        )
                        .bind(new_status)
                        .bind(if reported_done { 1 } else { 0 })
                        .bind(blocker)
                        .bind(cid)
                        .execute(&state.pool)
                        .await?;

                        let event_status = if cue == "blocked" {
                            "blocked"
                        } else {
                            new_status
                        };
                        let label = match cue {
                            "completed" => "reported done",
                            "blocked" => "blocked",
                            "in_progress" => "in progress",
                            "not_completed" => "not completed",
                            other => other,
                        };
                        let event_note = format!("{label}: \u{201c}{clause}\u{201d}");
                        sqlx::query(
                            "INSERT INTO commitment_events (commitment_id, status, note, source_update_id, event_date, actor)
                             VALUES (?, ?, ?, ?, ?, 'standly')",
                        )
                        .bind(cid)
                        .bind(event_status)
                        .bind(event_note)
                        .bind(update_id)
                        .bind(call_date)
                        .execute(&state.pool)
                        .await?;
                    }
                }
            }
            Err(err) => {
                tracing::warn!(
                    route = "process_update_skills",
                    skill = "commitment-matching",
                    update_id = update_id,
                    error = %err,
                    "ai-service commitment-matching failed"
                );
            }
        }
    }

    let emp_rows = sqlx::query("SELECT id, name FROM employees ORDER BY id")
        .fetch_all(&state.pool)
        .await?;
    let mut roster_map = serde_json::Map::new();
    for r in &emp_rows {
        let id: i64 = r.get("id");
        let name: String = r.get("name");
        roster_map.insert(id.to_string(), json!(name));
    }

    let hist_rows = sqlx::query(
        "SELECT id, employee_id, update_date, blockers, dependencies
         FROM updates WHERE update_date <= ? ORDER BY update_date, id",
    )
    .bind(call_date)
    .fetch_all(&state.pool)
    .await?;
    let hist_updates: Vec<Value> = hist_rows
        .into_iter()
        .map(|r| {
            let b: String = r.get("blockers");
            let d: String = r.get("dependencies");
            json!({
                "id": r.get::<i64, _>("id"),
                "employee_id": r.get::<i64, _>("employee_id"),
                "update_date": r.get::<String, _>("update_date"),
                "blockers": serde_json::from_str::<Value>(&b).unwrap_or_else(|_| json!([])),
                "dependencies": serde_json::from_str::<Value>(&d).unwrap_or_else(|_| json!([])),
            })
        })
        .collect();

    let mut broker_input = HashMap::new();
    broker_input.insert("employee_id".into(), json!(employee_id));
    broker_input.insert("update".into(), ext_update_json.clone());
    broker_input.insert("update_date".into(), json!(call_date));
    broker_input.insert("roster".into(), Value::Object(roster_map));
    broker_input.insert("updates".into(), Value::Array(hist_updates));

    match state
        .ai
        .execute_skill(
            "eta-broker",
            &SkillExecuteRequest {
                input: broker_input,
                config: None,
                context: None,
            },
        )
        .await
    {
        Ok(broker_res) => {
            if let Some(promises) = broker_res.output.get("promises").and_then(|v| v.as_array()) {
                for p in promises {
                    let Some(beneficiary_id) = p.get("beneficiary_id").and_then(|v| v.as_i64())
                    else {
                        continue;
                    };
                    let Some(subject) = p.get("subject").and_then(|v| v.as_str()) else {
                        continue;
                    };
                    let owner_id = p
                        .get("owner_id")
                        .and_then(|v| v.as_i64())
                        .unwrap_or(employee_id);
                    let due_date = p.get("due_date").and_then(|v| v.as_str());
                    let due_time = p.get("due_time").and_then(|v| v.as_str());
                    let quote = p.get("quote").and_then(|v| v.as_str());

                    let exists: Option<i64> = sqlx::query_scalar(
                        "SELECT id FROM promises
                         WHERE owner_id = ? AND beneficiary_id = ? AND subject = ? AND source_update_id = ?
                         LIMIT 1",
                    )
                    .bind(owner_id)
                    .bind(beneficiary_id)
                    .bind(subject)
                    .bind(update_id)
                    .fetch_optional(&state.pool)
                    .await?;
                    if exists.is_some() {
                        continue;
                    }

                    let p_res = sqlx::query(
                        "INSERT INTO promises (owner_id, beneficiary_id, subject, due_date, due_time,
                                               source_update_id, quote, created_date, updated_at)
                         VALUES (?, ?, ?, ?, ?, ?, ?, ?, datetime('now'))",
                    )
                    .bind(owner_id)
                    .bind(beneficiary_id)
                    .bind(subject)
                    .bind(due_date)
                    .bind(due_time)
                    .bind(update_id)
                    .bind(quote)
                    .bind(call_date)
                    .execute(&state.pool)
                    .await?;
                    let promise_id = p_res.last_insert_rowid();

                    if let Some(relay) = p.get("proposed_relay") {
                        let kind = relay
                            .get("kind")
                            .and_then(|v| v.as_str())
                            .unwrap_or("relay_eta");
                        let desc = relay
                            .get("description")
                            .and_then(|v| v.as_str())
                            .unwrap_or("Relay ETA to teammate");
                        let target_emp = relay
                            .get("target_employee_id")
                            .and_then(|v| v.as_i64())
                            .unwrap_or(beneficiary_id);
                        let message = relay
                            .get("message")
                            .and_then(|v| v.as_str())
                            .unwrap_or(desc);
                        let owner_name = p
                            .get("owner_name")
                            .and_then(|v| v.as_str())
                            .unwrap_or(emp_name);
                        let payload = json!({
                            "message": message,
                            "owner": owner_name,
                            "subject": subject,
                        });
                        let _ = propose_action(
                            &state.pool,
                            kind,
                            desc,
                            None,
                            Some(promise_id),
                            Some(target_emp),
                            &payload,
                            Some(call_date),
                        )
                        .await;
                    }
                }
            }
        }
        Err(err) => {
            tracing::warn!(
                route = "process_update_skills",
                skill = "eta-broker",
                update_id = update_id,
                error = %err,
                "ai-service eta-broker failed"
            );
        }
    }

    Ok(())
}

/// Shared execution ingestion for both webhook delivery and manual call sync.
/// Redacts PII before storing transcripts or calling AI extraction, runs AI extraction
/// outside any SQLite transaction, and commits `webhook_events`, `calls`, and `updates`
/// atomically in a single SQLite transaction.
pub async fn ingest_call_execution(
    state: &AppState,
    input: CallExecutionInput<'_>,
) -> AppResult<&'static str> {
    if let Some(ref ev) = input.webhook_event {
        if standly_storage::webhooks::has_finalized_webhook_event(&state.pool, ev.event_id).await? {
            return Ok("duplicate");
        }
    }

    let current_status: Option<String> =
        sqlx::query_scalar("SELECT status FROM calls WHERE id = ?")
            .bind(input.call_id)
            .fetch_optional(&state.pool)
            .await?;
    let is_cancelled = current_status.as_deref() == Some("cancelled");

    let redacted = input.raw_transcript.map(redact_pii);
    let should_extract = !is_cancelled
        && input.status == "completed"
        && !redacted.as_deref().unwrap_or("").trim().is_empty();

    let preflight_existing_updates: i64 = if should_extract {
        sqlx::query_scalar("SELECT COUNT(*) FROM updates WHERE call_id = ?")
            .bind(input.call_id)
            .fetch_one(&state.pool)
            .await?
    } else {
        0
    };

    // Run AI extraction completely outside any SQLite write transaction.
    let extracted_context = if should_extract && preflight_existing_updates == 0 {
        let (emp_name, roster) =
            standly_storage::webhooks::load_employee_and_roster(&state.pool, input.employee_id)
                .await?;
        let extracted_data: Option<HashMap<String, Value>> = input
            .extracted_data
            .and_then(|v| v.as_object())
            .map(|m| m.iter().map(|(k, v)| (k.clone(), v.clone())).collect());

        let extracted = match state
            .ai
            .extract_standup(&ExtractRequest {
                transcript: redacted.as_deref().unwrap_or("").to_string(),
                employee_name: emp_name.clone(),
                known_names: roster,
                roster: None,
                aliases: None,
                extracted_data,
                today: Some(input.call_date.to_string()),
            })
            .await
        {
            Ok(resp) => Some(resp),
            Err(err) => {
                tracing::warn!(
                    route = "/api/webhooks/bolna",
                    skill = "standup-extraction",
                    call_id = input.call_id,
                    error = %err,
                    "ai-service standup extraction failed; falling back to redacted transcript"
                );
                None
            }
        };
        Some((emp_name, extracted))
    } else {
        None
    };

    // Commit webhook_events, calls, and updates in one atomic SQLite transaction.
    let mut tx = state.pool.begin().await?;

    if let Some(ref ev) = input.webhook_event {
        let claimed = standly_storage::webhooks::record_finalized_webhook_event(
            &mut *tx,
            ev.event_id,
            ev.execution_id,
            ev.provider_status,
            "processing",
        )
        .await?;
        if !claimed {
            tx.rollback().await?;
            return Ok("duplicate");
        }
    }

    let tx_status: Option<String> = sqlx::query_scalar("SELECT status FROM calls WHERE id = ?")
        .bind(input.call_id)
        .fetch_optional(&mut *tx)
        .await?;
    if tx_status.as_deref() == Some("cancelled") {
        if let Some(ref ev) = input.webhook_event {
            standly_storage::webhooks::set_webhook_result_tx(&mut *tx, ev.event_id, "ignored")
                .await?;
        }
        tx.commit().await?;
        return Ok("ignored");
    }

    sqlx::query(
        "UPDATE calls
         SET status = ?,
             provider_status = ?,
             transcript = COALESCE(?, transcript),
             duration_seconds = COALESCE(?, duration_seconds),
             error = COALESCE(?, error),
             updated_at = datetime('now')
         WHERE id = ?",
    )
    .bind(input.status)
    .bind(input.provider_status)
    .bind(&redacted)
    .bind(input.duration_seconds)
    .bind(input.error)
    .bind(input.call_id)
    .execute(&mut *tx)
    .await?;

    if !should_extract {
        if crate::routes::calls::is_terminal_call_status(input.status)
            && input.status != "completed"
        {
            sqlx::query("UPDATE calls SET processing_status = 'no_update' WHERE id = ?")
                .bind(input.call_id)
                .execute(&mut *tx)
                .await?;
        }
        if let Some(ref ev) = input.webhook_event {
            standly_storage::webhooks::set_webhook_result_tx(&mut *tx, ev.event_id, "ignored")
                .await?;
        }
        tx.commit().await?;
        return Ok("ignored");
    }

    let existing_updates: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM updates WHERE call_id = ?")
            .bind(input.call_id)
            .fetch_one(&mut *tx)
            .await?;
    if existing_updates > 0 {
        standly_storage::webhooks::mark_call_processed(&mut *tx, input.call_id).await?;
        if let Some(ref ev) = input.webhook_event {
            standly_storage::webhooks::set_webhook_result_tx(&mut *tx, ev.event_id, "duplicate")
                .await?;
        }
        tx.commit().await?;
        return Ok("duplicate");
    }

    let (emp_name, extracted) = match extracted_context {
        Some(ctx) => ctx,
        None => {
            let emp_name: String = sqlx::query_scalar("SELECT name FROM employees WHERE id = ?")
                .bind(input.employee_id)
                .fetch_one(&mut *tx)
                .await?;
            (emp_name, None)
        }
    };

    let update_id = standly_storage::webhooks::insert_update_from_extraction(
        &mut *tx,
        input.employee_id,
        input.call_id,
        input.call_date,
        extracted.as_ref().map(|e| (&e.update, e.method.as_str())),
        redacted.as_deref(),
        "fallback",
    )
    .await?;

    standly_storage::webhooks::mark_call_processed(&mut *tx, input.call_id).await?;

    if let Some(ref ev) = input.webhook_event {
        standly_storage::webhooks::set_webhook_result_tx(&mut *tx, ev.event_id, "processed")
            .await?;
    }

    tx.commit().await?;

    let ext_update_json = extracted
        .as_ref()
        .and_then(|e| serde_json::to_value(&e.update).ok())
        .unwrap_or_else(|| {
            json!({
                "employee_name": emp_name,
                "yesterday_update": redacted,
                "previous_commitment_status": "unknown",
                "today_plan": null,
                "blockers": [],
                "dependencies": [],
                "uncertain_dependencies": [],
            })
        });
    process_update_skills(
        state,
        input.employee_id,
        &emp_name,
        update_id,
        input.call_date,
        &ext_update_json,
    )
    .await?;

    Ok("processed")
}

async fn handle_voice_webhook(
    state: AppState,
    provider_name: String,
    headers: HeaderMap,
    body: Bytes,
) -> AppResult<Json<WebhookResultResponse>> {
    let Some(candidates) = resolve_webhook_voice_providers(&state, &provider_name).await else {
        return Err(
            AppError::NotFound(format!("unknown voice provider '{}'", provider_name)).into(),
        );
    };

    let client_ip = extract_client_ip(&headers, state.config.proxy_hops);
    let authed_provider = candidates.into_iter().find(|p| {
        p.verify_webhook(
            &headers,
            &body,
            Some(client_ip.as_str()),
            &state.config.mode,
        )
    });

    let Some(voice_provider) = authed_provider else {
        return Err(AppError::Unauthorized("invalid or missing webhook credentials".into()).into());
    };

    let payload: Value = serde_json::from_slice(&body)
        .map_err(|_| AppError::BadRequest("payload is not valid JSON".into()))?;
    let event = voice_provider.normalize_webhook(&payload, &body);

    if standly_storage::webhooks::has_finalized_webhook_event(&state.pool, &event.event_id).await? {
        return Ok(Json(WebhookResultResponse {
            result: "duplicate".into(),
        }));
    }

    let Some(ref exec_id) = event.execution_id else {
        let inserted = standly_storage::webhooks::record_finalized_webhook_event(
            &state.pool,
            &event.event_id,
            None,
            &event.provider_status,
            "unknown_call",
        )
        .await?;
        return Ok(Json(WebhookResultResponse {
            result: if inserted {
                "unknown_call"
            } else {
                "duplicate"
            }
            .into(),
        }));
    };

    let Some(call) =
        standly_storage::webhooks::find_call_by_execution_id(&state.pool, exec_id).await?
    else {
        let inserted = standly_storage::webhooks::record_finalized_webhook_event(
            &state.pool,
            &event.event_id,
            Some(exec_id),
            &event.provider_status,
            "unknown_call",
        )
        .await?;
        return Ok(Json(WebhookResultResponse {
            result: if inserted {
                "unknown_call"
            } else {
                "duplicate"
            }
            .into(),
        }));
    };

    let call_date = call.call_date.unwrap_or_else(|| state.config.today_ist());

    let result = ingest_call_execution(
        &state,
        CallExecutionInput {
            call_id: call.id,
            employee_id: call.employee_id,
            call_date: &call_date,
            status: &event.status,
            provider_status: &event.provider_status,
            raw_transcript: event.transcript.as_deref(),
            duration_seconds: event.duration_seconds,
            error: event.error.as_deref(),
            extracted_data: event.extracted_data.as_ref(),
            webhook_event: Some(WebhookEventMeta {
                event_id: &event.event_id,
                execution_id: event.execution_id.as_deref(),
                provider_status: &event.provider_status,
            }),
        },
    )
    .await?;

    Ok(Json(WebhookResultResponse {
        result: result.into(),
    }))
}
