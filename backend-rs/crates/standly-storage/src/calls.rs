use std::collections::HashSet;

use chrono::NaiveTime;
use serde_json::{json, Value};
use sqlx::{QueryBuilder, Row, Sqlite, SqlitePool};
use standly_domain::{
    AppError, AppResult, AuthUser, CallCommitmentEvent, CallContext, CallContextCommitment,
    CallCorrectionSummary, CallCounts, CallDetail, CallInitiateResponse, CallRecord, CallSource,
    EffectivePromiseState, PromiseRow, PromiseState, WebhookEventRow,
};
use uuid::Uuid;

use crate::{db::audit_log, map_sqlx_err, rbac, updates::row_to_update};

pub fn require_call_read(user: &AuthUser) -> AppResult<bool> {
    let can_all = user.has_permission("calls:read_all");
    if !can_all && !user.has_permission("calls:read_own") {
        return Err(AppError::Forbidden(format!(
            "Forbidden: role \"{}\" lacks permission \"calls:read_all\" or \"calls:read_own\"",
            user.role.label
        )));
    }
    Ok(can_all)
}

fn check_calling_window(
    now_ist: chrono::DateTime<chrono::FixedOffset>,
    start: &str,
    end: &str,
    tz_name: &str,
) -> bool {
    let s = NaiveTime::parse_from_str(start, "%H:%M")
        .unwrap_or_else(|_| NaiveTime::from_hms_opt(10, 0, 0).unwrap());
    let e = NaiveTime::parse_from_str(end, "%H:%M")
        .unwrap_or_else(|_| NaiveTime::from_hms_opt(18, 0, 0).unwrap());
    let local_time = if let Ok(tz) = tz_name.parse::<chrono_tz::Tz>() {
        now_ist.with_timezone(&tz).time()
    } else {
        now_ist.time()
    };
    local_time >= s && local_time <= e
}

fn contains_mention(haystack: &str, needle: &str) -> bool {
    let h = haystack.to_lowercase();
    let n = needle.trim().to_lowercase();
    if n.is_empty() {
        return false;
    }
    let bytes = h.as_bytes();
    let mut start = 0;
    while let Some(pos) = h[start..].find(&n) {
        let abs = start + pos;
        let end = abs + n.len();
        let before_ok = abs == 0 || !bytes[abs - 1].is_ascii_alphanumeric();
        let after_ok = end == bytes.len() || !bytes[end].is_ascii_alphanumeric();
        if before_ok && after_ok {
            return true;
        }
        start = abs + 1;
    }
    false
}

pub async fn build_call_context(pool: &SqlitePool, employee_id: i64) -> AppResult<CallContext> {
    let ist = chrono::FixedOffset::east_opt(5 * 3600 + 30 * 60).unwrap();
    let today = chrono::Utc::now()
        .with_timezone(&ist)
        .format("%Y-%m-%d")
        .to_string();
    let (ctx, _) = build_call_context_with_actions(pool, employee_id, &today).await?;
    Ok(ctx)
}

