use serde_json::{json, Value};
use sqlx::{Row, SqlitePool};
use standly_domain::{
    Action, ActionDecisionRequest, ActionDecisionResponse, ActionKind, ActionState, AppError,
    AppResult, AuthUser, BatchActionDecisionRequest, BatchActionDecisionResponse,
    BatchActionRevertRequest,
};
use std::collections::{HashMap, HashSet};

use crate::{map_sqlx_err, rbac};

const LEAD_PERM: &str = "commitments:verify";

pub async fn list_actions(
    pool: &SqlitePool,
    user: &AuthUser,
    state_filter: Option<&str>,
) -> AppResult<Vec<Action>> {
    let dir = rbac::build_directory(pool, user).await?;
    let rows = if let Some(st) = state_filter {
        sqlx::query(
            "SELECT a.*, e.name AS target_name
             FROM actions a LEFT JOIN employees e ON e.id = a.target_employee_id
             WHERE a.state = ? ORDER BY a.id DESC",
        )
        .bind(st)
        .fetch_all(pool)
        .await
        .map_err(map_sqlx_err)?
    } else {
        sqlx::query(
            "SELECT a.*, e.name AS target_name
             FROM actions a LEFT JOIN employees e ON e.id = a.target_employee_id
             ORDER BY a.id DESC",
        )
        .fetch_all(pool)
        .await
        .map_err(map_sqlx_err)?
    };

    Ok(rows
        .into_iter()
        .filter(|r| {
            let tid: Option<i64> = r.get("target_employee_id");
            tid.map(|id| dir.allowed_backend_ids.contains(&id))
                .unwrap_or(true)
        })
        .map(|r| {
            let p: String = r.get("payload");
            let kind_s: String = r.get("kind");
            let state_s: String = r.get("state");
            let kind = ActionKind::from_db(&kind_s);
            let executes = match kind {
                ActionKind::CoordinateSync => {
                    "Records your approval only. No calendar is connected; book the sync yourself."
                }
                ActionKind::FollowUpQuestion => {
                    "Adds this question to the engineer's next Standly call."
                }
                ActionKind::RelayEta => {
                    "Adds a short paraphrase of the ETA to the waiting engineer's next Standly call."
                }
            }
            .to_string();
            let payload: HashMap<String, Value> = serde_json::from_str(&p).unwrap_or_default();
            Action {
                id: r.get("id"),
                insight_id: r.get("insight_id"),
                promise_id: r.get("promise_id"),
                kind,
                description: r.get("description"),
                target_employee_id: r.get("target_employee_id"),
                target_name: r.get("target_name"),
                payload,
                state: ActionState::from_db(&state_s),
                decided_by: r.get("decided_by"),
                decided_at: r.get("decided_at"),
                decision_note: r.get("decision_note"),
                delivered_call_id: r.try_get("delivered_call_id").ok().flatten(),
                executes,
                created_date: r.get("created_date"),
            }
        })
        .collect())
}

pub async fn decide_action(
    pool: &SqlitePool,
    user: &AuthUser,
    action_id: i64,
    body: ActionDecisionRequest,
) -> AppResult<ActionDecisionResponse> {
    user.require_permission(LEAD_PERM)?;
    if body.decision != "approved" && body.decision != "rejected" {
        return Err(AppError::Unprocessable(
            "decision must be approved or rejected".into(),
        ));
    }
    let dir = rbac::build_directory(pool, user).await?;
    let row = sqlx::query("SELECT state, target_employee_id FROM actions WHERE id = ?")
        .bind(action_id)
        .fetch_optional(pool)
        .await
        .map_err(map_sqlx_err)?;
    let Some(row) = row else {
        return Err(AppError::NotFound("action not found".into()));
    };
    let target_emp: Option<i64> = row.get("target_employee_id");
    if let Some(eid) = target_emp {
        if !dir.allowed_backend_ids.contains(&eid) {
            return Err(AppError::Forbidden(
                "action is outside your visible scope".into(),
            ));
        }
    }

    let res = sqlx::query(
        "UPDATE actions SET state = ?, decided_by = ?, decided_at = datetime('now'), decision_note = ?
         WHERE id = ? AND state = 'proposed'",
    )
    .bind(&body.decision)
    .bind(&user.name)
    .bind(&body.note)
    .bind(action_id)
    .execute(pool)
    .await
    .map_err(map_sqlx_err)?;

    if res.rows_affected() == 0 {
        return Err(AppError::NotFound(
            "action not found or already decided".into(),
        ));
    }
    Ok(ActionDecisionResponse {
        id: action_id,
        state: body.decision,
        decided_by: user.name.clone(),
    })
}

