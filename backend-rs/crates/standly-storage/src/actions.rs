use serde_json::Value;
use sqlx::{Row, SqlitePool};
use standly_domain::{
    Action, ActionDecisionRequest, ActionDecisionResponse, ActionKind, ActionState, AppError,
    AppResult, AuthUser,
};
use std::collections::HashMap;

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
            match tid {
                Some(id) => dir.allowed_backend_ids.contains(&id),
                None => user.role.scope == "all",
            }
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
    let target_row = sqlx::query("SELECT target_employee_id FROM actions WHERE id = ?")
        .bind(action_id)
        .fetch_optional(pool)
        .await
        .map_err(map_sqlx_err)?
        .ok_or_else(|| AppError::NotFound("action not found or already decided".into()))?;
    let target_employee_id: Option<i64> = target_row.get("target_employee_id");
    let dir = rbac::build_directory(pool, user).await?;
    let in_scope = match target_employee_id {
        Some(tid) => dir.allowed_backend_ids.contains(&tid),
        None => user.role.scope == "all",
    };
    if !in_scope {
        return Err(AppError::NotFound(
            "action not found or already decided".into(),
        ));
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
