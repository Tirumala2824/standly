use chrono::{DateTime, Utc};
use sqlx::{Row, SqlitePool};
use standly_domain::{
    AppError, AppResult, AuthUser, CreateEmployeeRequest, Employee, EmployeeCallSummary,
    EmployeeLastCall, UpdateEmployeeRequest,
};

use crate::{
    db::audit_log,
    map_sqlx_err, rbac,
    time::{is_date_in_ooo_range, today_in_tz},
};

pub async fn shape_employee(
    pool: &SqlitePool,
    emp_id: i64,
    now_utc: DateTime<Utc>,
) -> AppResult<Employee> {
    let r = sqlx::query("SELECT * FROM employees WHERE id = ?")
        .bind(emp_id)
        .fetch_optional(pool)
        .await
        .map_err(map_sqlx_err)?
        .ok_or_else(|| AppError::NotFound("employee not found".into()))?;
    let role: Option<String> = r.get("role");
    let timezone: String = r.get("timezone");
    let local_today = today_in_tz(now_utc, &timezone);
    let skip_date: Option<String> = r.get("skip_date");
    let ooo_start_date: Option<String> = r.get("ooo_start_date");
    let ooo_end_date: Option<String> = r.get("ooo_end_date");
    let out_of_office_today = is_date_in_ooo_range(
        &local_today,
        ooo_start_date.as_deref(),
        ooo_end_date.as_deref(),
    );
    let last_call = sqlx::query(
        "SELECT status, call_date, source FROM calls WHERE employee_id = ? ORDER BY id DESC LIMIT 1",
    )
    .bind(emp_id)
    .fetch_optional(pool)
    .await
    .map_err(map_sqlx_err)?
    .map(|c| EmployeeLastCall {
        status: c.get("status"),
        call_date: c.get("call_date"),
        source: c.get("source"),
    });

    Ok(Employee {
        id: emp_id,
        team_id: r.get("team_id"),
        name: r.get("name"),
        phone: r.get("phone"),
        team: rbac::parse_team(role.as_deref()),
        role,
        consent: r.get::<i64, _>("consent") != 0,
        calling_window_start: r.get("calling_window_start"),
        calling_window_end: r.get("calling_window_end"),
        timezone,
        language: r.get("language"),
        skipping_today: skip_date.as_deref() == Some(local_today.as_str()),
        skip_date,
        ooo_start_date,
        ooo_end_date,
        out_of_office_today,
        consent_updated_at: r.get("consent_updated_at"),
        created_at: r.get("created_at"),
        last_call,
    })
}

pub async fn create_employee(
    pool: &SqlitePool,
    user: &AuthUser,
    body: CreateEmployeeRequest,
    now_utc: DateTime<Utc>,
) -> AppResult<Employee> {
    user.require_permission("team:manage")?;
    if body.name.trim().is_empty() || body.phone.trim().len() < 6 {
        return Err(AppError::Unprocessable(
            "valid name and phone are required".into(),
        ));
    }
    body.validate()?;
    let res = sqlx::query(
        "INSERT INTO employees (team_id, name, phone, role, consent, calling_window_start, calling_window_end, timezone, language, consent_updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, datetime('now'))",
    )
    .bind(body.team_id)
    .bind(body.name.trim())
    .bind(body.phone.trim())
    .bind(&body.role)
    .bind(if body.consent { 1 } else { 0 })
    .bind(body.calling_window_start.trim())
    .bind(body.calling_window_end.trim())
    .bind(body.timezone.trim())
    .bind(body.language.trim())
    .execute(pool)
    .await
    .map_err(map_sqlx_err)?;

    let id = res.last_insert_rowid();
    let id_str = id.to_string();
    audit_log(
        pool,
        &user.name,
        if body.consent {
            "consent_set"
        } else {
            "consent_not_given"
        },
        "employee",
        Some(&id_str),
        None,
    )
    .await;
    shape_employee(pool, id, now_utc).await
}

pub async fn list_employees(
    pool: &SqlitePool,
    user: &AuthUser,
    now_utc: DateTime<Utc>,
) -> AppResult<Vec<Employee>> {
    let allowed = rbac::build_directory(pool, user).await?.allowed_backend_ids;
    let rows = sqlx::query("SELECT id FROM employees ORDER BY id")
        .fetch_all(pool)
        .await
        .map_err(map_sqlx_err)?;
    let mut out = Vec::new();
    for r in rows {
        let id: i64 = r.get("id");
        if allowed.contains(&id) {
            out.push(shape_employee(pool, id, now_utc).await?);
        }
    }
    Ok(out)
}