pub async fn batch_decide_actions(
    pool: &SqlitePool,
    user: &AuthUser,
    body: BatchActionDecisionRequest,
) -> AppResult<BatchActionDecisionResponse> {
    user.require_permission(LEAD_PERM)?;
    if body.decision != "approved" && body.decision != "rejected" {
        return Err(AppError::Unprocessable(
            "decision must be approved or rejected".into(),
        ));
    }

    let mut unique_ids: Vec<i64> = Vec::new();
    let mut seen: HashSet<i64> = HashSet::new();
    for id in body.action_ids {
        if seen.insert(id) {
            unique_ids.push(id);
        }
    }
    if unique_ids.is_empty() {
        return Err(AppError::Unprocessable(
            "action_ids must contain at least one action".into(),
        ));
    }

    let dir = rbac::build_directory(pool, user).await?;
    let mut tx = pool.begin().await.map_err(map_sqlx_err)?;
    let mut updated = Vec::with_capacity(unique_ids.len());

    for action_id in &unique_ids {
        let row = sqlx::query("SELECT state, target_employee_id FROM actions WHERE id = ?")
            .bind(action_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(map_sqlx_err)?;

        let Some(row) = row else {
            return Err(AppError::NotFound(format!("action {action_id} not found")));
        };
        let target_emp: Option<i64> = row.get("target_employee_id");
        if let Some(eid) = target_emp {
            if !dir.allowed_backend_ids.contains(&eid) {
                return Err(AppError::Forbidden(format!(
                    "action {action_id} is outside your visible scope"
                )));
            }
        }
        let state: String = row.get("state");
        if state != "proposed" {
            return Err(AppError::Conflict(format!(
                "action {action_id} is already {state} and cannot be decided in batch"
            )));
        }

        let res = sqlx::query(
            "UPDATE actions SET state = ?, decided_by = ?, decided_at = datetime('now'), decision_note = ?
             WHERE id = ? AND state = 'proposed'",
        )
        .bind(&body.decision)
        .bind(&user.name)
        .bind(&body.note)
        .bind(action_id)
        .execute(&mut *tx)
        .await
        .map_err(map_sqlx_err)?;

        if res.rows_affected() == 0 {
            return Err(AppError::Conflict(format!(
                "action {action_id} is no longer proposed"
            )));
        }

        updated.push(ActionDecisionResponse {
            id: *action_id,
            state: body.decision.clone(),
            decided_by: user.name.clone(),
        });
    }

    let detail = json!({
        "decision": body.decision,
        "note": body.note,
        "count": unique_ids.len(),
        "action_ids": unique_ids,
    })
    .to_string();

    sqlx::query(
        "INSERT INTO audit_log (actor, action, target_type, target_id, detail)
         VALUES (?, 'action_batch_decided', 'action', NULL, ?)",
    )
    .bind(&user.name)
    .bind(detail)
    .execute(&mut *tx)
    .await
    .map_err(map_sqlx_err)?;

    tx.commit().await.map_err(map_sqlx_err)?;

    Ok(BatchActionDecisionResponse {
        state: body.decision,
        decided_by: user.name.clone(),
        actions: updated,
    })
}

pub async fn revert_action(
    pool: &SqlitePool,
    user: &AuthUser,
    action_id: i64,
) -> AppResult<ActionDecisionResponse> {
    user.require_permission(LEAD_PERM)?;
    let dir = rbac::build_directory(pool, user).await?;
    let mut tx = pool.begin().await.map_err(map_sqlx_err)?;

    let row = sqlx::query(
        "SELECT state, target_employee_id, delivered_call_id FROM actions WHERE id = ?",
    )
    .bind(action_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(map_sqlx_err)?;

    let Some(row) = row else {
        return Err(AppError::NotFound("action not found".into()));
    };
    let target_emp: Option<i64> = row.get("target_employee_id");
    if let Some(eid) = target_emp {
        if !dir.allowed_backend_ids.contains(&eid) {
            return Err(AppError::Forbidden(
                "action is outside your visible scope".into(),
            ));
        }
    }
    let prev_state: String = row.get("state");
    let delivered_call_id: Option<i64> = row.try_get("delivered_call_id").ok().flatten();
    if prev_state == "delivered" || delivered_call_id.is_some() {
        return Err(AppError::Conflict(
            "delivered actions cannot be reverted".into(),
        ));
    }
    if prev_state != "approved" && prev_state != "rejected" {
        return Err(AppError::Conflict(
            "only approved or rejected actions can be reverted".into(),
        ));
    }

    let res = sqlx::query(
        "UPDATE actions
         SET state = 'proposed', decided_by = NULL, decided_at = NULL, decision_note = NULL
         WHERE id = ? AND state IN ('approved', 'rejected') AND delivered_call_id IS NULL",
    )
    .bind(action_id)
    .execute(&mut *tx)
    .await
    .map_err(map_sqlx_err)?;

    if res.rows_affected() == 0 {
        return Err(AppError::Conflict(
            "action could not be reverted; it may have already been delivered".into(),
        ));
    }

    let target_id = action_id.to_string();
    let detail = json!({ "previous_state": prev_state }).to_string();
    sqlx::query(
        "INSERT INTO audit_log (actor, action, target_type, target_id, detail)
         VALUES (?, 'action_reverted', 'action', ?, ?)",
    )
    .bind(&user.name)
    .bind(&target_id)
    .bind(detail)
    .execute(&mut *tx)
    .await
    .map_err(map_sqlx_err)?;

    tx.commit().await.map_err(map_sqlx_err)?;

    Ok(ActionDecisionResponse {
        id: action_id,
        state: "proposed".to_string(),
        decided_by: user.name.clone(),
    })
}

pub async fn batch_revert_actions(
    pool: &SqlitePool,
    user: &AuthUser,
    body: BatchActionRevertRequest,
) -> AppResult<BatchActionDecisionResponse> {
    user.require_permission(LEAD_PERM)?;

    let mut unique_ids: Vec<i64> = Vec::new();
    let mut seen: HashSet<i64> = HashSet::new();
    for id in body.action_ids {
        if seen.insert(id) {
            unique_ids.push(id);
        }
    }
    if unique_ids.is_empty() {
        return Err(AppError::Unprocessable(
            "action_ids must contain at least one action".into(),
        ));
    }

    let dir = rbac::build_directory(pool, user).await?;
    let mut tx = pool.begin().await.map_err(map_sqlx_err)?;
    let mut reverted = Vec::with_capacity(unique_ids.len());

    for action_id in &unique_ids {
        let row = sqlx::query(
            "SELECT state, target_employee_id, delivered_call_id FROM actions WHERE id = ?",
        )
        .bind(action_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(map_sqlx_err)?;

        let Some(row) = row else {
            return Err(AppError::NotFound(format!("action {action_id} not found")));
        };
        let target_emp: Option<i64> = row.get("target_employee_id");
        if let Some(eid) = target_emp {
            if !dir.allowed_backend_ids.contains(&eid) {
                return Err(AppError::Forbidden(format!(
                    "action {action_id} is outside your visible scope"
                )));
            }
        }
        let prev_state: String = row.get("state");
        let delivered_call_id: Option<i64> = row.try_get("delivered_call_id").ok().flatten();
        if prev_state == "delivered" || delivered_call_id.is_some() {
            return Err(AppError::Conflict(format!(
                "action {action_id} was already delivered on a call and cannot be reverted"
            )));
        }
        if prev_state != "approved" && prev_state != "rejected" {
            return Err(AppError::Conflict(format!(
                "action {action_id} is {prev_state} and cannot be reverted"
            )));
        }

        let res = sqlx::query(
            "UPDATE actions
             SET state = 'proposed', decided_by = NULL, decided_at = NULL, decision_note = NULL
             WHERE id = ? AND state IN ('approved', 'rejected') AND delivered_call_id IS NULL",
        )
        .bind(action_id)
        .execute(&mut *tx)
        .await
        .map_err(map_sqlx_err)?;

        if res.rows_affected() == 0 {
            return Err(AppError::Conflict(format!(
                "action {action_id} could not be reverted"
            )));
        }

        reverted.push(ActionDecisionResponse {
            id: *action_id,
            state: "proposed".to_string(),
            decided_by: user.name.clone(),
        });
    }

    let detail = json!({
        "count": unique_ids.len(),
        "action_ids": unique_ids,
    })
    .to_string();
    sqlx::query(
        "INSERT INTO audit_log (actor, action, target_type, target_id, detail)
         VALUES (?, 'action_batch_reverted', 'action', NULL, ?)",
    )
    .bind(&user.name)
    .bind(detail)
    .execute(&mut *tx)
    .await
    .map_err(map_sqlx_err)?;

    tx.commit().await.map_err(map_sqlx_err)?;

    Ok(BatchActionDecisionResponse {
        state: "proposed".to_string(),
        decided_by: user.name.clone(),
        actions: reverted,
    })
}
