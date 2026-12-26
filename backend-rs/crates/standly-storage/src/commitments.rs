use sqlx::{Row, SqlitePool};
use standly_domain::{
    AppError, AppResult, AuthUser, Commitment, CommitmentEvent, CommitmentStatusRequest,
    CommitmentStatusResponse, CommitmentVerifiedResponse, EffectiveCommitmentStatus,
};
use std::collections::{HashMap, HashSet};

use crate::{db::audit_log, map_sqlx_err, rbac};

const LEAD_PERM: &str = "commitments:verify";
const SQLITE_IN_CHUNK_SIZE: usize = 500;

pub async fn fetch_commitments(
    pool: &SqlitePool,
    as_of: &str,
    allowed_ids: &HashSet<i64>,
    filter_emp: Option<i64>,
    include_events: bool,
) -> AppResult<Vec<Commitment>> {
    let rows = sqlx::query(
        "SELECT c.*, e.name AS employee_name, u.update_date AS source_date
         FROM commitments c
         JOIN employees e ON e.id = c.employee_id
         LEFT JOIN updates u ON u.id = c.source_update_id
         WHERE (u.update_date IS NULL OR u.update_date <= ?)
         ORDER BY c.employee_id, c.id",
    )
    .bind(as_of)
    .fetch_all(pool)
    .await
    .map_err(map_sqlx_err)?;

    let mut out = Vec::new();
    for r in rows {
        let eid: i64 = r.get("employee_id");
        if !allowed_ids.contains(&eid) {
            continue;
        }
        if let Some(feid) = filter_emp {
            if eid != feid {
                continue;
            }
        }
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
            events: None,
        });
    }

    if include_events && !out.is_empty() {
        let cids: Vec<i64> = out.iter().map(|c| c.id).collect();
        let mut events_by_cid = fetch_events_for_commitments(pool, &cids).await?;
        for c in &mut out {
            c.events = Some(events_by_cid.remove(&c.id).unwrap_or_default());
        }
    }

    Ok(out)
}

fn row_to_commitment_event(e: &sqlx::sqlite::SqliteRow, commitment_id: i64) -> CommitmentEvent {
    CommitmentEvent {
        id: e.get("id"),
        commitment_id: Some(commitment_id),
        status: e.get("status"),
        note: e.get("note"),
        source_update_id: e.get("source_update_id"),
        day: e.get("day"),
        actor: e.get("actor"),
        created_at: e.get("created_at"),
    }
}

async fn fetch_events_for_commitments(
    pool: &SqlitePool,
    commitment_ids: &[i64],
) -> AppResult<HashMap<i64, Vec<CommitmentEvent>>> {
    let mut by_cid: HashMap<i64, Vec<CommitmentEvent>> = HashMap::new();
    for chunk in commitment_ids.chunks(SQLITE_IN_CHUNK_SIZE) {
        let placeholders = vec!["?"; chunk.len()].join(",");
        let sql = format!(
            "SELECT ce.*, COALESCE(ce.event_date, u.update_date) AS day
             FROM commitment_events ce
             LEFT JOIN updates u ON u.id = ce.source_update_id
             WHERE ce.commitment_id IN ({placeholders})
             ORDER BY ce.commitment_id, ce.id"
        );
        let mut q = sqlx::query(&sql);
        for cid in chunk {
            q = q.bind(*cid);
        }
        let rows = q.fetch_all(pool).await.map_err(map_sqlx_err)?;
        for e in rows {
            let cid: i64 = e.get("commitment_id");
            by_cid
                .entry(cid)
                .or_default()
                .push(row_to_commitment_event(&e, cid));
        }
    }
    Ok(by_cid)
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
        .iter()
        .map(|e| row_to_commitment_event(e, commitment_id))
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
