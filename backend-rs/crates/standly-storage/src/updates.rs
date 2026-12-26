use serde_json::Value;
use sqlx::{Row, SqlitePool};
use standly_domain::{
    AppError, AppResult, AuthUser, UpdateCorrection, UpdateCorrectionRequest, UpdateRow,
};
use std::collections::{HashMap, HashSet};

use crate::{db::audit_log, map_sqlx_err, rbac};

const LEAD_PERM: &str = "commitments:verify";

pub struct AiUpdateRow {
    pub id: i64,
    pub employee_id: i64,
    pub employee_name: String,
    pub update_date: String,
    pub blockers: Vec<String>,
    pub dependencies: Vec<String>,
}

pub async fn list_updates(
    pool: &SqlitePool,
    user: &AuthUser,
    employee_id: Option<i64>,
    date: Option<&str>,
) -> AppResult<Vec<UpdateRow>> {
    let dir = rbac::build_directory(pool, user).await?;
    if let Some(eid) = employee_id {
        if !dir.allowed_backend_ids.contains(&eid) {
            return Err(AppError::Forbidden(format!(
                "Forbidden: role \"{}\" cannot read updates for employee {eid}",
                user.role.label
            )));
        }
    }

    let mut clauses: Vec<String> = Vec::new();
    let mut emp_ids: Vec<i64> = Vec::new();
    if let Some(eid) = employee_id {
        clauses.push("u.employee_id = ?".to_string());
        emp_ids.push(eid);
    } else {
        if dir.allowed_backend_ids.is_empty() {
            return Ok(Vec::new());
        }
        emp_ids = dir.allowed_backend_ids.into_iter().collect();
        emp_ids.sort_unstable();
        let placeholders = vec!["?"; emp_ids.len()].join(",");
        clauses.push(format!("u.employee_id IN ({placeholders})"));
    }
    if date.is_some() {
        clauses.push("u.update_date = ?".to_string());
    }

    let sql = format!(
        "SELECT u.*, e.name AS employee_name, c.source AS call_source
         FROM updates u JOIN employees e ON e.id = u.employee_id
         LEFT JOIN calls c ON c.id = u.call_id
         WHERE {}
         ORDER BY u.update_date DESC, u.id DESC",
        clauses.join(" AND ")
    );
    let mut q = sqlx::query(&sql);
    for id in &emp_ids {
        q = q.bind(*id);
    }
    if let Some(fdate) = date {
        q = q.bind(fdate);
    }
    let rows = q.fetch_all(pool).await.map_err(map_sqlx_err)?;

    Ok(rows.iter().map(row_to_update).collect())
}

