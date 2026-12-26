use serde_json::Value;
use sqlx::{Row, SqlitePool};
use standly_domain::{
    AppError, AppResult, AuthUser, UpdateCorrection, UpdateCorrectionRequest, UpdateRow,
};
use std::collections::{HashMap, HashSet};

use crate::{db::audit_log, map_sqlx_err, rbac, seed::redact_pii};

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

    let rows = sqlx::query(
        "SELECT u.*, e.name AS employee_name, c.source AS call_source
         FROM updates u JOIN employees e ON e.id = u.employee_id
         LEFT JOIN calls c ON c.id = u.call_id
         ORDER BY u.update_date DESC, u.id DESC",
    )
    .fetch_all(pool)
    .await
    .map_err(map_sqlx_err)?;

    let mut out = Vec::new();
    for r in rows {
        let eid: i64 = r.get("employee_id");
        if !dir.allowed_backend_ids.contains(&eid) {
            continue;
        }
        if let Some(feid) = employee_id {
            if eid != feid {
                continue;
            }
        }
        let udate: String = r.get("update_date");
        if let Some(fdate) = date {
            if udate != fdate {
                continue;
            }
        }
        out.push(row_to_update(&r));
    }
    Ok(out)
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
        let redacted_v = redact_pii(v);
        insert_correction(
            pool,
            update_id,
            "yesterday_update",
            old.as_deref(),
            &redacted_v,
            &user.name,
        )
        .await?;
        sqlx::query("UPDATE updates SET yesterday_update = ?, corrected = 1 WHERE id = ?")
            .bind(&redacted_v)
            .bind(update_id)
            .execute(pool)
            .await
            .map_err(map_sqlx_err)?;
        changed = true;
    }
    if let Some(ref v) = body.today_plan {
        let old: Option<String> = row.get("today_plan");
        let redacted_v = redact_pii(v);
        insert_correction(
            pool,
            update_id,
            "today_plan",
            old.as_deref(),
            &redacted_v,
            &user.name,
        )
        .await?;
        sqlx::query("UPDATE updates SET today_plan = ?, corrected = 1 WHERE id = ?")
            .bind(&redacted_v)
            .bind(update_id)
            .execute(pool)
            .await
            .map_err(map_sqlx_err)?;
        changed = true;
    }
    if let Some(ref v) = body.blockers {
        let old: String = row.get("blockers");
        let redacted_list: Vec<String> = v.iter().map(|item| redact_pii(item)).collect();
        let new_s = serde_json::to_string(&redacted_list).unwrap_or_else(|_| "[]".into());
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
        let redacted_list: Vec<String> = v.iter().map(|item| redact_pii(item)).collect();
        let new_s = serde_json::to_string(&redacted_list).unwrap_or_else(|_| "[]".into());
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
        let redacted_list: Vec<String> = v.iter().map(|item| redact_pii(item)).collect();
        let new_s = serde_json::to_string(&redacted_list).unwrap_or_else(|_| "[]".into());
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
    let redacted_note = body.note.as_deref().map(redact_pii);
    audit_log(
        pool,
        &user.name,
        "update_corrected",
        "update",
        Some(&uid_s),
        redacted_note.as_deref(),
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
    let rows = sqlx::query(
        "SELECT u.id, u.employee_id, e.name AS employee_name, u.update_date, u.blockers, u.dependencies
         FROM updates u JOIN employees e ON e.id = u.employee_id
         WHERE u.update_date <= ? ORDER BY u.update_date, u.id",
    )
    .bind(as_of)
    .fetch_all(pool)
    .await
    .map_err(map_sqlx_err)?;

    let mut updates_json = Vec::with_capacity(rows.len());
    let mut names_map: HashMap<String, Value> = HashMap::new();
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

pub async fn list_scoped_updates_for_voice(
    pool: &SqlitePool,
    allowed_ids: &HashSet<i64>,
) -> AppResult<Vec<Value>> {
    let rows = sqlx::query(
        "SELECT u.*, e.name AS employee_name FROM updates u JOIN employees e ON e.id = u.employee_id ORDER BY u.update_date DESC, u.id DESC",
    )
    .fetch_all(pool)
    .await
    .map_err(map_sqlx_err)?;

    Ok(rows
        .into_iter()
        .filter(|r| allowed_ids.contains(&r.get::<i64, _>("employee_id")))
        .map(|r| {
            let b: String = r.get("blockers");
            serde_json::json!({
                "id": r.get::<i64, _>("id"),
                "employee_id": r.get::<i64, _>("employee_id"),
                "employee_name": r.get::<String, _>("employee_name"),
                "call_id": r.get::<Option<i64>, _>("call_id"),
                "update_date": r.get::<String, _>("update_date"),
                "yesterday_update": r.get::<Option<String>, _>("yesterday_update"),
                "today_plan": r.get::<Option<String>, _>("today_plan"),
                "blockers": serde_json::from_str::<Vec<String>>(&b).unwrap_or_default(),
            })
        })
        .collect())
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
