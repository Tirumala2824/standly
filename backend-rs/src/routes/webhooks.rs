use axum::{body::Bytes, extract::State, http::HeaderMap, routing::post, Json, Router};
use regex::Regex;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use sqlx::Row;
use std::collections::HashSet;
use std::sync::OnceLock;
use subtle::ConstantTimeEq;

use crate::connectors::builtins::sign_hmac;
use crate::db::propose_action;
use crate::error::{AppError, AppResult};
use crate::middleware::extract_client_ip;
use crate::seed::redact_pii;
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new().route("/api/webhooks/bolna", post(bolna_webhook))
}

static USER_TURN_RE: OnceLock<Regex> = OnceLock::new();
static ANY_TURN_RE: OnceLock<Regex> = OnceLock::new();

fn has_user_turn(transcript: &str) -> bool {
    let user_re = USER_TURN_RE.get_or_init(|| {
        Regex::new(r"(?im)^\s*(user|employee|engineer)\s*:\s*\S").expect("user turn regex")
    });
    if user_re.is_match(transcript) {
        return true;
    }
    let any_re = ANY_TURN_RE.get_or_init(|| {
        Regex::new(r"(?im)^\s*(user|employee|engineer|assistant|agent|standly|ai)\s*:")
            .expect("any turn regex")
    });
    !transcript.trim().is_empty() && !any_re.is_match(transcript)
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

fn token_set(text: &str) -> HashSet<String> {
    const STOP: &[&str] = &[
        "the",
        "and",
        "for",
        "with",
        "that",
        "this",
        "from",
        "will",
        "have",
        "been",
        "are",
        "was",
        "not",
        "but",
        "all",
        "can",
        "had",
        "her",
        "one",
        "our",
        "out",
        "you",
        "his",
        "they",
        "has",
        "its",
        "today",
        "yesterday",
        "still",
        "just",
        "some",
        "into",
        "more",
        "than",
        "then",
        "very",
        "also",
        "about",
        "going",
        "work",
        "working",
        "need",
        "needs",
    ];
    text.split(|c: char| !c.is_alphanumeric())
        .map(|w| w.to_lowercase())
        .filter(|w| w.len() >= 3 && !STOP.contains(&w.as_str()))
        .collect()
}

fn token_overlap(a: &HashSet<String>, b: &HashSet<String>) -> f64 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    let inter = a.intersection(b).count() as f64;
    let denom = a.len().min(b.len()) as f64;
    inter / denom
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
) -> AppResult<Json<Value>> {
    let result = ingest_webhook_event(&state, &headers, &body, None).await?;
    Ok(Json(json!({ "result": result })))
}

