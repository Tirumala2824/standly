use sqlx::{Row, SqlitePool};
use standly_domain::{
    AppError, AppResult, AuthUser, Commitment, CommitmentEvent, CommitmentStatusRequest,
    CommitmentStatusResponse, CommitmentVerifiedResponse, EffectiveCommitmentStatus,
};
use std::collections::HashSet;

use crate::{db::audit_log, map_sqlx_err, rbac};

const LEAD_PERM: &str = "commitments:verify";

pub async fn fetch_commitments(
    pool: &SqlitePool,
    as_of: &str,
    allowed_ids: &HashSet<i64>,
    filter_emp: Option<i64>,
    include_events: bool,
) -> AppResult<Vec<Commitment>> {
    if allowed_ids.is_empty() {
        return Ok(Vec::new());
    }

    let (emp_clause, emp_ids): (String, Vec<i64>) = if let Some(feid) = filter_emp {
        if !allowed_ids.contains(&feid) {
            return Ok(Vec::new());
        }
        ("c.employee_id = ?".to_string(), vec![feid])
    } else {
        let mut ids: Vec<i64> = allowed_ids.iter().copied().collect();
        ids.sort_unstable();
        let placeholders = vec!["?"; ids.len()].join(",");
        (format!("c.employee_id IN ({placeholders})"), ids)
    };

    let sql = format!(
        "SELECT c.*, e.name AS employee_name, u.update_date AS source_date
         FROM commitments c
         JOIN employees e ON e.id = c.employee_id
         LEFT JOIN updates u ON u.id = c.source_update_id
         WHERE (u.update_date IS NULL OR u.update_date <= ?)
           AND {emp_clause}
         ORDER BY c.employee_id, c.id"
    );
    let mut q = sqlx::query(&sql).bind(as_of);
    for id in &emp_ids {
        q = q.bind(*id);
    }
    let rows = q.fetch_all(pool).await.map_err(map_sqlx_err)?;

    let mut out = Vec::with_capacity(rows.len());
    for r in rows {
        let eid: i64 = r.get("employee_id");
        let cid: i64 = r.get("id");
        let status: String = r.get("status");
        let expected: Option<String> = r.get("expected_date");
        let reported_done = r.get::<i64, _>("reported_done") != 0;
        let verified = r.get::<i64, _>("verified") != 0;
        let effective_status = if (status == "open" || status == "in_progress")
            && expected.as_deref().map(|d| d < as_of).unwrap_or(false)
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
        let verification_label = if verified {
            Some("Lead verified".to_string())
        } else if reported_done {
            Some("Reported done · not verified".to_string())
        } else {
            None
        };

        let events = if include_events {
            Some(fetch_events_for_commitment(pool, cid).await?)
        } else {
            None
        };

        out.push(Commitment {
            id: cid,
            employee_id: eid,
            employee_name: r.get("employee_name"),
            description: r.get("description"),
            expected_date: expected,
            status,
            effective_status,
            reported_done,
            verified,
            verification_method: r.get("verification_method"),
            verified_by: r.get("verified_by"),
            verified_at: r.get("verified_at"),
            verification_label,
            blocker: r.get("blocker"),
            source_update_id: r.get("source_update_id"),
            source_date: r.get("source_date"),
            events,
        });
    }
    Ok(out)
}

async fn fetch_events_for_commitment(
    pool: &SqlitePool,
    commitment_id: i64,
) -> AppResult<Vec<CommitmentEvent>> {
    let rows = sqlx::query(
        "SELECT ce.*, COALESCE(ce.event_date, u.update_date) AS day
         FROM commitment_events ce LEFT JOIN updates u ON u.id = ce.source_update_id
         WHERE ce.commitment_id = ? ORDER BY ce.id",
    )
    .bind(commitment_id)
    .fetch_all(pool)
    .await
    .map_err(map_sqlx_err)?;

    Ok(rows
        .into_iter()
        .map(|e| CommitmentEvent {
            id: e.get("id"),
            commitment_id: Some(commitment_id),
            status: e.get("status"),
            note: e.get("note"),
            source_update_id: e.get("source_update_id"),
            day: e.get("day"),
            actor: e.get("actor"),
            created_at: e.get("created_at"),
        })
        .collect())
}

pub async fn list_commitments(
    pool: &SqlitePool,
    user: &AuthUser,
    as_of: &str,
    employee_id: Option<i64>,
    include_events: bool,
) -> AppResult<Vec<Commitment>> {
    let dir = rbac::build_directory(pool, user).await?;
    if let Some(eid) = employee_id {
        if !dir.allowed_backend_ids.contains(&eid) {
            return Err(AppError::Forbidden(format!(
                "Forbidden: role \"{}\" cannot view commitments for employee {eid}",
                user.role.label
            )));
        }
    }
    fetch_commitments(
        pool,
        as_of,
        &dir.allowed_backend_ids,
        employee_id,
        include_events,
    )
    .await
}

