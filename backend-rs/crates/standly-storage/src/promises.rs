use sqlx::{Row, SqlitePool};
use standly_domain::{
    AppError, AppResult, AuthUser, EffectivePromiseState, PromiseRow, PromiseState,
    PromiseStateRequest, PromiseStateResponse,
};

use crate::{map_sqlx_err, rbac};

const LEAD_PERM: &str = "commitments:verify";

pub async fn list_promises(
    pool: &SqlitePool,
    user: &AuthUser,
    as_of: &str,
) -> AppResult<Vec<PromiseRow>> {
    let dir = rbac::build_directory(pool, user).await?;
    let rows = sqlx::query(
        "SELECT p.*, o.name AS owner_name, b.name AS beneficiary_name, u.call_id AS source_call_id
         FROM promises p
         JOIN employees o ON o.id = p.owner_id
         JOIN employees b ON b.id = p.beneficiary_id
         LEFT JOIN updates u ON u.id = p.source_update_id
         WHERE p.created_date IS NULL OR p.created_date <= ? ORDER BY p.id DESC",
    )
    .bind(as_of)
    .fetch_all(pool)
    .await
    .map_err(map_sqlx_err)?;

    Ok(rows
        .into_iter()
        .filter(|r| {
            dir.allowed_backend_ids
                .contains(&r.get::<i64, _>("owner_id"))
                || dir
                    .allowed_backend_ids
                    .contains(&r.get::<i64, _>("beneficiary_id"))
        })
        .map(|r| {
            let st_str: String = r.get("state");
            let state = PromiseState::from_db(&st_str);
            let effective_state = match state {
                PromiseState::Open => EffectivePromiseState::Open,
                PromiseState::Delivered => EffectivePromiseState::Delivered,
                PromiseState::Cancelled => EffectivePromiseState::Cancelled,
            };
            PromiseRow {
                id: r.get("id"),
                owner_id: r.get("owner_id"),
                owner_name: Some(r.get("owner_name")),
                beneficiary_id: r.get("beneficiary_id"),
                beneficiary_name: r.get("beneficiary_name"),
                subject: r.get("subject"),
                due_date: r.get("due_date"),
                due_time: r.get("due_time"),
                source_update_id: r.get("source_update_id"),
                source_call_id: r.try_get("source_call_id").ok().flatten(),
                quote: r.get("quote"),
                state,
                effective_state,
                created_date: r.get("created_date"),
            }
        })
        .collect())
}

pub async fn set_promise_state(
    pool: &SqlitePool,
    user: &AuthUser,
    promise_id: i64,
    body: PromiseStateRequest,
) -> AppResult<PromiseStateResponse> {
    user.require_permission(LEAD_PERM)?;
    if !matches!(body.state.as_str(), "open" | "delivered" | "cancelled") {
        return Err(AppError::Unprocessable("invalid promise state".into()));
    }
    let dir = rbac::build_directory(pool, user).await?;
    let row = sqlx::query("SELECT owner_id, beneficiary_id FROM promises WHERE id = ?")
        .bind(promise_id)
        .fetch_optional(pool)
        .await
        .map_err(map_sqlx_err)?
        .ok_or_else(|| AppError::NotFound("promise not found".into()))?;
    let owner_id: i64 = row.get("owner_id");
    let beneficiary_id: i64 = row.get("beneficiary_id");
    if !dir.allowed_backend_ids.contains(&owner_id)
        && !dir.allowed_backend_ids.contains(&beneficiary_id)
    {
        return Err(AppError::NotFound("promise not found".into()));
    }

    let res =
        sqlx::query("UPDATE promises SET state = ?, updated_at = datetime('now') WHERE id = ?")
            .bind(&body.state)
            .bind(promise_id)
            .execute(pool)
            .await
            .map_err(map_sqlx_err)?;
    if res.rows_affected() == 0 {
        return Err(AppError::NotFound("promise not found".into()));
    }
    Ok(PromiseStateResponse {
        id: promise_id,
        state: body.state,
    })
}