pub async fn correct_update(
    pool: &SqlitePool,
    user: &AuthUser,
    update_id: i64,
    body: UpdateCorrectionRequest,
) -> AppResult<UpdateRow> {
    let row = sqlx::query(
        "SELECT u.*, e.name AS employee_name, c.source AS call_source
         FROM updates u JOIN employees e ON e.id = u.employee_id
         LEFT JOIN calls c ON c.id = u.call_id
         WHERE u.id = ?",
    )
    .bind(update_id)
    .fetch_optional(pool)
    .await
    .map_err(map_sqlx_err)?
    .ok_or_else(|| AppError::NotFound("update not found".into()))?;

    let emp_id: i64 = row.get("employee_id");
    let emp_name: String = row.get("employee_name");
    let own = emp_name.eq_ignore_ascii_case(&user.name);
    if !own {
        let dir = rbac::build_directory(pool, user).await?;
        if !user.has_permission(LEAD_PERM) || !dir.allowed_backend_ids.contains(&emp_id) {
            return Err(AppError::Forbidden(
                "Only the engineer or a Tech Lead in scope can correct this update".into(),
            ));
        }
    }

    let mut changed = false;
    if let Some(ref v) = body.yesterday_update {
        let old: Option<String> = row.get("yesterday_update");
        insert_correction(
            pool,
            update_id,
            "yesterday_update",
            old.as_deref(),
            v,
            &user.name,
        )
        .await?;
        sqlx::query("UPDATE updates SET yesterday_update = ?, corrected = 1 WHERE id = ?")
            .bind(v)
            .bind(update_id)
            .execute(pool)
            .await
            .map_err(map_sqlx_err)?;
        changed = true;
    }
    if let Some(ref v) = body.today_plan {
        let old: Option<String> = row.get("today_plan");
        insert_correction(pool, update_id, "today_plan", old.as_deref(), v, &user.name).await?;
        sqlx::query("UPDATE updates SET today_plan = ?, corrected = 1 WHERE id = ?")
            .bind(v)
            .bind(update_id)
            .execute(pool)
            .await
            .map_err(map_sqlx_err)?;
        changed = true;
    }
    if let Some(ref v) = body.blockers {
        let old: String = row.get("blockers");
        let new_s = serde_json::to_string(v).unwrap_or_else(|_| "[]".into());
        insert_correction(pool, update_id, "blockers", Some(&old), &new_s, &user.name).await?;
        sqlx::query("UPDATE updates SET blockers = ?, corrected = 1 WHERE id = ?")
            .bind(&new_s)
            .bind(update_id)
            .execute(pool)
            .await
            .map_err(map_sqlx_err)?;
        changed = true;
    }
    if let Some(ref v) = body.dependencies {
        let old: String = row.get("dependencies");
        let new_s = serde_json::to_string(v).unwrap_or_else(|_| "[]".into());
        insert_correction(
            pool,
            update_id,
            "dependencies",
            Some(&old),
            &new_s,
            &user.name,
        )
        .await?;
        sqlx::query("UPDATE updates SET dependencies = ?, corrected = 1 WHERE id = ?")
            .bind(&new_s)
            .bind(update_id)
            .execute(pool)
            .await
            .map_err(map_sqlx_err)?;
        changed = true;
    }
    if let Some(ref v) = body.uncertain_dependencies {
        let old: String = row.get("uncertain_dependencies");
        let new_s = serde_json::to_string(v).unwrap_or_else(|_| "[]".into());
        insert_correction(
            pool,
            update_id,
            "uncertain_dependencies",
            Some(&old),
            &new_s,
            &user.name,
        )
        .await?;
        sqlx::query("UPDATE updates SET uncertain_dependencies = ?, corrected = 1 WHERE id = ?")
            .bind(&new_s)
            .bind(update_id)
            .execute(pool)
            .await
            .map_err(map_sqlx_err)?;
        changed = true;
    }
    if let Some(ref v) = body.previous_commitment_status {
        let old: String = row.get("previous_commitment_status");
        insert_correction(
            pool,
            update_id,
            "previous_commitment_status",
            Some(&old),
            v,
            &user.name,
        )
        .await?;
        sqlx::query(
            "UPDATE updates SET previous_commitment_status = ?, corrected = 1 WHERE id = ?",
        )
        .bind(v)
        .bind(update_id)
        .execute(pool)
        .await
        .map_err(map_sqlx_err)?;
        changed = true;
    }

    if !changed {
        return Err(AppError::Unprocessable("nothing to correct".into()));
    }

    let uid_s = update_id.to_string();
    audit_log(
        pool,
        &user.name,
        "update_corrected",
        "update",
        Some(&uid_s),
        body.note.as_deref(),
    )
    .await;

    let updated = sqlx::query(
        "SELECT u.*, e.name AS employee_name, c.source AS call_source
         FROM updates u JOIN employees e ON e.id = u.employee_id
         LEFT JOIN calls c ON c.id = u.call_id
         WHERE u.id = ?",
    )
    .bind(update_id)
    .fetch_one(pool)
    .await
    .map_err(map_sqlx_err)?;

    Ok(row_to_update(&updated))
}

async fn insert_correction(
    pool: &SqlitePool,
    update_id: i64,
    field: &str,
    old_value: Option<&str>,
    new_value: &str,
    actor: &str,
) -> AppResult<()> {
    sqlx::query(
        "INSERT INTO corrections (update_id, field, old_value, new_value, corrected_by) VALUES (?, ?, ?, ?, ?)",
    )
    .bind(update_id)
    .bind(field)
    .bind(old_value)
    .bind(new_value)
    .bind(actor)
    .execute(pool)
    .await
    .map_err(map_sqlx_err)?;
    Ok(())
}