pub async fn ingest_webhook_event(
    state: &AppState,
    headers: &HeaderMap,
    body: &[u8],
    secret_override: Option<&str>,
) -> AppResult<String> {
    if !verify_webhook_auth(state, headers, body, secret_override) {
        return Err(AppError::Unauthorized(
            "invalid or missing webhook credentials".into(),
        ));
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

    let inserted = sqlx::query(
        "INSERT OR IGNORE INTO webhook_events (event_id, execution_id, provider_status) VALUES (?, ?, ?)",
    )
    .bind(&event_key)
    .bind(&execution_id)
    .bind(&raw_status)
    .execute(&state.pool)
    .await?;

    if inserted.rows_affected() == 0 {
        return Ok("duplicate".into());
    }

    let Some(ref exec_id) = execution_id else {
        let _ = sqlx::query("UPDATE webhook_events SET result = 'unknown_call' WHERE event_id = ?")
            .bind(&event_key)
            .execute(&state.pool)
            .await;
        return Ok("unknown_call".into());
    };

    let call = sqlx::query("SELECT id, employee_id, call_date FROM calls WHERE execution_id = ?")
        .bind(exec_id)
        .fetch_optional(&state.pool)
        .await?;
    let Some(call) = call else {
        let _ = sqlx::query("UPDATE webhook_events SET result = 'unknown_call' WHERE event_id = ?")
            .bind(&event_key)
            .execute(&state.pool)
            .await;
        return Ok("unknown_call".into());
    };

    let call_id: i64 = call.get("id");
    let employee_id: i64 = call.get("employee_id");
    let call_date: String = call
        .get::<Option<String>, _>("call_date")
        .unwrap_or_else(|| state.config.today_ist());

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
        let has_speech = redacted.as_deref().is_some_and(has_user_turn);
        if answered_vm || !has_speech {
            mapped_status = "no_response";
        }
    }

    let duration_seconds = extract_duration(data);

    sqlx::query(
        "UPDATE calls
         SET status = ?, provider_status = ?,
             transcript = COALESCE(?, transcript),
             duration_seconds = COALESCE(?, duration_seconds),
             updated_at = datetime('now')
         WHERE id = ?",
    )
    .bind(mapped_status)
    .bind(&raw_status)
    .bind(&redacted)
    .bind(duration_seconds)
    .bind(call_id)
    .execute(&state.pool)
    .await?;

    if mapped_status != "completed" || redacted.as_deref().unwrap_or("").trim().is_empty() {
        if matches!(
            mapped_status,
            "no_answer" | "busy" | "failed" | "no_response"
        ) {
            let _ = sqlx::query("UPDATE calls SET processing_status = 'no_update' WHERE id = ?")
                .bind(call_id)
                .execute(&state.pool)
                .await;
        }
        let _ = sqlx::query("UPDATE webhook_events SET result = 'ignored' WHERE event_id = ?")
            .bind(&event_key)
            .execute(&state.pool)
            .await;
        return Ok("ignored".into());
    }

    let existing_update: Option<i64> =
        sqlx::query_scalar("SELECT id FROM updates WHERE call_id = ? LIMIT 1")
            .bind(call_id)
            .fetch_optional(&state.pool)
            .await?;
    if existing_update.is_some() {
        let _ = sqlx::query(
            "UPDATE webhook_events SET result = 'already_processed' WHERE event_id = ?",
        )
        .bind(&event_key)
        .execute(&state.pool)
        .await;
        return Ok("already_processed".into());
    }

    process_completed_call(
        state,
        call_id,
        employee_id,
        &call_date,
        redacted.as_deref().unwrap_or(""),
        data.get("extracted_data"),
    )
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
    let emp_name: String = sqlx::query_scalar("SELECT name FROM employees WHERE id = ?")
        .bind(employee_id)
        .fetch_one(&state.pool)
        .await?;

    let emp_rows = sqlx::query("SELECT id, name FROM employees ORDER BY id")
        .fetch_all(&state.pool)
        .await?;
    let mut known_names: Vec<String> = Vec::with_capacity(emp_rows.len());
    let mut roster_map = serde_json::Map::new();
    for r in &emp_rows {
        let id: i64 = r.get("id");
        let name: String = r.get("name");
        known_names.push(name.clone());
        roster_map.insert(id.to_string(), json!(name));
    }

    let alias_rows = sqlx::query("SELECT alias, employee_id, speaker_id FROM person_aliases")
        .fetch_all(&state.pool)
        .await?;
    let aliases: Vec<Value> = alias_rows
        .into_iter()
        .map(|r| {
            json!([
                r.get::<String, _>("alias"),
                r.get::<i64, _>("employee_id"),
                r.get::<Option<i64>, _>("speaker_id"),
            ])
        })
        .collect();

    // Delegate structured extraction to Python AI service; fallback to storing redacted text if unreachable.
    let extracted = state
        .ai
        .extract_standup(json!({
            "transcript": redacted_transcript,
            "employee_name": emp_name,
            "known_names": known_names,
            "roster": roster_map,
            "aliases": aliases,
            "extracted_data": extracted_data,
            "today": call_date,
        }))
        .await
        .ok();

    let (
        yesterday,
        prev_status,
        today_plan,
        blockers_val,
        deps_val,
        uncertain_val,
        expected_date,
        notes,
        method,
    ) = if let Some(ext_resp) = extracted {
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
            u.get("blockers").cloned().unwrap_or_else(|| json!([])),
            u.get("dependencies").cloned().unwrap_or_else(|| json!([])),
            u.get("uncertain_dependencies")
                .cloned()
                .unwrap_or_else(|| json!([])),
            u.get("expected_date")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
            u.get("notes")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
            ext_resp
                .get("method")
                .and_then(|v| v.as_str())
                .unwrap_or("ai-service")
                .to_string(),
        )
    } else {
        (
            Some(redacted_transcript.to_string()),
            "unknown".to_string(),
            None,
            json!([]),
            json!([]),
            json!([]),
            None,
            None,
            "fallback".to_string(),
        )
    };

    let upd_res = sqlx::query(
        "INSERT INTO updates (employee_id, call_id, update_date, yesterday_update, previous_commitment_status,
                              today_plan, blockers, dependencies, uncertain_dependencies, expected_date, notes,
                              extraction_method)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(employee_id)
    .bind(call_id)
    .bind(call_date)
    .bind(&yesterday)
    .bind(&prev_status)
    .bind(&today_plan)
    .bind(serde_json::to_string(&blockers_val).unwrap_or_else(|_| "[]".into()))
    .bind(serde_json::to_string(&deps_val).unwrap_or_else(|_| "[]".into()))
    .bind(serde_json::to_string(&uncertain_val).unwrap_or_else(|_| "[]".into()))
    .bind(&expected_date)
    .bind(&notes)
    .bind(&method)
    .execute(&state.pool)
    .await?;
    let update_id = upd_res.last_insert_rowid();

    let ext_update_json = json!({
        "employee_name": emp_name,
        "yesterday_update": yesterday,
        "previous_commitment_status": prev_status,
        "today_plan": today_plan,
        "blockers": blockers_val,
        "dependencies": deps_val,
        "uncertain_dependencies": uncertain_val,
        "expected_date": expected_date,
        "notes": notes,
    });

    // 1. Run commitment-matching skill against earlier open/in_progress commitments.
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

        if let Ok(cm_res) = state
            .ai
            .execute_skill(
                "commitment-matching",
                json!({
                    "open_commitments": open_commitments,
                    "update": ext_update_json,
                }),
                None,
            )
            .await
        {
            if let Some(changed) = cm_res.pointer("/output/changed").and_then(|v| v.as_array()) {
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

            if let Some(note_arr) = cm_res.pointer("/output/notes").and_then(|v| v.as_array()) {
                for n in note_arr.iter().filter_map(|v| v.as_str()) {
                    sqlx::query(
                        "UPDATE updates
                         SET notes = CASE WHEN notes IS NULL OR notes = '' THEN ? ELSE notes || ' | ' || ? END
                         WHERE id = ?",
                    )
                    .bind(n)
                    .bind(n)
                    .bind(update_id)
                    .execute(&state.pool)
                    .await?;
                }
            }
        }
    }

    // 2. Create a new commitment from today's plan unless an open/in_progress commitment already covers it.
    if let Some(ref plan) = today_plan {
        if !plan.trim().is_empty() {
            let plan_toks = token_set(plan);
            let existing_descs: Vec<String> = sqlx::query_scalar(
                "SELECT description FROM commitments WHERE employee_id = ? AND status IN ('open', 'in_progress')",
            )
            .bind(employee_id)
            .fetch_all(&state.pool)
            .await?;

            let is_dup = existing_descs
                .iter()
                .any(|d| token_overlap(&plan_toks, &token_set(d)) >= 0.6);

            if !is_dup {
                let c_res = sqlx::query(
                    "INSERT INTO commitments (employee_id, source_update_id, description, expected_date, status)
                     VALUES (?, ?, ?, ?, 'open')",
                )
                .bind(employee_id)
                .bind(update_id)
                .bind(plan)
                .bind(&expected_date)
                .execute(&state.pool)
                .await?;
                let cid = c_res.last_insert_rowid();
                sqlx::query(
                    "INSERT INTO commitment_events (commitment_id, status, note, source_update_id, event_date, actor)
                     VALUES (?, 'open', 'created from today''s plan', ?, ?, 'standly')",
                )
                .bind(cid)
                .bind(update_id)
                .bind(call_date)
                .execute(&state.pool)
                .await?;
            }
        }
    }

    // 3. Run eta-broker skill to extract promises and propose human-approved ETA relays.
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

    if let Ok(broker_res) = state
        .ai
        .execute_skill(
            "eta-broker",
            json!({
                "employee_id": employee_id,
                "update": ext_update_json,
                "update_date": call_date,
                "roster": roster_map,
                "updates": hist_updates,
            }),
            None,
        )
        .await
    {
        if let Some(promises) = broker_res
            .pointer("/output/promises")
            .and_then(|v| v.as_array())
        {
            for p in promises {
                let Some(beneficiary_id) = p.get("beneficiary_id").and_then(|v| v.as_i64()) else {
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
                        .unwrap_or(&emp_name);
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

    Ok(update_id)
}
