use std::collections::HashSet;

use chrono_tz::Tz;
use sqlx::{Row, SqlitePool};
use standly_domain::{
    AppError, AppResult, AuthUser, BulkEmployeeImportRequest, BulkEmployeeImportResponse,
    CreateEmployeeRequest, Employee, EmployeeCallSummary, EmployeeImportPreviewRow,
    EmployeeLastCall, ImportRowError, UpdateEmployeeRequest,
};

use crate::{
    db::{audit_log, audit_log_on},
    map_sqlx_err, rbac,
};

pub const MAX_IMPORT_ROWS: usize = 200;

fn parse_hhmm(value: &str) -> Option<(u32, u32)> {
    let trimmed = value.trim();
    let (h_str, m_str) = trimmed.split_once(':')?;
    if h_str.len() != 2 || m_str.len() != 2 {
        return None;
    }
    let h: u32 = h_str.parse().ok()?;
    let m: u32 = m_str.parse().ok()?;
    if h < 24 && m < 60 {
        Some((h, m))
    } else {
        None
    }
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

pub async fn bulk_import_employees(
    pool: &SqlitePool,
    user: &AuthUser,
    body: BulkEmployeeImportRequest,
    today: &str,
) -> AppResult<BulkEmployeeImportResponse> {
    user.require_permission("team:manage")?;
    if body.rows.is_empty() {
        return Err(AppError::Unprocessable(
            "At least one row is required for bulk import".into(),
        ));
    }
    if body.rows.len() > MAX_IMPORT_ROWS {
        return Err(AppError::Unprocessable(format!(
            "Bulk import is limited to {MAX_IMPORT_ROWS} rows per upload (received {})",
            body.rows.len()
        )));
    }

    let team_rows: Vec<(i64,)> = sqlx::query_as("SELECT id FROM teams")
        .fetch_all(pool)
        .await
        .map_err(map_sqlx_err)?;
    let valid_team_ids: HashSet<i64> = team_rows.into_iter().map(|(id,)| id).collect();

    let mut seen_phones: HashSet<String> = HashSet::new();
    let mut preview_rows = Vec::with_capacity(body.rows.len());
    let mut all_errors = Vec::new();
    let mut valid_count = 0usize;

    for (idx, raw) in body.rows.into_iter().enumerate() {
        let row_num = raw.row_number.unwrap_or(idx + 1);
        let name = raw.name.trim().to_string();
        let phone = raw.phone.trim().to_string();
        let role = raw
            .role
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned);
        let calling_window_start = if raw.calling_window_start.trim().is_empty() {
            "10:00".to_string()
        } else {
            raw.calling_window_start.trim().to_string()
        };
        let calling_window_end = if raw.calling_window_end.trim().is_empty() {
            "18:00".to_string()
        } else {
            raw.calling_window_end.trim().to_string()
        };
        let timezone = if raw.timezone.trim().is_empty() {
            "Asia/Kolkata".to_string()
        } else {
            raw.timezone.trim().to_string()
        };
        let language = if raw.language.trim().is_empty() {
            "en".to_string()
        } else {
            raw.language.trim().to_string()
        };
        let team_id = raw.team_id;
        let consent = raw.consent;

        let mut row_errors = Vec::new();
        if name.is_empty() {
            row_errors.push(ImportRowError {
                row: row_num,
                field: "name".into(),
                message: "Name is required".into(),
            });
        }
        if phone.len() < 6 {
            row_errors.push(ImportRowError {
                row: row_num,
                field: "phone".into(),
                message: "Valid phone number (at least 6 characters) is required".into(),
            });
        } else if !seen_phones.insert(phone.clone()) {
            row_errors.push(ImportRowError {
                row: row_num,
                field: "phone".into(),
                message: "Duplicate phone number in import file".into(),
            });
        }
        if !valid_team_ids.contains(&team_id) {
            row_errors.push(ImportRowError {
                row: row_num,
                field: "team_id".into(),
                message: format!("Team id {team_id} does not exist"),
            });
        }
        match (
            parse_hhmm(&calling_window_start),
            parse_hhmm(&calling_window_end),
        ) {
            (Some(s), Some(e)) => {
                if s >= e {
                    row_errors.push(ImportRowError {
                        row: row_num,
                        field: "calling_window_end".into(),
                        message: "Calling window end must be after start".into(),
                    });
                }
            }
            (None, _) => {
                row_errors.push(ImportRowError {
                    row: row_num,
                    field: "calling_window_start".into(),
                    message: "Must be HH:MM (24-hour)".into(),
                });
            }
            (_, None) => {
                row_errors.push(ImportRowError {
                    row: row_num,
                    field: "calling_window_end".into(),
                    message: "Must be HH:MM (24-hour)".into(),
                });
            }
        }
        if timezone.parse::<Tz>().is_err() {
            row_errors.push(ImportRowError {
                row: row_num,
                field: "timezone".into(),
                message: format!("Invalid IANA timezone '{timezone}'"),
            });
        }

        let valid = row_errors.is_empty();
        if valid {
            valid_count += 1;
        } else {
            all_errors.extend(row_errors.iter().cloned());
        }
        preview_rows.push(EmployeeImportPreviewRow {
            row: row_num,
            name,
            phone,
            role,
            team_id,
            consent,
            calling_window_start,
            calling_window_end,
            timezone,
            language,
            valid,
            errors: row_errors,
        });
    }

    let total_rows = preview_rows.len();
    let invalid_count = total_rows.saturating_sub(valid_count);

    if body.dry_run || invalid_count > 0 {
        return Ok(BulkEmployeeImportResponse {
            dry_run: body.dry_run,
            committed: false,
            total_rows,
            valid_count,
            invalid_count,
            created_count: 0,
            errors: all_errors,
            rows: preview_rows,
            created: vec![],
        });
    }

    let mut tx = pool.begin().await.map_err(map_sqlx_err)?;
    let mut created_ids = Vec::with_capacity(preview_rows.len());
    let mut consented_count = 0usize;

    for row in &preview_rows {
        let res = sqlx::query(
            "INSERT INTO employees (team_id, name, phone, role, consent, calling_window_start, calling_window_end, timezone, language, consent_updated_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, datetime('now'))",
        )
        .bind(row.team_id)
        .bind(&row.name)
        .bind(&row.phone)
        .bind(&row.role)
        .bind(if row.consent { 1 } else { 0 })
        .bind(&row.calling_window_start)
        .bind(&row.calling_window_end)
        .bind(&row.timezone)
        .bind(&row.language)
        .execute(&mut *tx)
        .await
        .map_err(map_sqlx_err)?;

        let id = res.last_insert_rowid();
        created_ids.push(id);
        if row.consent {
            consented_count += 1;
        }
        let id_str = id.to_string();
        audit_log_on(
            &mut *tx,
            &user.name,
            if row.consent {
                "consent_set"
            } else {
                "consent_not_given"
            },
            "employee",
            Some(&id_str),
            Some("source=bulk_import"),
        )
        .await
        .map_err(map_sqlx_err)?;
    }

    audit_log_on(
        &mut *tx,
        &user.name,
        "employees_bulk_imported",
        "employee",
        None,
        Some(&format!(
            "count={},consented={consented_count}",
            created_ids.len()
        )),
    )
    .await
    .map_err(map_sqlx_err)?;

    tx.commit().await.map_err(map_sqlx_err)?;

    let mut created = Vec::with_capacity(created_ids.len());
    for id in created_ids {
        created.push(shape_employee(pool, id, today).await?);
    }

    Ok(BulkEmployeeImportResponse {
        dry_run: false,
        committed: true,
        total_rows,
        valid_count,
        invalid_count: 0,
        created_count: created.len(),
        errors: vec![],
        rows: preview_rows,
        created,
    })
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
            .bind(v)
            .bind(emp_id)
            .execute(pool)
            .await
            .map_err(map_sqlx_err)?;
    }
    if let Some(ref v) = body.calling_window_end {
        sqlx::query("UPDATE employees SET calling_window_end = ? WHERE id = ?")
            .bind(v)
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