pub async fn build_call_context_with_actions(
    pool: &SqlitePool,
    employee_id: i64,
    today: &str,
) -> AppResult<(CallContext, Vec<i64>)> {
    let emp = sqlx::query("SELECT name, role, language FROM employees WHERE id = ?")
        .bind(employee_id)
        .fetch_optional(pool)
        .await
        .map_err(map_sqlx_err)?
        .ok_or_else(|| AppError::NotFound("employee not found".into()))?;
    let emp_name: String = emp.get("name");
    let commitments = sqlx::query(
        "SELECT description, expected_date, status, blocker FROM commitments
         WHERE employee_id = ? AND status IN ('open', 'in_progress') ORDER BY id",
    )
    .bind(employee_id)
    .fetch_all(pool)
    .await
    .map_err(map_sqlx_err)?;

    let previous_commitments = commitments
        .into_iter()
        .map(|c| CallContextCommitment {
            description: c.get("description"),
            expected_date: c.get("expected_date"),
            status: c.get("status"),
            blocker: c.get("blocker"),
        })
        .collect();

    let last_reported_blockers: Vec<String> = sqlx::query_scalar::<_, String>(
        "SELECT blockers FROM updates WHERE employee_id = ? ORDER BY update_date DESC, id DESC LIMIT 1",
    )
    .bind(employee_id)
    .fetch_optional(pool)
    .await
    .map_err(map_sqlx_err)?
    .and_then(|s| serde_json::from_str(&s).ok())
    .unwrap_or_default();

    let promise_rows = sqlx::query(
        "SELECT p.subject, p.due_date, p.due_time, b.name AS beneficiary
         FROM promises p
         JOIN employees b ON b.id = p.beneficiary_id
         WHERE p.owner_id = ? AND p.state = 'open'
         ORDER BY p.id",
    )
    .bind(employee_id)
    .fetch_all(pool)
    .await
    .map_err(map_sqlx_err)?;
    let your_open_promises: Vec<Value> = promise_rows
        .into_iter()
        .map(|p| {
            let due_date: Option<String> = p.get("due_date");
            let due_time: Option<String> = p.get("due_time");
            let due = format!(
                "{} {}",
                due_date.unwrap_or_default(),
                due_time.unwrap_or_default()
            )
            .trim()
            .to_string();
            json!({
                "to": p.get::<String, _>("beneficiary"),
                "subject": p.get::<String, _>("subject"),
                "due": due,
            })
        })
        .collect();

    let action_rows = sqlx::query(
        "SELECT id, kind, description, payload
         FROM actions
         WHERE target_employee_id = ? AND state = 'approved'
         ORDER BY id",
    )
    .bind(employee_id)
    .fetch_all(pool)
    .await
    .map_err(map_sqlx_err)?;
    let mut approved_follow_up_questions: Vec<String> = Vec::new();
    let mut updates_for_you: Vec<Value> = Vec::new();
    let mut action_ids: Vec<i64> = Vec::new();
    for a in action_rows {
        let aid: i64 = a.get("id");
        let kind: String = a.get("kind");
        let description: String = a.get("description");
        let payload_s: String = a.get("payload");
        let payload: Value = serde_json::from_str(&payload_s).unwrap_or_else(|_| json!({}));
        match kind.as_str() {
            "follow_up_question" => {
                let q = payload
                    .get("question")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string())
                    .unwrap_or(description);
                approved_follow_up_questions.push(q);
                action_ids.push(aid);
            }
            "relay_eta" => {
                let msg = payload
                    .get("message")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string())
                    .unwrap_or(description);
                updates_for_you.push(Value::String(msg));
                action_ids.push(aid);
            }
            _ => {}
        }
    }

    let all_names: Vec<(i64, String)> = sqlx::query_as("SELECT id, name FROM employees")
        .fetch_all(pool)
        .await
        .map_err(map_sqlx_err)?;
    let aliases: Vec<String> =
        sqlx::query_scalar("SELECT alias FROM person_aliases WHERE employee_id = ?")
            .bind(employee_id)
            .fetch_all(pool)
            .await
            .unwrap_or_default();

    let mut match_terms: Vec<String> = vec![emp_name.clone()];
    if let Some(first) = emp_name.split_whitespace().next() {
        let first_lower = first.to_lowercase();
        let same_first_count = all_names
            .iter()
            .filter(|(_, n)| {
                n.split_whitespace()
                    .next()
                    .map(|f| f.eq_ignore_ascii_case(&first_lower))
                    .unwrap_or(false)
            })
            .count();
        if same_first_count == 1 && first.len() >= 2 {
            match_terms.push(first.to_string());
        }
    }
    for alias in aliases {
        if !alias.trim().is_empty() {
            match_terms.push(alias);
        }
    }

    let teammate_updates = sqlx::query(
        "SELECT u.employee_id, e.name AS employee_name, u.update_date, u.blockers, u.dependencies
         FROM updates u
         JOIN employees e ON e.id = u.employee_id
         WHERE u.employee_id != ? AND u.update_date <= ?
         ORDER BY u.update_date DESC, u.id DESC",
    )
    .bind(employee_id)
    .bind(today)
    .fetch_all(pool)
    .await
    .map_err(map_sqlx_err)?;

    let mut seen_teammates: HashSet<i64> = HashSet::new();
    let mut teammates_waiting_on_you: Vec<Value> = Vec::new();
    for u in teammate_updates {
        let tid: i64 = u.get("employee_id");
        if !seen_teammates.insert(tid) {
            continue;
        }
        let tname: String = u.get("employee_name");
        let udate: String = u.get("update_date");
        let blockers_s: String = u.get("blockers");
        let deps_s: String = u.get("dependencies");
        let blockers: Vec<String> = serde_json::from_str(&blockers_s).unwrap_or_default();
        let deps: Vec<String> = serde_json::from_str(&deps_s).unwrap_or_default();

        let matched_item = blockers
            .iter()
            .chain(deps.iter())
            .find(|item| match_terms.iter().any(|term| contains_mention(item, term)));

        if let Some(subject) = matched_item {
            teammates_waiting_on_you.push(json!({
                "name": tname,
                "waiting_for": subject,
                "since": udate,
            }));
        }
    }

    Ok((
        CallContext {
            employee_name: emp_name,
            role: emp.get("role"),
            language: emp.get("language"),
            previous_commitments,
            last_reported_blockers,
            scrum_questions: vec![
                "What did you complete yesterday?".into(),
                "What are you planning to work on today?".into(),
                "Are you facing any blockers?".into(),
            ],
            teammates_waiting_on_you,
            approved_follow_up_questions,
            updates_for_you,
            your_open_promises,
        },
        action_ids,
    ))
}

