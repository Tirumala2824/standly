use chrono::{DateTime, Utc};
use sqlx::{Row, SqlitePool};
use standly_domain::{
    AppError, AppResult, AuthUser, Commitment, EffectiveCommitmentStatus, OooRangeResponse,
    SelfEmployeeProfile, SelfRecordResponse, SetOooRequest, SkipClearedResponse,
    TranscriptViewEvent, UpdateSelfPreferencesRequest,
};

use crate::{
    db::audit_log,
    map_sqlx_err,
    time::{is_date_in_ooo_range, today_in_tz},
    updates::row_to_update,
};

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

fn shape_self_profile(
    emp: &sqlx::sqlite::SqliteRow,
    now_utc: DateTime<Utc>,
) -> SelfEmployeeProfile {
    let timezone: String = emp.get("timezone");
    let local_today = today_in_tz(now_utc, &timezone);
    let skip_date: Option<String> = emp.get("skip_date");
    let ooo_start_date: Option<String> = emp.get("ooo_start_date");
    let ooo_end_date: Option<String> = emp.get("ooo_end_date");
    let out_of_office_today = is_date_in_ooo_range(
        &local_today,
        ooo_start_date.as_deref(),
        ooo_end_date.as_deref(),
    );
    SelfEmployeeProfile {
        id: emp.get("id"),
        name: emp.get("name"),
        role: emp.get("role"),
        consent: emp.get::<i64, _>("consent") != 0,
        calling_window_start: emp.get("calling_window_start"),
        calling_window_end: emp.get("calling_window_end"),
        timezone,
        language: emp.get("language"),
        skipping_today: skip_date.as_deref() == Some(local_today.as_str()),
        skip_date,
        ooo_start_date,
        ooo_end_date,
        out_of_office_today,
    }
}

