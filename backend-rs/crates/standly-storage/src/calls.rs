use chrono::NaiveTime;
use sqlx::{Row, SqlitePool};
use standly_domain::{
    AppError, AppResult, AuthUser, CallCommitmentEvent, CallContext, CallContextCommitment,
    CallCorrectionSummary, CallDetail, CallInitiateResponse, CallRecord, CallSource,
    EffectivePromiseState, PromiseRow, PromiseState, UpdateRow, WebhookEventRow,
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

pub async fn build_call_context(pool: &SqlitePool, employee_id: i64) -> AppResult<CallContext> {
    let emp = sqlx::query("SELECT name, role, language FROM employees WHERE id = ?")
        .bind(employee_id)
        .fetch_optional(pool)
        .await
        .map_err(map_sqlx_err)?
        .ok_or_else(|| AppError::NotFound("employee not found".into()))?;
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

    Ok(CallContext {
        employee_name: emp.get("name"),
        role: emp.get("role"),
        language: emp.get("language"),
        previous_commitments,
        last_reported_blockers,
        scrum_questions: vec![
            "What did you complete yesterday?".into(),
            "What are you planning to work on today?".into(),
            "Are you facing any blockers?".into(),
        ],
        teammates_waiting_on_you: vec![],
        approved_follow_up_questions: vec![],
        updates_for_you: vec![],
        your_open_promises: vec![],
    })
}

pub async fn initiate_dry_run_call(
    pool: &SqlitePool,
    employee_id: i64,
    today: &str,
    now_ist: chrono::DateTime<chrono::FixedOffset>,
) -> AppResult<CallInitiateResponse> {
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

    let context = build_call_context(pool, employee_id).await?;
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
    Ok(CallInitiateResponse {
        call_id,
        execution_id: exec_id,
        status: status.to_string(),
        source,
        context,
    })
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

    let call = initiate_dry_run_call(pool, employee_id, today, now_ist).await?;
    let cid_str = call.call_id.to_string();
    audit_log(
        pool,
        &user.name,
        "call_initiated",
        "call",
        Some(&cid_str),
        Some("simulated"),
    )
    .await;

    Ok(call)
}

pub async fn get_update_for_call(pool: &SqlitePool, call_id: i64) -> AppResult<Option<UpdateRow>> {
    let row = sqlx::query(
        "SELECT u.*, e.name AS employee_name, c.source AS call_source
         FROM updates u JOIN employees e ON e.id = u.employee_id
         LEFT JOIN calls c ON c.id = u.call_id
         WHERE u.call_id = ? LIMIT 1",
    )
    .bind(call_id)
    .fetch_optional(pool)
    .await
    .map_err(map_sqlx_err)?;
    Ok(row.map(|u| row_to_update(&u)))
}

pub async fn list_calls(
    pool: &SqlitePool,
    user: &AuthUser,
    date: Option<&str>,
    today: &str,
) -> AppResult<Vec<CallRecord>> {
    let can_all = require_call_read(user)?;
    let rows = if let Some(day) = date {
        sqlx::query(
            "SELECT c.id, c.employee_id, e.name AS employee_name, c.execution_id, c.status, c.provider_status,
                    c.source, c.call_date, c.duration_seconds, c.error, c.processing_status, c.processing_error,
                    c.last_synced_at, c.updated_at, c.created_at, c.transcript_purged_at,
                    c.transcript IS NOT NULL AS has_transcript,
                    (SELECT u.id FROM updates u WHERE u.call_id = c.id LIMIT 1) AS update_id
             FROM calls c JOIN employees e ON e.id = c.employee_id
             WHERE c.call_date = ? ORDER BY c.id DESC",
        )
        .bind(day)
        .fetch_all(pool)
        .await
        .map_err(map_sqlx_err)?
    } else {
        sqlx::query(
            "SELECT c.id, c.employee_id, e.name AS employee_name, c.execution_id, c.status, c.provider_status,
                    c.source, c.call_date, c.duration_seconds, c.error, c.processing_status, c.processing_error,
                    c.last_synced_at, c.updated_at, c.created_at, c.transcript_purged_at,
                    c.transcript IS NOT NULL AS has_transcript,
                    (SELECT u.id FROM updates u WHERE u.call_id = c.id LIMIT 1) AS update_id
             FROM calls c JOIN employees e ON e.id = c.employee_id
             ORDER BY c.id DESC",
        )
        .fetch_all(pool)
        .await
        .map_err(map_sqlx_err)?
    };

    let allowed = if can_all {
        None
    } else {
        Some(rbac::build_directory(pool, user).await?.allowed_backend_ids)
    };

    let mut out = Vec::new();
    for r in rows {
        let eid: i64 = r.get("employee_id");
        if let Some(ref set) = allowed {
            if !set.contains(&eid) {
                continue;
            }
        }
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

    let update = get_update_for_call(pool, call_id).await?;
    let mut commitment_events: Vec<CallCommitmentEvent> = Vec::new();
    let mut promises: Vec<PromiseRow> = Vec::new();
    let mut corrections: Vec<CallCorrectionSummary> = Vec::new();

    if let Some(ref u) = update {
        let uid = u.id;
        let ce_rows = sqlx::query(
            "SELECT ce.*, c.description FROM commitment_events ce
             JOIN commitments c ON c.id = ce.commitment_id
             WHERE ce.source_update_id = ? ORDER BY ce.id",
        )
        .bind(uid)
        .fetch_all(pool)
        .await
        .map_err(map_sqlx_err)?;
        commitment_events = ce_rows
            .into_iter()
            .map(|e| CallCommitmentEvent {
                id: e.get("id"),
                status: e.get("status"),
                note: e.get("note"),
                source_update_id: e.get("source_update_id"),
                day: e.get("event_date"),
                actor: e.get("actor"),
                created_at: e.get("created_at"),
                description: e.get("description"),
            })
            .collect();

        let p_rows = sqlx::query(
            "SELECT p.*, o.name AS owner_name, b.name AS beneficiary_name FROM promises p
             JOIN employees o ON o.id = p.owner_id
             JOIN employees b ON b.id = p.beneficiary_id
             WHERE p.source_update_id = ? ORDER BY p.id",
        )
        .bind(uid)
        .fetch_all(pool)
        .await
        .map_err(map_sqlx_err)?;
        promises = p_rows
            .into_iter()
            .map(|p| {
                let st_s: String = p.get("state");
                let state = PromiseState::from_db(&st_s);
                let effective_state = match state {
                    PromiseState::Open => EffectivePromiseState::Open,
                    PromiseState::Delivered => EffectivePromiseState::Delivered,
                    PromiseState::Cancelled => EffectivePromiseState::Cancelled,
                };
                PromiseRow {
                    id: p.get("id"),
                    owner_id: p.get("owner_id"),
                    owner_name: p.get("owner_name"),
                    beneficiary_id: p.get("beneficiary_id"),
                    beneficiary_name: p.get("beneficiary_name"),
                    subject: p.get("subject"),
                    due_date: p.get("due_date"),
                    due_time: p.get("due_time"),
                    source_update_id: p.get("source_update_id"),
                    source_call_id: Some(call_id),
                    quote: p.get("quote"),
                    state,
                    effective_state,
                    created_date: p.get("created_date"),
                }
            })
            .collect();

        let corr_rows = sqlx::query("SELECT * FROM corrections WHERE update_id = ? ORDER BY id")
            .bind(uid)
            .fetch_all(pool)
            .await
            .map_err(map_sqlx_err)?;
        corrections = corr_rows
            .into_iter()
            .map(|c| CallCorrectionSummary {
                field: c.get("field"),
                old_value: c.get("old_value"),
                new_value: c.get("new_value"),
                corrected_by: c.get("corrected_by"),
                created_at: c.get("created_at"),
            })
            .collect();
    }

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
