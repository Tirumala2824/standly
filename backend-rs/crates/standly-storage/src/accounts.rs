use std::collections::HashSet;

use sqlx::{Row, SqlitePool};
use standly_domain::{
    AccountDeactivatedResponse, AccountImportPreviewRow, AccountView, AppError, AppResult,
    AuthUser, BulkAccountImportRequest, BulkAccountImportResponse, CreateAccountRequest,
    ImportRowError, ResetPasscodeResponse, UpdateAccountRequest,
};
use uuid::Uuid;

use crate::{
    db::{audit_log, audit_log_on},
    map_sqlx_err, password, sessions,
};

pub const MAX_IMPORT_ROWS: usize = 200;

fn is_valid_email(email: &str) -> bool {
    let Some((local, domain)) = email.split_once('@') else {
        return false;
    };
    !local.is_empty() && !domain.is_empty() && !domain.contains('@') && domain.contains('.')
}

fn require_account_admin(user: &AuthUser) -> AppResult<()> {
    if user.has_permission("accounts:manage") || user.has_permission("roles:manage") {
        Ok(())
    } else {
        Err(AppError::Forbidden(format!(
            "Forbidden: role \"{}\" lacks permission \"accounts:manage\"",
            user.role.label
        )))
    }
}

pub async fn fetch_account(pool: &SqlitePool, id: &str) -> AppResult<AccountView> {
    let r = sqlx::query(
        "SELECT id, name, email, title, team, role_id, active, source, created_at, updated_at
         FROM auth_accounts WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(pool)
    .await
    .map_err(map_sqlx_err)?
    .ok_or_else(|| AppError::NotFound("account not found".into()))?;
    Ok(AccountView {
        id: r.get("id"),
        name: r.get("name"),
        email: r.get("email"),
        title: r.get("title"),
        team: r.get("team"),
        role_id: r.get("role_id"),
        active: r.get::<i64, _>("active") != 0,
        source: r.get("source"),
        created_at: r.get("created_at"),
        updated_at: r.get("updated_at"),
    })
}

pub async fn list_accounts(pool: &SqlitePool, user: &AuthUser) -> AppResult<Vec<AccountView>> {
    require_account_admin(user)?;
    let rows = sqlx::query(
        "SELECT id, name, email, title, team, role_id, active, source, created_at, updated_at
         FROM auth_accounts ORDER BY active DESC, created_at DESC",
    )
    .fetch_all(pool)
    .await
    .map_err(map_sqlx_err)?;

    Ok(rows
        .into_iter()
        .map(|r| AccountView {
            id: r.get("id"),
            name: r.get("name"),
            email: r.get("email"),
            title: r.get("title"),
            team: r.get("team"),
            role_id: r.get("role_id"),
            active: r.get::<i64, _>("active") != 0,
            source: r.get("source"),
            created_at: r.get("created_at"),
            updated_at: r.get("updated_at"),
        })
        .collect())
}

pub async fn create_account(
    pool: &SqlitePool,
    user: &AuthUser,
    body: CreateAccountRequest,
) -> AppResult<AccountView> {
    require_account_admin(user)?;
    let name = body.name.trim();
    let email = body.email.trim().to_lowercase();
    let title = body.title.trim();
    let passcode = body.passcode.trim();
    if name.is_empty() || !email.contains('@') || title.is_empty() {
        return Err(AppError::Unprocessable(
            "name, valid email, and title are required".into(),
        ));
    }
    if passcode.len() < 8 {
        return Err(AppError::Unprocessable(
            "passcode must be at least 8 characters".into(),
        ));
    }
    let role_exists: Option<(i64,)> = sqlx::query_as("SELECT 1 FROM roles WHERE id = ?")
        .bind(&body.role_id)
        .fetch_optional(pool)
        .await
        .map_err(map_sqlx_err)?;
    if role_exists.is_none() {
        return Err(AppError::Unprocessable(format!(
            "Role '{}' does not exist",
            body.role_id
        )));
    }

    let id = format!("acc-{}", &Uuid::new_v4().to_string()[..8]);
    let hash = password::hash_passcode(passcode)
        .map_err(|e| AppError::Internal(format!("password hash failed: {e}")))?;

    sqlx::query(
        "INSERT INTO auth_accounts (id, name, email, title, team, role_id, passcode_hash, active, source)
         VALUES (?, ?, ?, ?, ?, ?, ?, 1, 'admin_created')",
    )
    .bind(&id)
    .bind(name)
    .bind(&email)
    .bind(title)
    .bind(body.team.trim())
    .bind(&body.role_id)
    .bind(hash)
    .execute(pool)
    .await
    .map_err(map_sqlx_err)?;

    audit_log(
        pool,
        &user.name,
        "account_created",
        "account",
        Some(&id),
        Some(&format!("role={}", body.role_id)),
    )
    .await;

    fetch_account(pool, &id).await
}

pub async fn bulk_import_accounts(
    pool: &SqlitePool,
    user: &AuthUser,
    body: BulkAccountImportRequest,
) -> AppResult<BulkAccountImportResponse> {
    require_account_admin(user)?;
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

    let role_rows: Vec<(String,)> = sqlx::query_as("SELECT id FROM roles")
        .fetch_all(pool)
        .await
        .map_err(map_sqlx_err)?;
    let valid_roles: HashSet<String> = role_rows.into_iter().map(|(id,)| id).collect();

    let existing_email_rows: Vec<(String,)> =
        sqlx::query_as("SELECT LOWER(email) FROM auth_accounts")
            .fetch_all(pool)
            .await
            .map_err(map_sqlx_err)?;
    let existing_emails: HashSet<String> = existing_email_rows.into_iter().map(|(e,)| e).collect();

    let mut seen_emails: HashSet<String> = HashSet::new();
    let mut preview_rows = Vec::with_capacity(body.rows.len());
    let mut raw_passcodes = Vec::with_capacity(body.rows.len());
    let mut all_errors = Vec::new();
    let mut valid_count = 0usize;

    for (idx, raw) in body.rows.into_iter().enumerate() {
        let row_num = raw.row_number.unwrap_or(idx + 1);
        let name = raw.name.trim().to_string();
        let email = raw.email.trim().to_lowercase();
        let title = raw.title.trim().to_string();
        let team = raw.team.trim().to_string();
        let role_id = raw.role_id.trim().to_string();
        let passcode = raw.passcode.trim().to_string();

        let mut row_errors = Vec::new();
        if name.is_empty() {
            row_errors.push(ImportRowError {
                row: row_num,
                field: "name".into(),
                message: "Full name is required".into(),
            });
        }
        if !is_valid_email(&email) {
            row_errors.push(ImportRowError {
                row: row_num,
                field: "email".into(),
                message: "Valid work email is required".into(),
            });
        } else if existing_emails.contains(&email) {
            row_errors.push(ImportRowError {
                row: row_num,
                field: "email".into(),
                message: "An account with this email already exists".into(),
            });
        } else if !seen_emails.insert(email.clone()) {
            row_errors.push(ImportRowError {
                row: row_num,
                field: "email".into(),
                message: "Duplicate email in import file".into(),
            });
        }
        if title.is_empty() {
            row_errors.push(ImportRowError {
                row: row_num,
                field: "title".into(),
                message: "Title is required".into(),
            });
        }
        if !valid_roles.contains(&role_id) {
            row_errors.push(ImportRowError {
                row: row_num,
                field: "role_id".into(),
                message: format!("Role '{role_id}' does not exist"),
            });
        }
        if passcode.len() < 8 {
            row_errors.push(ImportRowError {
                row: row_num,
                field: "passcode".into(),
                message: "Passcode must be at least 8 characters".into(),
            });
        }

        let valid = row_errors.is_empty();
        if valid {
            valid_count += 1;
        } else {
            all_errors.extend(row_errors.iter().cloned());
        }
        raw_passcodes.push(passcode);
        preview_rows.push(AccountImportPreviewRow {
            row: row_num,
            name,
            email,
            title,
            team,
            role_id,
            valid,
            errors: row_errors,
        });
    }

    let total_rows = preview_rows.len();
    let invalid_count = total_rows.saturating_sub(valid_count);

    if body.dry_run || invalid_count > 0 {
        return Ok(BulkAccountImportResponse {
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

    // Hash all passcodes with Argon2id off the async runtime before starting the SQLite write transaction.
    let hashed_passcodes: Vec<String> = tokio::task::spawn_blocking(move || {
        raw_passcodes
            .into_iter()
            .map(|pw| password::hash_passcode(&pw))
            .collect::<Result<Vec<_>, _>>()
    })
    .await
    .map_err(|e| AppError::Internal(format!("password hash task failed: {e}")))?
    .map_err(|e| AppError::Internal(format!("password hash failed: {e}")))?;

    let mut tx = pool.begin().await.map_err(map_sqlx_err)?;
    let mut created_ids = Vec::with_capacity(preview_rows.len());

    for (row, hash) in preview_rows.iter().zip(hashed_passcodes) {
        let id = format!("acc-{}", &Uuid::new_v4().to_string()[..8]);
        sqlx::query(
            "INSERT INTO auth_accounts (id, name, email, title, team, role_id, passcode_hash, active, source)
             VALUES (?, ?, ?, ?, ?, ?, ?, 1, 'admin_created')",
        )
        .bind(&id)
        .bind(&row.name)
        .bind(&row.email)
        .bind(&row.title)
        .bind(&row.team)
        .bind(&row.role_id)
        .bind(&hash)
        .execute(&mut *tx)
        .await
        .map_err(map_sqlx_err)?;

        audit_log_on(
            &mut *tx,
            &user.name,
            "account_created",
            "account",
            Some(&id),
            Some(&format!("role={},source=bulk_import", row.role_id)),
        )
        .await
        .map_err(map_sqlx_err)?;

        created_ids.push(id);
    }

    audit_log_on(
        &mut *tx,
        &user.name,
        "accounts_bulk_imported",
        "account",
        None,
        Some(&format!("count={}", created_ids.len())),
    )
    .await
    .map_err(map_sqlx_err)?;

    tx.commit().await.map_err(map_sqlx_err)?;

    let mut created = Vec::with_capacity(created_ids.len());
    for id in created_ids {
        created.push(fetch_account(pool, &id).await?);
    }

    Ok(BulkAccountImportResponse {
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

pub async fn update_account(
    pool: &SqlitePool,
    user: &AuthUser,
    account_id: &str,
    body: UpdateAccountRequest,
) -> AppResult<AccountView> {
    require_account_admin(user)?;
    let existing = fetch_account(pool, account_id).await?;

    let new_name = body
        .name
        .as_deref()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .unwrap_or(&existing.name);
    let new_title = body
        .title
        .as_deref()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .unwrap_or(&existing.title);
    let new_team = body
        .team
        .as_deref()
        .map(|s| s.trim())
        .unwrap_or(&existing.team);
    let new_role = body.role_id.as_deref().unwrap_or(&existing.role_id);
    let new_active = body.active.unwrap_or(existing.active);

    if let Some(ref rid) = body.role_id {
        let role_exists: Option<(i64,)> = sqlx::query_as("SELECT 1 FROM roles WHERE id = ?")
            .bind(rid)
            .fetch_optional(pool)
            .await
            .map_err(map_sqlx_err)?;
        if role_exists.is_none() {
            return Err(AppError::Unprocessable(format!(
                "Role '{rid}' does not exist"
            )));
        }
    }

    if !new_active && account_id == user.account_id {
        return Err(AppError::Conflict(
            "You cannot deactivate your own active account".into(),
        ));
    }

    sqlx::query(
        "UPDATE auth_accounts
         SET name = ?, title = ?, team = ?, role_id = ?, active = ?, updated_at = datetime('now')
         WHERE id = ?",
    )
    .bind(new_name)
    .bind(new_title)
    .bind(new_team)
    .bind(new_role)
    .bind(if new_active { 1 } else { 0 })
    .bind(account_id)
    .execute(pool)
    .await
    .map_err(map_sqlx_err)?;

    if !new_active {
        let _ = sessions::revoke_all_for_account(pool, account_id, None).await;
    }

    audit_log(
        pool,
        &user.name,
        "account_updated",
        "account",
        Some(account_id),
        Some(&format!("role={new_role},active={new_active}")),
    )
    .await;

    fetch_account(pool, account_id).await
}

pub async fn deactivate_account(
    pool: &SqlitePool,
    user: &AuthUser,
    account_id: &str,
) -> AppResult<AccountDeactivatedResponse> {
    require_account_admin(user)?;
    if account_id == user.account_id {
        return Err(AppError::Conflict(
            "You cannot deactivate your own active account".into(),
        ));
    }
    let _ = fetch_account(pool, account_id).await?;
    sqlx::query("UPDATE auth_accounts SET active = 0, updated_at = datetime('now') WHERE id = ?")
        .bind(account_id)
        .execute(pool)
        .await
        .map_err(map_sqlx_err)?;
    let revoked = sessions::revoke_all_for_account(pool, account_id, None).await?;
    audit_log(
        pool,
        &user.name,
        "account_deactivated",
        "account",
        Some(account_id),
        Some(&format!("sessions_revoked={revoked}")),
    )
    .await;
    Ok(AccountDeactivatedResponse {
        deactivated: account_id.to_string(),
        sessions_revoked: revoked,
    })
}

pub async fn reset_passcode(
    pool: &SqlitePool,
    user: &AuthUser,
    account_id: &str,
    new_passcode: &str,
) -> AppResult<ResetPasscodeResponse> {
    require_account_admin(user)?;
    let _ = fetch_account(pool, account_id).await?;
    let new_pw = new_passcode.trim();
    if new_pw.len() < 8 {
        return Err(AppError::Unprocessable(
            "New passcode must be at least 8 characters".into(),
        ));
    }
    let hash = password::hash_passcode(new_pw)
        .map_err(|e| AppError::Internal(format!("password hash failed: {e}")))?;
    sqlx::query(
        "UPDATE auth_accounts SET passcode_hash = ?, updated_at = datetime('now') WHERE id = ?",
    )
    .bind(hash)
    .bind(account_id)
    .execute(pool)
    .await
    .map_err(map_sqlx_err)?;
    let revoked = sessions::revoke_all_for_account(pool, account_id, None).await?;
    audit_log(
        pool,
        &user.name,
        "account_passcode_reset",
        "account",
        Some(account_id),
        Some(&format!("sessions_revoked={revoked}")),
    )
    .await;
    Ok(ResetPasscodeResponse {
        ok: true,
        account_id: account_id.to_string(),
        sessions_revoked: revoked,
    })
}