pub async fn initiate_call(
    pool: &SqlitePool,
    user: &AuthUser,
    employee_id: i64,
    today: &str,
    now_ist: chrono::DateTime<chrono::FixedOffset>,
) -> AppResult<CallInitiateResponse> {
    user.require_permission("calls:initiate")?;
    let dir = rbac::build_directory(pool, user).await?;
    if !dir.allowed_backend_ids.contains(&employee_id) {
        return Err(AppError::Forbidden(format!(
            "Forbidden: role \"{}\" cannot initiate calls for employee {employee_id}",
            user.role.label
        )));
    }

    let emp = sqlx::query("SELECT * FROM employees WHERE id = ?")
        .bind(employee_id)
        .fetch_optional(pool)
        .await
        .map_err(map_sqlx_err)?
        .ok_or_else(|| AppError::NotFound(format!("employee {employee_id} not found")))?;

    let consent: i64 = emp.get("consent");
    if consent == 0 {
        return Err(AppError::Conflict(
            "employee has not given consent to be called".into(),
        ));
    }
    let skip_date: Option<String> = emp.get("skip_date");
    if skip_date.as_deref() == Some(today) {
        return Err(AppError::Conflict(
            "employee asked to skip today's call".into(),
        ));
    }
    let cw_start: String = emp.get("calling_window_start");
    let cw_end: String = emp.get("calling_window_end");
    let tz: String = emp.get("timezone");
    if !check_calling_window(now_ist, &cw_start, &cw_end, &tz) {
        return Err(AppError::Conflict(format!(
            "outside calling window {cw_start}-{cw_end} ({tz})"
        )));
    }

    let (context, action_ids) = build_call_context_with_actions(pool, employee_id, today).await?;
    let exec_id = format!("dry-{}", &Uuid::new_v4().simple().to_string()[..12]);
    let status = "dry_run";
    let source = CallSource::Simulated;

    let res = sqlx::query(
        "INSERT INTO calls (employee_id, execution_id, status, source, call_date, updated_at)
         VALUES (?, ?, ?, 'simulated', ?, datetime('now'))",
    )
    .bind(employee_id)
    .bind(&exec_id)
    .bind(status)
    .bind(today)
    .execute(pool)
    .await
    .map_err(map_sqlx_err)?;

    let call_id = res.last_insert_rowid();
    for action_id in action_ids {
        let _ = sqlx::query(
            "UPDATE actions SET state = 'delivered', delivered_call_id = ? WHERE id = ? AND state = 'approved'",
        )
        .bind(call_id)
        .bind(action_id)
        .execute(pool)
        .await;
    }
    let cid_str = call_id.to_string();
    audit_log(
        pool,
        &user.name,
        "call_initiated",
        "call",
        Some(&cid_str),
        Some("simulated"),
    )
    .await;

    Ok(CallInitiateResponse {
        call_id,
        execution_id: exec_id,
        status: status.to_string(),
        source,
        provider: None,
        context,
    })
}

#[derive(Debug, Default, Clone)]
pub struct CallListFilter<'a> {
    pub date: Option<&'a str>,
    pub source: Option<&'a str>,
    pub status: Option<&'a str>,
    pub attention_only: bool,
    pub limit: Option<usize>,
}