pub async fn build_self_record(
    pool: &SqlitePool,
    user: &AuthUser,
    now_utc: DateTime<Utc>,
    exported_at: Option<String>,
) -> AppResult<SelfRecordResponse> {
    let emp = find_self_employee(pool, user).await?;
    let emp_id: i64 = emp.get("id");
    let timezone: String = emp.get("timezone");
    let local_today = today_in_tz(now_utc, &timezone);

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
            && expected
                .as_deref()
                .map(|d| d < local_today.as_str())
                .unwrap_or(false)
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
        employee: shape_self_profile(&emp, now_utc),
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

pub async fn self_skip_today(
    pool: &SqlitePool,
    user: &AuthUser,
    now_utc: DateTime<Utc>,
) -> AppResult<String> {
    let emp = find_self_employee(pool, user).await?;
    let emp_id: i64 = emp.get("id");
    let tz: String = emp.get("timezone");
    let local_today = today_in_tz(now_utc, &tz);
    sqlx::query("UPDATE employees SET skip_date = ? WHERE id = ?")
        .bind(&local_today)
        .bind(emp_id)
        .execute(pool)
        .await
        .map_err(map_sqlx_err)?;

    let id_str = emp_id.to_string();
    let detail = format!("self-service ({local_today})");
    audit_log(
        pool,
        &user.name,
        "skip_today",
        "employee",
        Some(&id_str),
        Some(&detail),
    )
    .await;
    Ok(local_today)
}

pub async fn self_unskip_today(
    pool: &SqlitePool,
    user: &AuthUser,
) -> AppResult<SkipClearedResponse> {
    let emp = find_self_employee(pool, user).await?;
    let emp_id: i64 = emp.get("id");
    sqlx::query("UPDATE employees SET skip_date = NULL WHERE id = ?")
        .bind(emp_id)
        .execute(pool)
        .await
        .map_err(map_sqlx_err)?;

    let id_str = emp_id.to_string();
    audit_log(
        pool,
        &user.name,
        "skip_today_undone",
        "employee",
        Some(&id_str),
        Some("self-service"),
    )
    .await;
    Ok(SkipClearedResponse {
        skip_date: None,
        skipping_today: false,
    })
}

pub async fn update_self_preferences(
    pool: &SqlitePool,
    user: &AuthUser,
    body: UpdateSelfPreferencesRequest,
    now_utc: DateTime<Utc>,
) -> AppResult<SelfEmployeeProfile> {
    body.validate()?;
    let emp = find_self_employee(pool, user).await?;
    let emp_id: i64 = emp.get("id");

    let mut changed = Vec::new();
    if let Some(ref start) = body.calling_window_start {
        let val = start.trim();
        sqlx::query("UPDATE employees SET calling_window_start = ? WHERE id = ?")
            .bind(val)
            .bind(emp_id)
            .execute(pool)
            .await
            .map_err(map_sqlx_err)?;
        changed.push(format!("calling_window_start={val}"));
    }
    if let Some(ref end) = body.calling_window_end {
        let val = end.trim();
        sqlx::query("UPDATE employees SET calling_window_end = ? WHERE id = ?")
            .bind(val)
            .bind(emp_id)
            .execute(pool)
            .await
            .map_err(map_sqlx_err)?;
        changed.push(format!("calling_window_end={val}"));
    }
    if let Some(ref tz) = body.timezone {
        let val = tz.trim();
        sqlx::query("UPDATE employees SET timezone = ? WHERE id = ?")
            .bind(val)
            .bind(emp_id)
            .execute(pool)
            .await
            .map_err(map_sqlx_err)?;
        changed.push(format!("timezone={val}"));
    }
    if let Some(ref lang) = body.language {
        let val = lang.trim();
        sqlx::query("UPDATE employees SET language = ? WHERE id = ?")
            .bind(val)
            .bind(emp_id)
            .execute(pool)
            .await
            .map_err(map_sqlx_err)?;
        changed.push(format!("language={val}"));
    }

    if !changed.is_empty() {
        let id_str = emp_id.to_string();
        let detail = changed.join(", ");
        audit_log(
            pool,
            &user.name,
            "preferences_updated",
            "employee",
            Some(&id_str),
            Some(&detail),
        )
        .await;
    }

    let updated = find_self_employee(pool, user).await?;
    Ok(shape_self_profile(&updated, now_utc))
}

pub async fn set_self_ooo(
    pool: &SqlitePool,
    user: &AuthUser,
    body: SetOooRequest,
    now_utc: DateTime<Utc>,
) -> AppResult<OooRangeResponse> {
    let (start_str, end_str) = body.validate()?;
    let emp = find_self_employee(pool, user).await?;
    let emp_id: i64 = emp.get("id");
    let tz: String = emp.get("timezone");
    let local_today = today_in_tz(now_utc, &tz);

    sqlx::query("UPDATE employees SET ooo_start_date = ?, ooo_end_date = ? WHERE id = ?")
        .bind(&start_str)
        .bind(&end_str)
        .bind(emp_id)
        .execute(pool)
        .await
        .map_err(map_sqlx_err)?;

    let id_str = emp_id.to_string();
    let detail = format!("{start_str}..{end_str}");
    audit_log(
        pool,
        &user.name,
        "ooo_set",
        "employee",
        Some(&id_str),
        Some(&detail),
    )
    .await;

    let out_of_office_today = is_date_in_ooo_range(
        &local_today,
        Some(start_str.as_str()),
        Some(end_str.as_str()),
    );
    Ok(OooRangeResponse {
        ooo_start_date: Some(start_str),
        ooo_end_date: Some(end_str),
        out_of_office_today,
    })
}

pub async fn clear_self_ooo(pool: &SqlitePool, user: &AuthUser) -> AppResult<OooRangeResponse> {
    let emp = find_self_employee(pool, user).await?;
    let emp_id: i64 = emp.get("id");

    sqlx::query("UPDATE employees SET ooo_start_date = NULL, ooo_end_date = NULL WHERE id = ?")
        .bind(emp_id)
        .execute(pool)
        .await
        .map_err(map_sqlx_err)?;

    let id_str = emp_id.to_string();
    audit_log(
        pool,
        &user.name,
        "ooo_cleared",
        "employee",
        Some(&id_str),
        Some("self-service"),
    )
    .await;

    Ok(OooRangeResponse {
        ooo_start_date: None,
        ooo_end_date: None,
        out_of_office_today: false,
    })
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
