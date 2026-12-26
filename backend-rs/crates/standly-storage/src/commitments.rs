use sqlx::{QueryBuilder, Row, Sqlite, SqlitePool};
use standly_domain::{
    AppError, AppResult, AuthUser, Commitment, CommitmentCounts, CommitmentEvent,
    CommitmentStatusRequest, CommitmentStatusResponse, CommitmentVerifiedResponse,
    EffectiveCommitmentStatus,
};
use std::collections::{HashMap, HashSet};

use crate::{db::audit_log, map_sqlx_err, rbac};

const LEAD_PERM: &str = "commitments:verify";

#[derive(Debug, Default, Clone)]
pub struct CommitmentListFilter<'a> {
    pub employee_id: Option<i64>,
    pub view: Option<&'a str>,
    pub q: Option<&'a str>,
    pub employee_names: Option<&'a [String]>,
    pub done_on: Option<&'a str>,
    pub blocked_only: bool,
    pub statuses: Option<&'a [String]>,
    pub sort: Option<&'a str>,
    pub limit: Option<usize>,
}

fn push_effective_status_expr(qb: &mut QueryBuilder<'_, Sqlite>, as_of: &str) {
    qb.push(
        "(CASE
            WHEN c.status IN ('open', 'in_progress') AND c.expected_date IS NOT NULL AND c.expected_date < ",
    )
    .push_bind(as_of.to_string())
    .push(
        " THEN 'delayed'
            WHEN c.status = 'in_progress' THEN 'in_progress'
            WHEN c.status = 'reported_done' THEN 'reported_done'
            WHEN c.status = 'delayed' THEN 'delayed'
            ELSE 'open'
          END)",
    );
}

fn push_allowed_ids_filter(qb: &mut QueryBuilder<'_, Sqlite>, allowed_ids: &HashSet<i64>) {
    qb.push(" AND c.employee_id IN (");
    let mut separated = qb.separated(", ");
    for id in allowed_ids {
        separated.push_bind(*id);
    }
    separated.push_unseparated(")");
}

pub async fn fetch_commitments(
    pool: &SqlitePool,
    as_of: &str,
    allowed_ids: &HashSet<i64>,
    filter_emp: Option<i64>,
    include_events: bool,
) -> AppResult<Vec<Commitment>> {
    fetch_commitments_filtered(
        pool,
        as_of,
        allowed_ids,
        &CommitmentListFilter {
            employee_id: filter_emp,
            ..Default::default()
        },
        include_events,
    )
    .await
}