fn push_allowed_employee_filter(qb: &mut QueryBuilder<'_, Sqlite>, allowed: &HashSet<i64>) {
    qb.push(" AND c.employee_id IN (");
    let mut separated = qb.separated(", ");
    for id in allowed {
        separated.push_bind(*id);
    }
    separated.push_unseparated(")");
}

pub async fn list_calls(
    pool: &SqlitePool,
    user: &AuthUser,
    date: Option<&str>,
    today: &str,
) -> AppResult<Vec<CallRecord>> {
    list_calls_filtered(
        pool,
        user,
        &CallListFilter {
            date,
            ..Default::default()
        },
        today,
    )
    .await
}

pub async fn list_calls_filtered(
    pool: &SqlitePool,
    user: &AuthUser,
    filter: &CallListFilter<'_>,
    today: &str,
) -> AppResult<Vec<CallRecord>> {
    let can_all = require_call_read(user)?;
    if filter.limit == Some(0) {
        return Ok(Vec::new());
    }

    let allowed = if can_all {
        None
    } else {
        let ids = rbac::build_directory(pool, user).await?.allowed_backend_ids;
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        Some(ids)
    };

    let mut qb: QueryBuilder<'_, Sqlite> = QueryBuilder::new(
        "SELECT c.id, c.employee_id, e.name AS employee_name, c.execution_id, c.status, c.provider_status,
                c.source, c.call_date, c.duration_seconds, c.error, c.processing_status, c.processing_error,
                c.last_synced_at, c.updated_at, c.created_at, c.transcript_purged_at,
                c.transcript IS NOT NULL AS has_transcript,
                (SELECT u.id FROM updates u WHERE u.call_id = c.id LIMIT 1) AS update_id
         FROM calls c JOIN employees e ON e.id = c.employee_id
         WHERE 1=1",
    );

    if let Some(ref set) = allowed {
        push_allowed_employee_filter(&mut qb, set);
    }

    if let Some(day) = filter.date.map(str::trim).filter(|s| !s.is_empty()) {
        qb.push(" AND c.call_date = ").push_bind(day.to_string());
    }

    if let Some(src) = filter
        .source
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "all")
    {
        match src {
            "live" => {
                qb.push(" AND c.source = 'live'");
            }
            "seed" => {
                qb.push(" AND c.source = 'seed'");
            }
            "simulated" => {
                qb.push(" AND c.source NOT IN ('live', 'seed')");
            }
            other => {
                qb.push(" AND c.source = ").push_bind(other.to_string());
            }
        }
    }

    if let Some(st) = filter.status.map(str::trim).filter(|s| !s.is_empty()) {
        qb.push(" AND c.status = ").push_bind(st.to_string());
    }

    if filter.attention_only {
        qb.push(
            " AND (c.processing_status = 'failed'
                   OR (c.status IN ('failed', 'no_answer', 'busy', 'no_response') AND c.call_date = ",
        )
        .push_bind(today.to_string())
        .push(
            ")
                   OR c.status IN ('queued', 'ringing', 'in_progress', 'disconnected', 'dry_run'))",
        );
    }

    qb.push(" ORDER BY c.id DESC");

    if let Some(limit) = filter.limit {
        qb.push(" LIMIT ").push_bind(limit as i64);
    }

    let rows = qb.build().fetch_all(pool).await.map_err(map_sqlx_err)?;

    let mut out = Vec::with_capacity(rows.len());
    for r in rows {
        let eid: i64 = r.get("employee_id");
        let status: String = r.get("status");
        let source_s: String = r.get("source");
        let call_date: Option<String> = r.get("call_date");
        let retry_eligible = matches!(
            status.as_str(),
            "failed" | "no_answer" | "busy" | "no_response"
        ) && call_date.as_deref() == Some(today);
        out.push(CallRecord {
            id: r.get("id"),
            employee_id: eid,
            employee_name: r.get("employee_name"),
            execution_id: r.get("execution_id"),
            status,
            provider_status: r.get("provider_status"),
            is_simulated: source_s != "live",
            source: CallSource::from_db(&source_s),
            call_date,
            duration_seconds: r.get("duration_seconds"),
            error: r.get("error"),
            processing_status: r.get("processing_status"),
            processing_error: r.get("processing_error"),
            last_synced_at: r.get("last_synced_at"),
            updated_at: r.get("updated_at"),
            created_at: r.get("created_at"),
            has_transcript: r.get::<i64, _>("has_transcript") != 0,
            transcript_purged_at: r.get("transcript_purged_at"),
            update_id: r.get("update_id"),
            retry_eligible: Some(retry_eligible),
            transcript: None,
        });
    }
    Ok(out)
}

