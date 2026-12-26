use regex::Regex;
use serde_json::{json, Value};
use sqlx::{Row, SqlitePool};
use standly_domain::{AppResult, ExtractedUpdate};
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use crate::{db::propose_action, map_sqlx_err};

static USER_TURN_RE: OnceLock<Regex> = OnceLock::new();
static ANY_TURN_RE: OnceLock<Regex> = OnceLock::new();

pub fn has_user_turn(transcript: &str) -> bool {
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

pub struct WebhookCallRow {
    pub id: i64,
    pub employee_id: i64,
    pub call_date: Option<String>,
}

pub struct ExtractionContext {
    pub employee_name: String,
    pub known_names: Vec<String>,
    pub roster: HashMap<i64, String>,
    pub roster_str_map: serde_json::Map<String, Value>,
    pub aliases: Vec<(String, i64, Option<i64>)>,
}

pub async fn record_webhook_event(
    pool: &SqlitePool,
    event_key: &str,
    execution_id: Option<&str>,
    raw_status: &str,
) -> AppResult<bool> {
    let res = sqlx::query(
        "INSERT OR IGNORE INTO webhook_events (event_id, execution_id, provider_status) VALUES (?, ?, ?)",
    )
    .bind(event_key)
    .bind(execution_id)
    .bind(raw_status)
    .execute(pool)
    .await
    .map_err(map_sqlx_err)?;
    Ok(res.rows_affected() > 0)
}

pub async fn set_webhook_result(pool: &SqlitePool, event_key: &str, result: &str) {
    let _ = sqlx::query("UPDATE webhook_events SET result = ? WHERE event_id = ?")
        .bind(result)
        .bind(event_key)
        .execute(pool)
        .await;
}

pub async fn find_call_by_execution_id(
    pool: &SqlitePool,
    exec_id: &str,
) -> AppResult<Option<WebhookCallRow>> {
    let row = sqlx::query("SELECT id, employee_id, call_date FROM calls WHERE execution_id = ?")
        .bind(exec_id)
        .fetch_optional(pool)
        .await
        .map_err(map_sqlx_err)?;
    Ok(row.map(|r| WebhookCallRow {
        id: r.get("id"),
        employee_id: r.get("employee_id"),
        call_date: r.get("call_date"),
    }))
}

pub async fn update_call_status(
    pool: &SqlitePool,
    call_id: i64,
    mapped_status: &str,
    raw_status: &str,
    redacted: Option<&str>,
    duration_seconds: Option<f64>,
) -> AppResult<()> {
    sqlx::query(
        "UPDATE calls
         SET status = ?, provider_status = ?,
             transcript = COALESCE(?, transcript),
             duration_seconds = COALESCE(?, duration_seconds),
             updated_at = datetime('now')
         WHERE id = ?",
    )
    .bind(mapped_status)
    .bind(raw_status)
    .bind(redacted)
    .bind(duration_seconds)
    .bind(call_id)
    .execute(pool)
    .await
    .map_err(map_sqlx_err)?;
    Ok(())
}

pub async fn mark_call_no_update(pool: &SqlitePool, call_id: i64) {
    let _ = sqlx::query("UPDATE calls SET processing_status = 'no_update' WHERE id = ?")
        .bind(call_id)
        .execute(pool)
        .await;
}

pub async fn find_existing_update_for_call(
    pool: &SqlitePool,
    call_id: i64,
) -> AppResult<Option<i64>> {
    sqlx::query_scalar("SELECT id FROM updates WHERE call_id = ? LIMIT 1")
        .bind(call_id)
        .fetch_optional(pool)
        .await
        .map_err(map_sqlx_err)
}

pub async fn load_extraction_context(
    pool: &SqlitePool,
    employee_id: i64,
) -> AppResult<ExtractionContext> {
    let employee_name: String = sqlx::query_scalar("SELECT name FROM employees WHERE id = ?")
        .bind(employee_id)
        .fetch_one(pool)
        .await
        .map_err(map_sqlx_err)?;

    let emp_rows = sqlx::query("SELECT id, name FROM employees ORDER BY id")
        .fetch_all(pool)
        .await
        .map_err(map_sqlx_err)?;
    let mut known_names = Vec::with_capacity(emp_rows.len());
    let mut roster = HashMap::with_capacity(emp_rows.len());
    let mut roster_str_map = serde_json::Map::with_capacity(emp_rows.len());
    for r in &emp_rows {
        let id: i64 = r.get("id");
        let name: String = r.get("name");
        known_names.push(name.clone());
        roster.insert(id, name.clone());
        roster_str_map.insert(id.to_string(), json!(name));
    }

    let alias_rows = sqlx::query("SELECT alias, employee_id, speaker_id FROM person_aliases")
        .fetch_all(pool)
        .await
        .map_err(map_sqlx_err)?;
    let aliases = alias_rows
        .into_iter()
        .map(|r| {
            (
                r.get::<String, _>("alias"),
                r.get::<i64, _>("employee_id"),
                r.get::<Option<i64>, _>("speaker_id"),
            )
        })
        .collect();

    Ok(ExtractionContext {
        employee_name,
        known_names,
        roster,
        roster_str_map,
        aliases,
    })
}

pub async fn insert_update_from_extraction(
    pool: &SqlitePool,
    employee_id: i64,
    call_id: i64,
    call_date: &str,
    extracted: Option<(&ExtractedUpdate, &str)>,
    fallback_yesterday: Option<&str>,
    fallback_method: &str,
) -> AppResult<i64> {
    let (yesterday, status, plan, blockers, deps, uncertain, expected_date, notes, method) =
        if let Some((u, method)) = extracted {
            (
                u.yesterday_update.clone(),
                u.previous_commitment_status.as_str().to_string(),
                u.today_plan.clone(),
                serde_json::to_string(&u.blockers).unwrap_or_else(|_| "[]".into()),
                serde_json::to_string(&u.dependencies).unwrap_or_else(|_| "[]".into()),
                serde_json::to_string(&u.uncertain_dependencies).unwrap_or_else(|_| "[]".into()),
                u.expected_date.clone(),
                u.notes.clone(),
                method.to_string(),
            )
        } else {
            (
                fallback_yesterday.map(|s| s.to_string()),
                "unknown".to_string(),
                None,
                "[]".to_string(),
                "[]".to_string(),
                "[]".to_string(),
                None,
                None,
                fallback_method.to_string(),
            )
        };

    let res = sqlx::query(
        "INSERT INTO updates (employee_id, call_id, update_date, yesterday_update, previous_commitment_status,
                              today_plan, blockers, dependencies, uncertain_dependencies, expected_date, notes,
                              extraction_method)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(employee_id)
    .bind(call_id)
    .bind(call_date)
    .bind(yesterday)
    .bind(status)
    .bind(plan)
    .bind(blockers)
    .bind(deps)
    .bind(uncertain)
    .bind(expected_date)
    .bind(notes)
    .bind(method)
    .execute(pool)
    .await
    .map_err(map_sqlx_err)?;

    Ok(res.last_insert_rowid())
}

pub async fn load_open_commitments_before(
    pool: &SqlitePool,
    employee_id: i64,
    call_date: &str,
) -> AppResult<Vec<Value>> {
    let rows = sqlx::query(
        "SELECT c.id, c.status, c.description, c.blocker
         FROM commitments c
         JOIN updates u ON u.id = c.source_update_id
         WHERE c.employee_id = ? AND c.status IN ('open', 'in_progress') AND u.update_date < ?
         ORDER BY c.id",
    )
    .bind(employee_id)
    .bind(call_date)
    .fetch_all(pool)
    .await
    .map_err(map_sqlx_err)?;

    Ok(rows
        .into_iter()
        .map(|r| {
            json!({
                "id": r.get::<i64, _>("id"),
                "status": r.get::<String, _>("status"),
                "description": r.get::<String, _>("description"),
                "blocker": r.get::<Option<String>, _>("blocker"),
            })
        })
        .collect())
}

pub async fn apply_commitment_matching(
    pool: &SqlitePool,
    update_id: i64,
    call_date: &str,
    output: &HashMap<String, Value>,
) -> AppResult<()> {
    if let Some(changed) = output.get("changed").and_then(|v| v.as_array()) {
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
            .execute(pool)
            .await
            .map_err(map_sqlx_err)?;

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
            .execute(pool)
            .await
            .map_err(map_sqlx_err)?;
        }
    }

    if let Some(note_arr) = output.get("notes").and_then(|v| v.as_array()) {
        for n in note_arr.iter().filter_map(|v| v.as_str()) {
            sqlx::query(
                "UPDATE updates
                 SET notes = CASE WHEN notes IS NULL OR notes = '' THEN ? ELSE notes || ' | ' || ? END
                 WHERE id = ?",
            )
            .bind(n)
            .bind(n)
            .bind(update_id)
            .execute(pool)
            .await
            .map_err(map_sqlx_err)?;
        }
    }
    Ok(())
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

pub async fn maybe_create_commitment_from_plan(
    pool: &SqlitePool,
    employee_id: i64,
    update_id: i64,
    call_date: &str,
    today_plan: Option<&str>,
    expected_date: Option<&str>,
) -> AppResult<()> {
    let Some(plan) = today_plan else {
        return Ok(());
    };
    if plan.trim().is_empty() {
        return Ok(());
    }
    let plan_toks = token_set(plan);
    let existing_descs: Vec<String> = sqlx::query_scalar(
        "SELECT description FROM commitments WHERE employee_id = ? AND status IN ('open', 'in_progress')",
    )
    .bind(employee_id)
    .fetch_all(pool)
    .await
    .map_err(map_sqlx_err)?;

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
        .bind(expected_date)
        .execute(pool)
        .await
        .map_err(map_sqlx_err)?;
        let cid = c_res.last_insert_rowid();
        sqlx::query(
            "INSERT INTO commitment_events (commitment_id, status, note, source_update_id, event_date, actor)
             VALUES (?, 'open', 'created from today''s plan', ?, ?, 'standly')",
        )
        .bind(cid)
        .bind(update_id)
        .bind(call_date)
        .execute(pool)
        .await
        .map_err(map_sqlx_err)?;
    }
    Ok(())
}