pub async fn employee_calls(
    pool: &SqlitePool,
    user: &AuthUser,
    emp_id: i64,
) -> AppResult<Vec<EmployeeCallSummary>> {
    let allowed = rbac::build_directory(pool, user).await?.allowed_backend_ids;
    if !allowed.contains(&emp_id) {
        return Err(AppError::NotFound("employee not found".into()));
    }
    let rows = sqlx::query(
        "SELECT id, execution_id, status, source, call_date, duration_seconds, processing_status
         FROM calls WHERE employee_id = ? ORDER BY id DESC",
    )
    .bind(emp_id)
    .fetch_all(pool)
    .await
    .map_err(map_sqlx_err)?;

    Ok(rows
        .into_iter()
        .map(|r| EmployeeCallSummary {
            id: r.get("id"),
            execution_id: r.get("execution_id"),
            status: r.get("status"),
            source: r.get("source"),
            call_date: r.get("call_date"),
            duration_seconds: r.get("duration_seconds"),
            processing_status: r.get("processing_status"),
        })
        .collect())
}

pub async fn edit_employee(
    pool: &SqlitePool,
    user: &AuthUser,
    emp_id: i64,
    body: UpdateEmployeeRequest,
    now_utc: DateTime<Utc>,
) -> AppResult<Employee> {
    user.require_permission("team:manage")?;
    body.validate()?;
    let before = shape_employee(pool, emp_id, now_utc).await?;

    if let Some(ref v) = body.name {
        sqlx::query("UPDATE employees SET name = ? WHERE id = ?")
            .bind(v.trim())
            .bind(emp_id)
            .execute(pool)
            .await
            .map_err(map_sqlx_err)?;
    }
    if let Some(ref v) = body.phone {
        sqlx::query("UPDATE employees SET phone = ? WHERE id = ?")
            .bind(v.trim())
            .bind(emp_id)
            .execute(pool)
            .await
            .map_err(map_sqlx_err)?;
    }
    if let Some(ref v) = body.role {
        sqlx::query("UPDATE employees SET role = ? WHERE id = ?")
            .bind(v)
            .bind(emp_id)
            .execute(pool)
            .await
            .map_err(map_sqlx_err)?;
    }
    if let Some(v) = body.consent {
        sqlx::query(
            "UPDATE employees SET consent = ?, consent_updated_at = datetime('now') WHERE id = ?",
        )
        .bind(if v { 1 } else { 0 })
        .bind(emp_id)
        .execute(pool)
        .await
        .map_err(map_sqlx_err)?;
        if v != before.consent {
            let id_str = emp_id.to_string();
            audit_log(
                pool,
                &user.name,
                if v {
                    "consent_granted"
                } else {
                    "consent_withdrawn"
                },
                "employee",
                Some(&id_str),
                None,
            )
            .await;
        }
    }
    if let Some(ref v) = body.calling_window_start {
        sqlx::query("UPDATE employees SET calling_window_start = ? WHERE id = ?")
            .bind(v.trim())
            .bind(emp_id)
            .execute(pool)
            .await
            .map_err(map_sqlx_err)?;
    }
    if let Some(ref v) = body.calling_window_end {
        sqlx::query("UPDATE employees SET calling_window_end = ? WHERE id = ?")
            .bind(v.trim())
            .bind(emp_id)
            .execute(pool)
            .await
            .map_err(map_sqlx_err)?;
    }
    if let Some(ref v) = body.timezone {
        sqlx::query("UPDATE employees SET timezone = ? WHERE id = ?")
            .bind(v.trim())
            .bind(emp_id)
            .execute(pool)
            .await
            .map_err(map_sqlx_err)?;
    }
    if let Some(ref v) = body.language {
        sqlx::query("UPDATE employees SET language = ? WHERE id = ?")
            .bind(v.trim())
            .bind(emp_id)
            .execute(pool)
            .await
            .map_err(map_sqlx_err)?;
    }
    if let Some(ref v) = body.skip_date {
        let trimmed = v.trim();
        let val = if trimmed.is_empty() {
            None
        } else {
            Some(trimmed)
        };
        sqlx::query("UPDATE employees SET skip_date = ? WHERE id = ?")
            .bind(val)
            .bind(emp_id)
            .execute(pool)
            .await
            .map_err(map_sqlx_err)?;
    }

    shape_employee(pool, emp_id, now_utc).await
}

pub async fn skip_today(
    pool: &SqlitePool,
    user: &AuthUser,
    emp_id: i64,
    now_utc: DateTime<Utc>,
) -> AppResult<Employee> {
    user.require_permission("calls:initiate")?;
    let allowed = rbac::build_directory(pool, user).await?.allowed_backend_ids;
    if !allowed.contains(&emp_id) {
        return Err(AppError::NotFound("employee not found".into()));
    }
    let tz: String = sqlx::query_scalar("SELECT timezone FROM employees WHERE id = ?")
        .bind(emp_id)
        .fetch_optional(pool)
        .await
        .map_err(map_sqlx_err)?
        .ok_or_else(|| AppError::NotFound("employee not found".into()))?;
    let local_today = today_in_tz(now_utc, &tz);
    sqlx::query("UPDATE employees SET skip_date = ? WHERE id = ?")
        .bind(&local_today)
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
        Some(&local_today),
    )
    .await;
    shape_employee(pool, emp_id, now_utc).await
}