pub async fn call_counts(
    pool: &SqlitePool,
    user: &AuthUser,
    date: Option<&str>,
    today: &str,
) -> AppResult<CallCounts> {
    let can_all = require_call_read(user)?;
    let allowed = if can_all {
        None
    } else {
        let ids = rbac::build_directory(pool, user).await?.allowed_backend_ids;
        if ids.is_empty() {
            return Ok(CallCounts {
                all: 0,
                live: 0,
                simulated: 0,
                seed: 0,
                attention: 0,
            });
        }
        Some(ids)
    };

    let mut qb: QueryBuilder<'_, Sqlite> = QueryBuilder::new(
        "SELECT COUNT(*) AS total,
                COALESCE(SUM(CASE WHEN c.source = 'live' THEN 1 ELSE 0 END), 0) AS live,
                COALESCE(SUM(CASE WHEN c.source = 'seed' THEN 1 ELSE 0 END), 0) AS seed,
                COALESCE(SUM(CASE WHEN c.source NOT IN ('live', 'seed') THEN 1 ELSE 0 END), 0) AS simulated,
                COALESCE(SUM(CASE WHEN (
                    c.processing_status = 'failed'
                    OR (c.status IN ('failed', 'no_answer', 'busy', 'no_response') AND c.call_date = ",
    );
    qb.push_bind(today.to_string()).push(
        ")
                    OR c.status IN ('queued', 'ringing', 'in_progress', 'disconnected', 'dry_run')
                ) THEN 1 ELSE 0 END), 0) AS attention
         FROM calls c
         WHERE 1=1",
    );

    if let Some(ref set) = allowed {
        push_allowed_employee_filter(&mut qb, set);
    }

    if let Some(day) = date.map(str::trim).filter(|s| !s.is_empty()) {
        qb.push(" AND c.call_date = ").push_bind(day.to_string());
    }

    let row = qb.build().fetch_one(pool).await.map_err(map_sqlx_err)?;
    Ok(CallCounts {
        all: row.get("total"),
        live: row.get("live"),
        simulated: row.get("simulated"),
        seed: row.get("seed"),
        attention: row.get("attention"),
    })
}

