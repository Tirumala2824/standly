use sqlx::{Row, SqlitePool};
use standly_domain::{
    AppError, AppResult, AuthUser, CheckInRequest, Commitment, EffectiveCommitmentStatus,
    SelfEmployeeProfile, SelfRecordResponse, TranscriptViewEvent, UpdateRow,
};

use crate::{db::audit_log, map_sqlx_err, updates::row_to_update};

async fn find_self_employee(
    pool: &SqlitePool,
    user: &AuthUser,
) -> AppResult<sqlx::sqlite::SqliteRow> {
    sqlx::query("SELECT * FROM employees WHERE lower(name) = lower(?)")
        .bind(&user.name)
        .fetch_optional(pool)
        .await
        .map_err(map_sqlx_err)?
        .ok_or_else(|| AppError::NotFound("No engineer record is linked to this account".into()))
}

pub async fn build_self_record(
    pool: &SqlitePool,
    user: &AuthUser,
    today: &str,
    exported_at: Option<String>,
) -> AppResult<SelfRecordResponse> {
    let emp = find_self_employee(pool, user).await?;
    let emp_id: i64 = emp.get("id");
    let skip_date: Option<String> = emp.get("skip_date");

    let updates = sqlx::query(
        "SELECT u.*, e.name AS employee_name, c.source AS call_source
         FROM updates u JOIN employees e ON e.id = u.employee_id
         LEFT JOIN calls c ON c.id = u.call_id
         WHERE u.employee_id = ? ORDER BY u.update_date DESC, u.id DESC",
    )
    .bind(emp_id)
    .fetch_all(pool)
    .await
    .map_err(map_sqlx_err)?
    .into_iter()
    .map(|r| row_to_update(&r))
    .collect();

    let commitments = sqlx::query(
        "SELECT c.*, e.name AS employee_name, u.update_date AS source_date
         FROM commitments c JOIN employees e ON e.id = c.employee_id
         LEFT JOIN updates u ON u.id = c.source_update_id
         WHERE c.employee_id = ? ORDER BY c.id",
    )
    .bind(emp_id)
    .fetch_all(pool)
    .await
    .map_err(map_sqlx_err)?
    .into_iter()
    .map(|c| {
        let status: String = c.get("status");
        let expected: Option<String> = c.get("expected_date");
        let reported_done = c.get::<i64, _>("reported_done") != 0;
        let verified = c.get::<i64, _>("verified") != 0;
        let effective_status = if (status == "open" || status == "in_progress")
            && expected.as_deref().map(|d| d < today).unwrap_or(false)
        {
            EffectiveCommitmentStatus::Delayed
        } else {
            match status.as_str() {
                "in_progress" => EffectiveCommitmentStatus::InProgress,
                "reported_done" => EffectiveCommitmentStatus::ReportedDone,
                "delayed" => EffectiveCommitmentStatus::Delayed,
                _ => EffectiveCommitmentStatus::Open,
            }
        };
        Commitment {
            id: c.get("id"),
            employee_id: emp_id,
            employee_name: c.get("employee_name"),
            description: c.get("description"),
            expected_date: expected,
            status,
            effective_status,
            reported_done,
            verified,
            verification_method: c.get("verification_method"),
            verified_by: c.get("verified_by"),
            verified_at: c.get("verified_at"),
            verification_label: None,
            blocker: c.get("blocker"),
            source_update_id: c.get("source_update_id"),
            source_date: c.get("source_date"),
            events: None,
        }
    })
    .collect();

    let transcript_views = sqlx::query(
        "SELECT a.actor, a.created_at, a.target_id AS call_id FROM audit_log a
         JOIN calls c ON CAST(a.target_id AS INTEGER) = c.id
         WHERE a.action = 'transcript_viewed' AND a.target_type = 'call' AND c.employee_id = ?
         ORDER BY a.id DESC",
    )
    .bind(emp_id)
    .fetch_all(pool)
    .await
    .map_err(map_sqlx_err)?
    .into_iter()
    .map(|v| TranscriptViewEvent {
        actor: v.get("actor"),
        created_at: v.get("created_at"),
        call_id: v.get("call_id"),
    })
    .collect();

    if exported_at.is_some() {
        let id_str = emp_id.to_string();
        audit_log(
            pool,
            &user.name,
            "data_exported",
            "employee",
            Some(&id_str),
            Some("self-service"),
        )
        .await;
    }

    Ok(SelfRecordResponse {
        employee: SelfEmployeeProfile {
            id: emp_id,
            name: emp.get("name"),
            role: emp.get("role"),
            consent: emp.get::<i64, _>("consent") != 0,
            calling_window_start: emp.get("calling_window_start"),
            calling_window_end: emp.get("calling_window_end"),
            timezone: emp.get("timezone"),
            language: emp.get("language"),
            skipping_today: skip_date.as_deref() == Some(today),
            skip_date,
        },
        updates,
        commitments,
        promises: vec![],
        transcript_views,
        never_stored: vec![
            "performance scores".into(),
            "ratings".into(),
            "sentiment".into(),
            "rankings".into(),
        ],
        exported_at,
    })
}

