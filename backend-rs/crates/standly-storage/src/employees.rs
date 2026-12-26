use chrono::NaiveTime;
use sqlx::{Row, SqlitePool};
use standly_domain::{
    AppError, AppResult, AuthUser, CreateEmployeeRequest, Employee, EmployeeCallSummary,
    EmployeeLastCall, UpdateEmployeeRequest,
};

use crate::{db::audit_log, map_sqlx_err, rbac};

pub fn validate_calling_window(start: &str, end: &str) -> AppResult<()> {
    let start_trimmed = start.trim();
    let end_trimmed = end.trim();
    let s = NaiveTime::parse_from_str(start_trimmed, "%H:%M").map_err(|_| {
        AppError::Unprocessable("Invalid calling window start time; expected HH:MM".into())
    })?;
    let e = NaiveTime::parse_from_str(end_trimmed, "%H:%M").map_err(|_| {
        AppError::Unprocessable("Invalid calling window end time; expected HH:MM".into())
    })?;
    if s >= e {
        return Err(AppError::Unprocessable(
            "Calling window start time must be earlier than end time".into(),
        ));
    }
    Ok(())
}

pub async fn validate_account_link(
    pool: &SqlitePool,
    raw_account_id: &str,
    exclude_emp_id: Option<i64>,
) -> AppResult<String> {
    let account_id = raw_account_id.trim();
    if account_id.is_empty() {
        return Err(AppError::Unprocessable("account_id cannot be empty".into()));
    }
    let acc_row = sqlx::query("SELECT active FROM auth_accounts WHERE id = ?")
        .bind(account_id)
        .fetch_optional(pool)
        .await
        .map_err(map_sqlx_err)?
        .ok_or_else(|| AppError::Unprocessable(format!("Account '{account_id}' does not exist")))?;
    if acc_row.get::<i64, _>("active") == 0 {
        return Err(AppError::Unprocessable(format!(
            "Account '{account_id}' is inactive and cannot be linked"
        )));
    }
    let existing_emp: Option<(i64,)> = sqlx::query_as(
        "SELECT id FROM employees WHERE account_id = ? AND (? IS NULL OR id != ?) LIMIT 1",
    )
    .bind(account_id)
    .bind(exclude_emp_id)
    .bind(exclude_emp_id)
    .fetch_optional(pool)
    .await
    .map_err(map_sqlx_err)?;
    if existing_emp.is_some() {
        return Err(AppError::Conflict(format!(
            "Account '{account_id}' is already linked to another employee"
        )));
    }
    Ok(account_id.to_string())
}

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
        account_id: r.get("account_id"),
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
    validate_calling_window(&body.calling_window_start, &body.calling_window_end)?;
    let linked_account_id = match body.account_id.as_deref().map(str::trim) {
        Some(aid) if !aid.is_empty() => Some(validate_account_link(pool, aid, None).await?),
        _ => None,
    };

    let res = sqlx::query(
        "INSERT INTO employees (team_id, account_id, name, phone, role, consent, calling_window_start, calling_window_end, timezone, language, consent_updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, datetime('now'))",
    )
    .bind(body.team_id)
    .bind(linked_account_id.as_deref())
    .bind(body.name.trim())
    .bind(body.phone.trim())
    .bind(&body.role)
    .bind(if body.consent { 1 } else { 0 })
    .bind(body.calling_window_start.trim())
    .bind(body.calling_window_end.trim())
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
    if let Some(ref aid) = linked_account_id {
        audit_log(
            pool,
            &user.name,
            "account_employee_linked",
            "employee",
            Some(&id_str),
            Some(&format!("account_id={aid}")),
        )
        .await;
    }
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

pub async fn edit_employee(
    pool: &SqlitePool,
    user: &AuthUser,
    emp_id: i64,
    body: UpdateEmployeeRequest,
    today: &str,
) -> AppResult<Employee> {
    user.require_permission("team:manage")?;
    let before = shape_employee(pool, emp_id, today).await?;

    if body.calling_window_start.is_some() || body.calling_window_end.is_some() {
        let next_start = body
            .calling_window_start
            .as_deref()
            .unwrap_or(&before.calling_window_start);
        let next_end = body
            .calling_window_end
            .as_deref()
            .unwrap_or(&before.calling_window_end);
        validate_calling_window(next_start, next_end)?;
    }

    let next_account_link: Option<Option<String>> = match body.account_id.as_deref() {
        Some(raw) if raw.trim().is_empty() => Some(None),
        Some(raw) => Some(Some(validate_account_link(pool, raw, Some(emp_id)).await?)),
        None => None,
    };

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
    if let Some(ref link_opt) = next_account_link {
        sqlx::query("UPDATE employees SET account_id = ? WHERE id = ?")
            .bind(link_opt.as_deref())
            .bind(emp_id)
            .execute(pool)
            .await
            .map_err(map_sqlx_err)?;
        if before.account_id != *link_opt {
            let id_str = emp_id.to_string();
            match link_opt {
                Some(aid) => {
                    audit_log(
                        pool,
                        &user.name,
                        "account_employee_linked",
                        "employee",
                        Some(&id_str),
                        Some(&format!("account_id={aid}")),
                    )
                    .await;
                }
                None => {
                    let prev = before.account_id.as_deref().unwrap_or("");
                    audit_log(
                        pool,
                        &user.name,
                        "account_employee_unlinked",
                        "employee",
                        Some(&id_str),
                        Some(&format!("previous_account_id={prev}")),
                    )
                    .await;
                }
            }
        }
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
            .bind(v)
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
        let val = if v.is_empty() { None } else { Some(v.as_str()) };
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