pub async fn get_call_detail(
    pool: &SqlitePool,
    user: &AuthUser,
    call_id: i64,
) -> AppResult<CallDetail> {
    let can_all = require_call_read(user)?;
    let r = sqlx::query(
        "SELECT c.*, e.name AS employee_name FROM calls c JOIN employees e ON e.id = c.employee_id WHERE c.id = ?",
    )
    .bind(call_id)
    .fetch_optional(pool)
    .await
    .map_err(map_sqlx_err)?
    .ok_or_else(|| AppError::NotFound("call not found".into()))?;

    let eid: i64 = r.get("employee_id");
    if !can_all {
        let dir = rbac::build_directory(pool, user).await?;
        if !dir.allowed_backend_ids.contains(&eid) {
            return Err(AppError::Forbidden(format!(
                "Forbidden: role \"{}\" cannot view call #{call_id}",
                user.role.label
            )));
        }
    }

    let transcript: Option<String> = r.get("transcript");
    if transcript.is_some() {
        let cid_str = call_id.to_string();
        audit_log(
            pool,
            &user.name,
            "transcript_viewed",
            "call",
            Some(&cid_str),
            None,
        )
        .await;
    }

    let update_row = sqlx::query(
        "SELECT u.*, e.name AS employee_name, c.source AS call_source
         FROM updates u JOIN employees e ON e.id = u.employee_id
         LEFT JOIN calls c ON c.id = u.call_id
         WHERE u.call_id = ? LIMIT 1",
    )
    .bind(call_id)
    .fetch_optional(pool)
    .await
    .map_err(map_sqlx_err)?;
    let update = update_row.map(|u| row_to_update(&u));

    let exec_id: Option<String> = r.get("execution_id");
    let webhook_events = if let Some(ref ex) = exec_id {
        sqlx::query(
            "SELECT event_id, provider_status, result, received_at FROM webhook_events WHERE execution_id = ? ORDER BY received_at",
        )
        .bind(ex)
        .fetch_all(pool)
        .await
        .map_err(map_sqlx_err)?
        .into_iter()
        .map(|w| WebhookEventRow {
            event_id: w.get("event_id"),
            provider_status: w.get("provider_status"),
            result: w.get("result"),
            received_at: w.get("received_at"),
        })
        .collect()
    } else {
        vec![]
    };

    let (commitment_events, promises, corrections) = if let Some(ref u) = update {
        let ce_rows = sqlx::query(
            "SELECT ce.id, ce.status, ce.note, ce.source_update_id, ce.event_date, ce.actor, ce.created_at, c.description
             FROM commitment_events ce
             JOIN commitments c ON c.id = ce.commitment_id
             WHERE ce.source_update_id = ? ORDER BY ce.id",
        )
        .bind(u.id)
        .fetch_all(pool)
        .await
        .map_err(map_sqlx_err)?;
        let ce = ce_rows
            .into_iter()
            .map(|r| CallCommitmentEvent {
                id: r.get("id"),
                status: r.get("status"),
                note: r.get("note"),
                source_update_id: r.get("source_update_id"),
                day: r.get("event_date"),
                actor: r.get("actor"),
                created_at: r.get("created_at"),
                description: r.get("description"),
            })
            .collect();

        let p_rows = sqlx::query(
            "SELECT p.*, o.name AS owner_name, b.name AS beneficiary_name
             FROM promises p
             JOIN employees o ON o.id = p.owner_id
             JOIN employees b ON b.id = p.beneficiary_id
             WHERE p.source_update_id = ? ORDER BY p.id",
        )
        .bind(u.id)
        .fetch_all(pool)
        .await
        .map_err(map_sqlx_err)?;
        let ps = p_rows
            .into_iter()
            .map(|r| {
                let state_s: String = r.get("state");
                let state = PromiseState::from_db(&state_s);
                let effective_state = match state {
                    PromiseState::Delivered => EffectivePromiseState::Delivered,
                    PromiseState::Cancelled => EffectivePromiseState::Cancelled,
                    PromiseState::Open => EffectivePromiseState::Open,
                };
                PromiseRow {
                    id: r.get("id"),
                    owner_id: r.get("owner_id"),
                    owner_name: r.get("owner_name"),
                    beneficiary_id: r.get("beneficiary_id"),
                    beneficiary_name: r.get("beneficiary_name"),
                    subject: r.get("subject"),
                    due_date: r.get("due_date"),
                    due_time: r.get("due_time"),
                    source_update_id: r.get("source_update_id"),
                    source_call_id: Some(call_id),
                    quote: r.get("quote"),
                    state,
                    effective_state,
                    created_date: r.get("created_date"),
                }
            })
            .collect();

        let corr_rows = sqlx::query(
            "SELECT field, old_value, new_value, corrected_by, created_at
             FROM corrections WHERE update_id = ? ORDER BY id",
        )
        .bind(u.id)
        .fetch_all(pool)
        .await
        .map_err(map_sqlx_err)?;
        let cs = corr_rows
            .into_iter()
            .map(|r| CallCorrectionSummary {
                field: r.get("field"),
                old_value: r.get("old_value"),
                new_value: r.get("new_value"),
                corrected_by: r.get("corrected_by"),
                created_at: r.get("created_at"),
            })
            .collect();

        (ce, ps, cs)
    } else {
        (vec![], vec![], vec![])
    };

    let source_s: String = r.get("source");
    let has_transcript = transcript.is_some();
    Ok(CallDetail {
        id: call_id,
        employee_id: eid,
        employee_name: r.get("employee_name"),
        execution_id: exec_id,
        status: r.get("status"),
        provider_status: r.get("provider_status"),
        is_simulated: source_s != "live",
        source: CallSource::from_db(&source_s),
        call_date: r.get("call_date"),
        duration_seconds: r.get("duration_seconds"),
        error: r.get("error"),
        processing_status: r.get("processing_status"),
        processing_error: r.get("processing_error"),
        last_synced_at: r.get("last_synced_at"),
        updated_at: r.get("updated_at"),
        created_at: r.get("created_at"),
        has_transcript,
        transcript_purged_at: r.get("transcript_purged_at"),
        transcript,
        update,
        commitment_events,
        promises,
        corrections,
        webhook_events,
    })
}