pub async fn submit_text_checkin(
    pool: &SqlitePool,
    user: &AuthUser,
    today: &str,
    body: CheckInRequest,
) -> AppResult<UpdateRow> {
    let emp = find_self_employee(pool, user).await?;
    let emp_id: i64 = emp.get("id");
    let emp_name: String = emp.get("name");

    let yesterday = body.yesterday_update.trim().to_string();
    let today_plan = body.today_plan.trim().to_string();
    if yesterday.is_empty() {
        return Err(AppError::Unprocessable(
            "yesterday_update is required".into(),
        ));
    }
    if today_plan.is_empty() {
        return Err(AppError::Unprocessable("today_plan is required".into()));
    }

    let blockers: Vec<String> = body
        .blockers
        .into_iter()
        .map(|b| b.trim().to_string())
        .filter(|b| !b.is_empty())
        .collect();

    let prev_status = body
        .previous_commitment_status
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("unknown");
    if !matches!(
        prev_status,
        "completed" | "partially_completed" | "not_completed" | "unknown"
    ) {
        return Err(AppError::Unprocessable(
            "previous_commitment_status must be completed, partially_completed, not_completed, or unknown".into(),
        ));
    }

    // Do not overwrite an existing completed standup update for today.
    let existing = sqlx::query(
        "SELECT id, extraction_method FROM updates WHERE employee_id = ? AND update_date = ? LIMIT 1",
    )
    .bind(emp_id)
    .bind(today)
    .fetch_optional(pool)
    .await
    .map_err(map_sqlx_err)?;
    if let Some(row) = existing {
        let existing_id: i64 = row.get("id");
        let method: String = row.get("extraction_method");
        let detail = if method == "text_checkin" {
            format!(
                "You already submitted a text check-in for today (update #{existing_id}). Edit it via PATCH /api/updates/{existing_id}."
            )
        } else {
            format!(
                "A completed voice standup update already exists for today (update #{existing_id}). Edit it via PATCH /api/updates/{existing_id}."
            )
        };
        return Err(AppError::Conflict(detail));
    }

    if let Some(cid) = body.call_id {
        let call_owner: Option<i64> =
            sqlx::query_scalar("SELECT employee_id FROM calls WHERE id = ?")
                .bind(cid)
                .fetch_optional(pool)
                .await
                .map_err(map_sqlx_err)?;
        match call_owner {
            None => return Err(AppError::NotFound(format!("call #{cid} not found"))),
            Some(owner_id) if owner_id != emp_id => {
                return Err(AppError::Forbidden(format!(
                    "Forbidden: call #{cid} does not belong to you"
                )));
            }
            Some(_) => {}
        }
    }

    let blockers_json = serde_json::to_string(&blockers).unwrap_or_else(|_| "[]".into());
    let res = sqlx::query(
        "INSERT INTO updates (
            employee_id, call_id, update_date, yesterday_update, previous_commitment_status,
            today_plan, blockers, dependencies, uncertain_dependencies, extraction_method
         ) VALUES (?, ?, ?, ?, ?, ?, ?, '[]', '[]', 'text_checkin')",
    )
    .bind(emp_id)
    .bind(body.call_id)
    .bind(today)
    .bind(&yesterday)
    .bind(prev_status)
    .bind(&today_plan)
    .bind(&blockers_json)
    .execute(pool)
    .await
    .map_err(map_sqlx_err)?;

    let update_id = res.last_insert_rowid();
    let uid_str = update_id.to_string();
    let detail = body
        .call_id
        .map(|cid| format!("self-service text check-in for call #{cid}"))
        .unwrap_or_else(|| "self-service text check-in".to_string());
    audit_log(
        pool,
        &user.name,
        "text_checkin_submitted",
        "update",
        Some(&uid_str),
        Some(&detail),
    )
    .await;

    Ok(UpdateRow {
        id: update_id,
        employee_id: emp_id,
        call_id: body.call_id,
        call_source: None,
        employee_name: emp_name,
        update_date: today.to_string(),
        yesterday_update: Some(yesterday),
        previous_commitment_status: prev_status.to_string(),
        today_plan: Some(today_plan),
        blockers,
        dependencies: vec![],
        uncertain_dependencies: vec![],
        notes: None,
        expected_date: None,
        extraction_method: "text_checkin".into(),
        corrected: false,
        created_at: None,
    })
}

pub async fn set_self_consent(
    pool: &SqlitePool,
    user: &AuthUser,
    consent: bool,
) -> AppResult<bool> {
    let emp = find_self_employee(pool, user).await?;
    let emp_id: i64 = emp.get("id");
    sqlx::query(
        "UPDATE employees SET consent = ?, consent_updated_at = datetime('now') WHERE id = ?",
    )
    .bind(if consent { 1 } else { 0 })
    .bind(emp_id)
    .execute(pool)
    .await
    .map_err(map_sqlx_err)?;

    let id_str = emp_id.to_string();
    audit_log(
        pool,
        &user.name,
        if consent {
            "consent_granted"
        } else {
            "consent_withdrawn"
        },
        "employee",
        Some(&id_str),
        Some("self-service"),
    )
    .await;
    Ok(consent)
}

pub async fn self_skip_today(pool: &SqlitePool, user: &AuthUser, today: &str) -> AppResult<String> {
    let emp = find_self_employee(pool, user).await?;
    let emp_id: i64 = emp.get("id");
    sqlx::query("UPDATE employees SET skip_date = ? WHERE id = ?")
        .bind(today)
        .bind(emp_id)
        .execute(pool)
        .await
        .map_err(map_sqlx_err)?;

    let id_str = emp_id.to_string();
    audit_log(
        pool,
        &user.name,
        "skip_today",
        "employee",
        Some(&id_str),
        Some("self-service"),
    )
    .await;
    Ok(today.to_string())
}

pub async fn request_self_deletion(pool: &SqlitePool, user: &AuthUser) -> AppResult<()> {
    let emp = find_self_employee(pool, user).await?;
    let emp_id: i64 = emp.get("id");
    let id_str = emp_id.to_string();
    audit_log(
        pool,
        &user.name,
        "deletion_requested",
        "employee",
        Some(&id_str),
        Some("self-service"),
    )
    .await;
    Ok(())
}