pub async fn update_corrections(
    pool: &SqlitePool,
    user: &AuthUser,
    update_id: i64,
) -> AppResult<Vec<UpdateCorrection>> {
    let emp_id: Option<i64> = sqlx::query_scalar("SELECT employee_id FROM updates WHERE id = ?")
        .bind(update_id)
        .fetch_optional(pool)
        .await
        .map_err(map_sqlx_err)?;
    let dir = rbac::build_directory(pool, user).await?;
    let Some(eid) = emp_id else {
        return Err(AppError::NotFound("update not found".into()));
    };
    if !dir.allowed_backend_ids.contains(&eid) {
        return Err(AppError::NotFound("update not found".into()));
    }
    let rows = sqlx::query("SELECT * FROM corrections WHERE update_id = ? ORDER BY id")
        .bind(update_id)
        .fetch_all(pool)
        .await
        .map_err(map_sqlx_err)?;

    Ok(rows
        .into_iter()
        .map(|r| UpdateCorrection {
            id: r.get("id"),
            update_id,
            field: r.get("field"),
            old_value: r.get("old_value"),
            new_value: r.get("new_value"),
            corrected_by: r.get("corrected_by"),
            created_at: r.get("created_at"),
        })
        .collect())
}

pub async fn list_updates_for_ai(
    pool: &SqlitePool,
    as_of: &str,
) -> AppResult<(Vec<Value>, HashMap<String, Value>)> {
    let cutoff = chrono::NaiveDate::parse_from_str(as_of, "%Y-%m-%d")
        .map(|d| {
            (d - chrono::Duration::days(3))
                .format("%Y-%m-%d")
                .to_string()
        })
        .unwrap_or_else(|_| as_of.to_string());

    // Preserve cross-team employee names for all employees with history <= as_of
    // so dependency-detection can resolve mentions to any teammate.
    let name_rows = sqlx::query(
        "SELECT e.id, e.name
         FROM employees e
         WHERE EXISTS (
             SELECT 1 FROM updates u WHERE u.employee_id = e.id AND u.update_date <= ?
         )",
    )
    .bind(as_of)
    .fetch_all(pool)
    .await
    .map_err(map_sqlx_err)?;

    let mut names_map: HashMap<String, Value> = HashMap::with_capacity(name_rows.len());
    for r in name_rows {
        let eid: i64 = r.get("id");
        let name: String = r.get("name");
        names_map.insert(eid.to_string(), serde_json::json!(name));
    }

    // Fetch only the single latest update per employee within [as_of - 3 days, as_of]
    // matching WINDOW_DAYS = 3 in ai-service/app/services/dependencies.py.
    let rows = sqlx::query(
        "SELECT u.id, u.employee_id, e.name AS employee_name, u.update_date, u.blockers, u.dependencies
         FROM employees e
         JOIN updates u ON u.id = (
             SELECT u2.id
             FROM updates u2
             WHERE u2.employee_id = e.id
               AND u2.update_date >= ?
               AND u2.update_date <= ?
             ORDER BY u2.update_date DESC, u2.id DESC
             LIMIT 1
         )
         ORDER BY u.update_date, u.id",
    )
    .bind(&cutoff)
    .bind(as_of)
    .fetch_all(pool)
    .await
    .map_err(map_sqlx_err)?;

    let mut updates_json = Vec::with_capacity(rows.len());
    for r in rows {
        let eid: i64 = r.get("employee_id");
        let name: String = r.get("employee_name");
        names_map.insert(eid.to_string(), serde_json::json!(name));
        let b: String = r.get("blockers");
        let d: String = r.get("dependencies");
        updates_json.push(serde_json::json!({
            "id": r.get::<i64, _>("id"),
            "employee_id": eid,
            "update_date": r.get::<String, _>("update_date"),
            "blockers": serde_json::from_str::<Vec<String>>(&b).unwrap_or_default(),
            "dependencies": serde_json::from_str::<Vec<String>>(&d).unwrap_or_default(),
        }));
    }
    Ok((updates_json, names_map))
}

