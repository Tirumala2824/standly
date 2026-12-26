use sqlx::{Row, SqlitePool};
use standly_domain::{
    AppError, AppResult, AuthUser, CreateEmployeeRequest, Employee, EmployeeCallSummary,
    EmployeeLastCall, UpdateEmployeeRequest,
};

use crate::{db::audit_log, map_sqlx_err, rbac};

pub async fn shape_employee(pool: &SqlitePool, emp_id: i64, today: &str) -> AppResult<Employee> {
    let r = sqlx::query("SELECT * FROM employees WHERE id = ?")
        .bind(emp_id)
        .fetch_optional(pool)
        .await
        .map_err(map_sqlx_err)?
        .ok_or_else(|| AppError::NotFound("employee not found".into()))?;
    let role: Option<String> = r.get("role");
    let skip_date: Option<String> = r.get("skip_date");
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
        timezone: r.get("timezone"),
        language: r.get("language"),
        skipping_today: skip_date.as_deref() == Some(today),
        skip_date,
        consent_updated_at: r.get("consent_updated_at"),
        created_at: r.get("created_at"),
        last_call,
    })
}

pub async fn create_employee(
    pool: &SqlitePool,
    user: &AuthUser,
    body: CreateEmployeeRequest,
    today: &str,
) -> AppResult<Employee> {
    user.require_permission("team:manage")?;
    if body.name.trim().is_empty() || body.phone.trim().len() < 6 {
        return Err(AppError::Unprocessable(
            "valid name and phone are required".into(),
        ));
    }
    let res = sqlx::query(
        "INSERT INTO employees (team_id, name, phone, role, consent, calling_window_start, calling_window_end, timezone, language, consent_updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, datetime('now'))",
    )
    .bind(body.team_id)
    .bind(body.name.trim())
    .bind(body.phone.trim())
    .bind(&body.role)
    .bind(if body.consent { 1 } else { 0 })
    .bind(&body.calling_window_start)
    .bind(&body.calling_window_end)
    .bind(&body.timezone)
    .bind(&body.language)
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
    shape_employee(pool, id, today).await
}

pub async fn list_employees(
    pool: &SqlitePool,
    user: &AuthUser,
    today: &str,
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
            out.push(shape_employee(pool, id, today).await?);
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

fn is_valid_hh_mm(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 5 || bytes[2] != b':' {
        return false;
    }
    if !(bytes[0].is_ascii_digit()
        && bytes[1].is_ascii_digit()
        && bytes[3].is_ascii_digit()
        && bytes[4].is_ascii_digit())
    {
        return false;
    }
    let hour = (bytes[0] - b'0') * 10 + (bytes[1] - b'0');
    let minute = (bytes[3] - b'0') * 10 + (bytes[4] - b'0');
    hour <= 23 && minute <= 59
}

fn is_valid_yyyy_mm_dd(value: &str) -> bool {
    value.len() == 10 && chrono::NaiveDate::parse_from_str(value, "%Y-%m-%d").is_ok()
}

fn is_valid_timezone(value: &str) -> bool {
    let trimmed = value.trim();
    !trimmed.is_empty() && trimmed.parse::<chrono_tz::Tz>().is_ok()
}

pub async fn edit_employee(
    pool: &SqlitePool,
    user: &AuthUser,
    emp_id: i64,
    body: UpdateEmployeeRequest,
    today: &str,
) -> AppResult<Employee> {
    user.require_permission("team:manage")?;
    let allowed = rbac::build_directory(pool, user).await?.allowed_backend_ids;
    if !allowed.contains(&emp_id) {
        return Err(AppError::NotFound("employee not found".into()));
    }

    if let Some(ref v) = body.name {
        if v.trim().is_empty() {
            return Err(AppError::Unprocessable("name cannot be empty".into()));
        }
    }
    if let Some(ref v) = body.phone {
        if v.trim().len() < 6 {
            return Err(AppError::Unprocessable(
                "phone must be at least 6 characters".into(),
            ));
        }
    }
    if let Some(ref v) = body.calling_window_start {
        if !is_valid_hh_mm(v.trim()) {
            return Err(AppError::Unprocessable(
                "calling_window_start must be in HH:MM format".into(),
            ));
        }
    }
    if let Some(ref v) = body.calling_window_end {
        if !is_valid_hh_mm(v.trim()) {
            return Err(AppError::Unprocessable(
                "calling_window_end must be in HH:MM format".into(),
            ));
        }
    }
    if let Some(ref v) = body.timezone {
        if !is_valid_timezone(v) {
            return Err(AppError::Unprocessable(
                "timezone must be a valid IANA timezone".into(),
            ));
        }
    }
    if let Some(ref v) = body.skip_date {
        let trimmed = v.trim();
        if !trimmed.is_empty() && !is_valid_yyyy_mm_dd(trimmed) {
            return Err(AppError::Unprocessable(
                "skip_date must be in YYYY-MM-DD format".into(),
            ));
        }
    }

    let before = shape_employee(pool, emp_id, today).await?;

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
            .bind(v)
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

    shape_employee(pool, emp_id, today).await
}

pub async fn skip_today(
    pool: &SqlitePool,
    user: &AuthUser,
    emp_id: i64,
    today: &str,
) -> AppResult<Employee> {
    user.require_permission("calls:initiate")?;
    let allowed = rbac::build_directory(pool, user).await?.allowed_backend_ids;
    if !allowed.contains(&emp_id) {
        return Err(AppError::NotFound("employee not found".into()));
    }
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
        None,
    )
    .await;
    shape_employee(pool, emp_id, today).await
}