pub async fn commitment_events(
    pool: &SqlitePool,
    user: &AuthUser,
    commitment_id: i64,
) -> AppResult<Vec<CommitmentEvent>> {
    let emp_id: Option<i64> =
        sqlx::query_scalar("SELECT employee_id FROM commitments WHERE id = ?")
            .bind(commitment_id)
            .fetch_optional(pool)
            .await
            .map_err(map_sqlx_err)?;
    let dir = rbac::build_directory(pool, user).await?;
    if emp_id
        .map(|id| !dir.allowed_backend_ids.contains(&id))
        .unwrap_or(true)
    {
        return Err(AppError::NotFound("commitment not found".into()));
    }
    fetch_events_for_commitment(pool, commitment_id).await
}

pub async fn verify_commitment(
    pool: &SqlitePool,
    user: &AuthUser,
    commitment_id: i64,
    today: &str,
) -> AppResult<CommitmentVerifiedResponse> {
    user.require_permission(LEAD_PERM)?;
    let row = sqlx::query("SELECT employee_id, status FROM commitments WHERE id = ?")
        .bind(commitment_id)
        .fetch_optional(pool)
        .await
        .map_err(map_sqlx_err)?
        .ok_or_else(|| AppError::NotFound("commitment not found".into()))?;
    let dir = rbac::build_directory(pool, user).await?;
    let eid: i64 = row.get("employee_id");
    if !dir.allowed_backend_ids.contains(&eid) {
        return Err(AppError::NotFound("commitment not found".into()));
    }
    let status: String = row.get("status");
    if status != "reported_done" {
        return Err(AppError::Conflict(
            "only a commitment reported done can be verified".into(),
        ));
    }
    sqlx::query(
        "UPDATE commitments SET verified = 1, verification_method = 'lead', verified_by = ?, verified_at = datetime('now'), updated_at = datetime('now') WHERE id = ?",
    )
    .bind(&user.name)
    .bind(commitment_id)
    .execute(pool)
    .await
    .map_err(map_sqlx_err)?;

    sqlx::query(
        "INSERT INTO commitment_events (commitment_id, status, note, event_date, actor) VALUES (?, 'verified', ?, ?, ?)",
    )
    .bind(commitment_id)
    .bind(format!("verified by {}", user.name))
    .bind(today)
    .bind(&user.name)
    .execute(pool)
    .await
    .map_err(map_sqlx_err)?;

    let cid_s = commitment_id.to_string();
    audit_log(
        pool,
        &user.name,
        "commitment_verified",
        "commitment",
        Some(&cid_s),
        None,
    )
    .await;

    Ok(CommitmentVerifiedResponse {
        id: commitment_id,
        verified: true,
        verification_method: "lead".to_string(),
        verified_by: user.name.clone(),
    })
}

pub async fn correct_commitment_status(
    pool: &SqlitePool,
    user: &AuthUser,
    commitment_id: i64,
    today: &str,
    body: CommitmentStatusRequest,
) -> AppResult<CommitmentStatusResponse> {
    user.require_permission(LEAD_PERM)?;
    if !matches!(
        body.status.as_str(),
        "open" | "in_progress" | "reported_done"
    ) {
        return Err(AppError::Unprocessable(
            "status must be open, in_progress or reported_done".into(),
        ));
    }
    let row = sqlx::query("SELECT employee_id FROM commitments WHERE id = ?")
        .bind(commitment_id)
        .fetch_optional(pool)
        .await
        .map_err(map_sqlx_err)?
        .ok_or_else(|| AppError::NotFound("commitment not found".into()))?;
    let dir = rbac::build_directory(pool, user).await?;
    if !dir
        .allowed_backend_ids
        .contains(&row.get::<i64, _>("employee_id"))
    {
        return Err(AppError::NotFound("commitment not found".into()));
    }
    sqlx::query(
        "UPDATE commitments SET status = ?, reported_done = ?, verified = CASE WHEN ? = 'reported_done' THEN verified ELSE 0 END, updated_at = datetime('now') WHERE id = ?",
    )
    .bind(&body.status)
    .bind(if body.status == "reported_done" { 1 } else { 0 })
    .bind(&body.status)
    .bind(commitment_id)
    .execute(pool)
    .await
    .map_err(map_sqlx_err)?;

    sqlx::query(
        "INSERT INTO commitment_events (commitment_id, status, note, event_date, actor) VALUES (?, ?, ?, ?, ?)",
    )
    .bind(commitment_id)
    .bind(&body.status)
    .bind(
        body.note
            .unwrap_or_else(|| format!("corrected by {}", user.name)),
    )
    .bind(today)
    .bind(&user.name)
    .execute(pool)
    .await
    .map_err(map_sqlx_err)?;

    Ok(CommitmentStatusResponse {
        id: commitment_id,
        status: body.status,
    })
}