pub async fn list_updates_for_blocker_clustering(
    pool: &SqlitePool,
    as_of: &str,
    allowed_ids: &HashSet<i64>,
) -> AppResult<(Vec<Value>, HashMap<String, Value>)> {
    if allowed_ids.is_empty() {
        return Ok((Vec::new(), HashMap::new()));
    }

    let mut ids: Vec<i64> = allowed_ids.iter().copied().collect();
    ids.sort_unstable();
    let placeholders = vec!["?"; ids.len()].join(",");

    let blocker_sql = format!(
        "SELECT u.id, u.employee_id, e.name AS employee_name, u.update_date, u.blockers
         FROM updates u
         JOIN employees e ON e.id = u.employee_id
         WHERE u.employee_id IN ({placeholders})
           AND u.update_date <= ?
           AND u.blockers != '[]'
           AND u.blockers != ''
         ORDER BY u.update_date, u.id"
    );
    let mut bq = sqlx::query(&blocker_sql);
    for id in &ids {
        bq = bq.bind(*id);
    }
    bq = bq.bind(as_of);
    let blocker_rows = bq.fetch_all(pool).await.map_err(map_sqlx_err)?;

    // Also include each scoped employee's latest update <= as_of so blocker-clustering
    // can determine `unresolved` status even when the latest update has no blockers.
    let latest_sql = format!(
        "SELECT u.id, u.employee_id, e.name AS employee_name, u.update_date, u.blockers
         FROM employees e
         JOIN updates u ON u.id = (
             SELECT u2.id
             FROM updates u2
             WHERE u2.employee_id = e.id AND u2.update_date <= ?
             ORDER BY u2.update_date DESC, u2.id DESC
             LIMIT 1
         )
         WHERE e.id IN ({placeholders})"
    );
    let mut lq = sqlx::query(&latest_sql).bind(as_of);
    for id in &ids {
        lq = lq.bind(*id);
    }
    let latest_rows = lq.fetch_all(pool).await.map_err(map_sqlx_err)?;

    let mut names_map: HashMap<String, Value> = HashMap::new();
    let mut seen_ids: HashSet<i64> = HashSet::new();
    let mut merged: Vec<(String, i64, i64, Vec<String>)> = Vec::new();

    for r in blocker_rows {
        let uid: i64 = r.get("id");
        let eid: i64 = r.get("employee_id");
        let name: String = r.get("employee_name");
        let udate: String = r.get("update_date");
        let b: String = r.get("blockers");
        let blockers: Vec<String> = serde_json::from_str(&b).unwrap_or_default();
        if blockers.is_empty() {
            continue;
        }
        names_map.insert(eid.to_string(), serde_json::json!(name));
        if seen_ids.insert(uid) {
            merged.push((udate, uid, eid, blockers));
        }
    }

    for r in latest_rows {
        let uid: i64 = r.get("id");
        let eid: i64 = r.get("employee_id");
        let name: String = r.get("employee_name");
        let udate: String = r.get("update_date");
        let b: String = r.get("blockers");
        let blockers: Vec<String> = serde_json::from_str(&b).unwrap_or_default();
        names_map.insert(eid.to_string(), serde_json::json!(name));
        if seen_ids.insert(uid) {
            merged.push((udate, uid, eid, blockers));
        }
    }

    merged.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));

    let updates_json = merged
        .into_iter()
        .map(|(udate, uid, eid, blockers)| {
            serde_json::json!({
                "id": uid,
                "employee_id": eid,
                "update_date": udate,
                "blockers": blockers,
            })
        })
        .collect();

    Ok((updates_json, names_map))
}

fn push_voice_row(by_id: &mut HashMap<i64, (String, Value)>, r: &sqlx::sqlite::SqliteRow) {
    let uid: i64 = r.get("id");
    if by_id.contains_key(&uid) {
        return;
    }
    let udate: String = r.get("update_date");
    let b: String = r.get("blockers");
    let val = serde_json::json!({
        "id": uid,
        "employee_id": r.get::<i64, _>("employee_id"),
        "employee_name": r.get::<String, _>("employee_name"),
        "call_id": r.get::<Option<i64>, _>("call_id"),
        "update_date": udate,
        "yesterday_update": r.get::<Option<String>, _>("yesterday_update"),
        "today_plan": r.get::<Option<String>, _>("today_plan"),
        "blockers": serde_json::from_str::<Vec<String>>(&b).unwrap_or_default(),
    });
    by_id.insert(uid, (udate, val));
}