pub async fn fetch_commitments_filtered(
    pool: &SqlitePool,
    as_of: &str,
    allowed_ids: &HashSet<i64>,
    filter: &CommitmentListFilter<'_>,
    include_events: bool,
) -> AppResult<Vec<Commitment>> {
    if allowed_ids.is_empty() || filter.limit == Some(0) {
        return Ok(Vec::new());
    }
    if let Some(feid) = filter.employee_id {
        if !allowed_ids.contains(&feid) {
            return Ok(Vec::new());
        }
    }

    let mut qb: QueryBuilder<'_, Sqlite> = QueryBuilder::new(
        "SELECT c.*, e.name AS employee_name, u.update_date AS source_date
         FROM commitments c
         JOIN employees e ON e.id = c.employee_id
         LEFT JOIN updates u ON u.id = c.source_update_id
         WHERE (u.update_date IS NULL OR u.update_date <= ",
    );
    qb.push_bind(as_of.to_string()).push(")");

    if let Some(feid) = filter.employee_id {
        qb.push(" AND c.employee_id = ").push_bind(feid);
    } else {
        push_allowed_ids_filter(&mut qb, allowed_ids);
    }

    if let Some(view) = filter.view.map(str::trim).filter(|s| !s.is_empty()) {
        match view {
            "active" => {
                qb.push(" AND c.status != 'reported_done'");
            }
            "awaiting" => {
                qb.push(" AND c.reported_done != 0 AND c.verified = 0");
            }
            _ => {}
        }
    }

    if let Some(q) = filter.q.map(str::trim).filter(|s| !s.is_empty()) {
        qb.push(" AND INSTR(LOWER(e.name || ' ' || c.description), LOWER(")
            .push_bind(q.to_string())
            .push(")) > 0");
    }

    if let Some(names) = filter.employee_names {
        if !names.is_empty() {
            qb.push(" AND e.name IN (");
            let mut separated = qb.separated(", ");
            for name in names {
                separated.push_bind(name.clone());
            }
            separated.push_unseparated(")");
        }
    }

    if let Some(day) = filter.done_on.map(str::trim).filter(|s| !s.is_empty()) {
        qb.push(
            " AND EXISTS (
                SELECT 1
                FROM commitment_events ce
                LEFT JOIN updates ceu ON ceu.id = ce.source_update_id
                WHERE ce.commitment_id = c.id
                  AND ce.status = 'reported_done'
                  AND COALESCE(ce.event_date, ceu.update_date) = ",
        )
        .push_bind(day.to_string())
        .push(")");
    }

    if filter.blocked_only {
        qb.push(" AND c.status != 'reported_done' AND c.blocker IS NOT NULL AND c.blocker != ''");
    }

    if let Some(statuses) = filter.statuses {
        if !statuses.is_empty() {
            qb.push(" AND ");
            push_effective_status_expr(&mut qb, as_of);
            qb.push(" IN (");
            let mut separated = qb.separated(", ");
            for st in statuses {
                separated.push_bind(st.clone());
            }
            separated.push_unseparated(")");
        }
    }

    if filter.sort == Some("events_desc") {
        qb.push(
            " ORDER BY (SELECT COUNT(*) FROM commitment_events ce WHERE ce.commitment_id = c.id) DESC,
                       LOWER(e.name) ASC, e.name ASC, c.id ASC",
        );
    } else {
        qb.push(" ORDER BY c.employee_id, c.id");
    }

    if let Some(limit) = filter.limit {
        qb.push(" LIMIT ").push_bind(limit as i64);
    }

    let rows = qb.build().fetch_all(pool).await.map_err(map_sqlx_err)?;

    let mut out = Vec::with_capacity(rows.len());
    let mut ids = Vec::with_capacity(rows.len());
    for r in rows {
        let eid: i64 = r.get("employee_id");
        let cid: i64 = r.get("id");
        ids.push(cid);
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

    if include_events && !ids.is_empty() {
        let mut events_by_cid = fetch_events_for_commitments(pool, &ids).await?;
        for c in &mut out {
            c.events = Some(events_by_cid.remove(&c.id).unwrap_or_default());
        }
    }

    Ok(out)
}

async fn fetch_events_for_commitments(
    pool: &SqlitePool,
    commitment_ids: &[i64],
) -> AppResult<HashMap<i64, Vec<CommitmentEvent>>> {
    if commitment_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let mut qb: QueryBuilder<'_, Sqlite> = QueryBuilder::new(
        "SELECT ce.*, COALESCE(ce.event_date, u.update_date) AS day
         FROM commitment_events ce LEFT JOIN updates u ON u.id = ce.source_update_id
         WHERE ce.commitment_id IN (",
    );
    let mut separated = qb.separated(", ");
    for id in commitment_ids {
        separated.push_bind(*id);
    }
    separated.push_unseparated(") ORDER BY ce.commitment_id, ce.id");

    let rows = qb.build().fetch_all(pool).await.map_err(map_sqlx_err)?;
    let mut map: HashMap<i64, Vec<CommitmentEvent>> = HashMap::new();
    for e in rows {
        let cid: i64 = e.get("commitment_id");
        map.entry(cid).or_default().push(CommitmentEvent {
            id: e.get("id"),
            commitment_id: Some(cid),
            status: e.get("status"),
            note: e.get("note"),
            source_update_id: e.get("source_update_id"),
            day: e.get("day"),
            actor: e.get("actor"),
            created_at: e.get("created_at"),
        });
    }
    Ok(map)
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
    list_commitments_filtered(
        pool,
        user,
        as_of,
        &CommitmentListFilter {
            employee_id,
            ..Default::default()
        },
        include_events,
    )
    .await
}

pub async fn list_commitments_filtered(
    pool: &SqlitePool,
    user: &AuthUser,
    as_of: &str,
    filter: &CommitmentListFilter<'_>,
    include_events: bool,
) -> AppResult<Vec<Commitment>> {
    let dir = rbac::build_directory(pool, user).await?;
    if let Some(eid) = filter.employee_id {
        if !dir.allowed_backend_ids.contains(&eid) {
            return Err(AppError::Forbidden(format!(
                "Forbidden: role \"{}\" cannot view commitments for employee {eid}",
                user.role.label
            )));
        }
    }
    fetch_commitments_filtered(
        pool,
        as_of,
        &dir.allowed_backend_ids,
        filter,
        include_events,
    )
    .await
}

pub async fn commitment_counts(
    pool: &SqlitePool,
    user: &AuthUser,
    as_of: &str,
    q: Option<&str>,
    view: Option<&str>,
) -> AppResult<CommitmentCounts> {
    let dir = rbac::build_directory(pool, user).await?;
    let trimmed_q = q.map(str::trim).filter(|s| !s.is_empty());
    if dir.allowed_backend_ids.is_empty() {
        return Ok(CommitmentCounts {
            active: 0,
            awaiting: 0,
            all: 0,
            matching: trimmed_q.map(|_| 0),
        });
    }

    let mut qb: QueryBuilder<'_, Sqlite> = QueryBuilder::new(
        "SELECT COUNT(*) AS total,
                COALESCE(SUM(CASE WHEN c.status != 'reported_done' THEN 1 ELSE 0 END), 0) AS active,
                COALESCE(SUM(CASE WHEN c.reported_done != 0 AND c.verified = 0 THEN 1 ELSE 0 END), 0) AS awaiting",
    );

    if let Some(query) = trimmed_q {
        qb.push(", COALESCE(SUM(CASE WHEN ");
        match view.map(str::trim).unwrap_or("active") {
            "all" => qb.push("1=1"),
            "awaiting" => qb.push("c.reported_done != 0 AND c.verified = 0"),
            _ => qb.push("c.status != 'reported_done'"),
        };
        qb.push(" AND INSTR(LOWER(e.name || ' ' || c.description), LOWER(")
            .push_bind(query.to_string())
            .push(")) > 0 THEN 1 ELSE 0 END), 0) AS matching");
    }

    qb.push(
        " FROM commitments c
          JOIN employees e ON e.id = c.employee_id
          LEFT JOIN updates u ON u.id = c.source_update_id
          WHERE (u.update_date IS NULL OR u.update_date <= ",
    )
    .push_bind(as_of.to_string())
    .push(")");

    push_allowed_ids_filter(&mut qb, &dir.allowed_backend_ids);

    let row = qb.build().fetch_one(pool).await.map_err(map_sqlx_err)?;
    Ok(CommitmentCounts {
        active: row.get("active"),
        awaiting: row.get("awaiting"),
        all: row.get("total"),
        matching: trimmed_q.map(|_| row.get("matching")),
    })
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