pub async fn load_historical_updates_up_to(
    pool: &SqlitePool,
    call_date: &str,
) -> AppResult<Vec<Value>> {
    let rows = sqlx::query(
        "SELECT id, employee_id, update_date, blockers, dependencies
         FROM updates WHERE update_date <= ? ORDER BY update_date, id",
    )
    .bind(call_date)
    .fetch_all(pool)
    .await
    .map_err(map_sqlx_err)?;

    Ok(rows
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
        .collect())
}

pub async fn persist_eta_broker_promises(
    pool: &SqlitePool,
    employee_id: i64,
    emp_name: &str,
    update_id: i64,
    call_date: &str,
    output: &HashMap<String, Value>,
) -> AppResult<()> {
    let Some(promises) = output.get("promises").and_then(|v| v.as_array()) else {
        return Ok(());
    };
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
        .fetch_optional(pool)
        .await
        .map_err(map_sqlx_err)?;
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
        .execute(pool)
        .await
        .map_err(map_sqlx_err)?;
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
                pool,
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
    Ok(())
}

pub async fn mark_call_processed(pool: &SqlitePool, call_id: i64) -> AppResult<()> {
    sqlx::query(
        "UPDATE calls SET processing_status = 'processed', processing_error = NULL WHERE id = ?",
    )
    .bind(call_id)
    .execute(pool)
    .await
    .map_err(map_sqlx_err)?;
    Ok(())
}