pub async fn list_scoped_updates_for_voice(
    pool: &SqlitePool,
    allowed_ids: &HashSet<i64>,
    day: &str,
    cited_update_ids: &HashSet<i64>,
) -> AppResult<Vec<Value>> {
    if allowed_ids.is_empty() {
        return Ok(Vec::new());
    }

    let mut emp_ids: Vec<i64> = allowed_ids.iter().copied().collect();
    emp_ids.sort_unstable();
    let emp_placeholders = vec!["?"; emp_ids.len()].join(",");

    let mut by_id: HashMap<i64, (String, Value)> = HashMap::new();

    // 1. All updates on `day` for scoped employees.
    let day_sql = format!(
        "SELECT u.id, u.employee_id, e.name AS employee_name, u.call_id, u.update_date,
                u.yesterday_update, u.today_plan, u.blockers
         FROM updates u
         JOIN employees e ON e.id = u.employee_id
         WHERE u.update_date = ? AND u.employee_id IN ({emp_placeholders})
         ORDER BY u.update_date DESC, u.id DESC"
    );
    let mut dq = sqlx::query(&day_sql).bind(day);
    for id in &emp_ids {
        dq = dq.bind(*id);
    }
    for r in dq.fetch_all(pool).await.map_err(map_sqlx_err)? {
        push_voice_row(&mut by_id, &r);
    }

    // 2. The 6 most recent updates <= `day` per scoped employee (uses idx_updates_emp_date).
    for eid in &emp_ids {
        let rows = sqlx::query(
            "SELECT u.id, u.employee_id, e.name AS employee_name, u.call_id, u.update_date,
                    u.yesterday_update, u.today_plan, u.blockers
             FROM updates u
             JOIN employees e ON e.id = u.employee_id
             WHERE u.employee_id = ? AND u.update_date <= ?
             ORDER BY u.update_date DESC, u.id DESC
             LIMIT 6",
        )
        .bind(*eid)
        .bind(day)
        .fetch_all(pool)
        .await
        .map_err(map_sqlx_err)?;
        for r in rows {
            push_voice_row(&mut by_id, &r);
        }
    }

    // 3. Any update_id cited by insights or commitments within scoped employees and <= `day`.
    let mut missing_cited: Vec<i64> = cited_update_ids
        .iter()
        .copied()
        .filter(|uid| !by_id.contains_key(uid))
        .collect();
    if !missing_cited.is_empty() {
        missing_cited.sort_unstable();
        let cited_placeholders = vec!["?"; missing_cited.len()].join(",");
        let cited_sql = format!(
            "SELECT u.id, u.employee_id, e.name AS employee_name, u.call_id, u.update_date,
                    u.yesterday_update, u.today_plan, u.blockers
             FROM updates u
             JOIN employees e ON e.id = u.employee_id
             WHERE u.id IN ({cited_placeholders})
               AND u.employee_id IN ({emp_placeholders})
               AND u.update_date <= ?"
        );
        let mut cq = sqlx::query(&cited_sql);
        for uid in &missing_cited {
            cq = cq.bind(*uid);
        }
        for eid in &emp_ids {
            cq = cq.bind(*eid);
        }
        cq = cq.bind(day);
        for r in cq.fetch_all(pool).await.map_err(map_sqlx_err)? {
            push_voice_row(&mut by_id, &r);
        }
    }

    let mut entries: Vec<(i64, String, Value)> = by_id
        .into_iter()
        .map(|(uid, (udate, val))| (uid, udate, val))
        .collect();
    entries.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| b.0.cmp(&a.0)));
    Ok(entries.into_iter().map(|(_, _, v)| v).collect())
}

pub fn row_to_update(r: &sqlx::sqlite::SqliteRow) -> UpdateRow {
    let b: String = r.get("blockers");
    let d: String = r.get("dependencies");
    let ud: String = r.get("uncertain_dependencies");
    UpdateRow {
        id: r.get("id"),
        employee_id: r.get("employee_id"),
        call_id: r.get("call_id"),
        call_source: r.try_get("call_source").ok().flatten(),
        employee_name: r.try_get("employee_name").unwrap_or_default(),
        update_date: r.get("update_date"),
        yesterday_update: r.get("yesterday_update"),
        previous_commitment_status: r.get("previous_commitment_status"),
        today_plan: r.get("today_plan"),
        blockers: serde_json::from_str(&b).unwrap_or_default(),
        dependencies: serde_json::from_str(&d).unwrap_or_default(),
        uncertain_dependencies: serde_json::from_str(&ud).unwrap_or_default(),
        notes: r.get("notes"),
        expected_date: r.get("expected_date"),
        extraction_method: r.get("extraction_method"),
        corrected: r.get::<i64, _>("corrected") != 0,
        created_at: r.try_get("created_at").ok(),
    }
}
