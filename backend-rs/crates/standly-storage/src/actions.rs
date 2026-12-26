use serde_json::Value;
use sqlx::{QueryBuilder, Row, Sqlite, SqlitePool};
use standly_domain::{
    Action, ActionCounts, ActionDecisionRequest, ActionDecisionResponse, ActionKind, ActionState,
    AppError, AppResult, AuthUser,
};
use std::collections::{HashMap, HashSet};

use crate::{map_sqlx_err, rbac};

const LEAD_PERM: &str = "commitments:verify";

#[derive(Debug, Default, Clone)]
pub struct ActionListFilter<'a> {
    pub state: Option<&'a str>,
    pub exclude_state: Option<&'a str>,
    pub limit: Option<usize>,
}

fn push_action_rbac_filter(qb: &mut QueryBuilder<'_, Sqlite>, allowed_ids: &HashSet<i64>) {
    if allowed_ids.is_empty() {
        qb.push(" AND a.target_employee_id IS NULL");
    } else {
        qb.push(" AND (a.target_employee_id IS NULL OR a.target_employee_id IN (");
        let mut separated = qb.separated(", ");
        for id in allowed_ids {
            separated.push_bind(*id);
        }
        separated.push_unseparated("))");
    }
}

pub async fn list_actions(
    pool: &SqlitePool,
    user: &AuthUser,
    state_filter: Option<&str>,
) -> AppResult<Vec<Action>> {
    list_actions_filtered(
        pool,
        user,
        &ActionListFilter {
            state: state_filter,
            ..Default::default()
        },
    )
    .await
}

pub async fn list_actions_filtered(
    pool: &SqlitePool,
    user: &AuthUser,
    filter: &ActionListFilter<'_>,
) -> AppResult<Vec<Action>> {
    if filter.limit == Some(0) {
        return Ok(Vec::new());
    }
    let dir = rbac::build_directory(pool, user).await?;
    let mut qb: QueryBuilder<'_, Sqlite> = QueryBuilder::new(
        "SELECT a.*, e.name AS target_name
         FROM actions a LEFT JOIN employees e ON e.id = a.target_employee_id
         WHERE 1=1",
    );

    push_action_rbac_filter(&mut qb, &dir.allowed_backend_ids);

    if let Some(st) = filter.state.map(str::trim).filter(|s| !s.is_empty()) {
        qb.push(" AND a.state = ").push_bind(st.to_string());
    }
    if let Some(ex) = filter
        .exclude_state
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        qb.push(" AND a.state != ").push_bind(ex.to_string());
    }

    qb.push(" ORDER BY a.id DESC");

    if let Some(limit) = filter.limit {
        qb.push(" LIMIT ").push_bind(limit as i64);
    }

    let rows = qb.build().fetch_all(pool).await.map_err(map_sqlx_err)?;

    Ok(rows
        .into_iter()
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

pub async fn action_counts(pool: &SqlitePool, user: &AuthUser) -> AppResult<ActionCounts> {
    let dir = rbac::build_directory(pool, user).await?;
    let mut qb: QueryBuilder<'_, Sqlite> = QueryBuilder::new(
        "SELECT COUNT(*) AS total,
                COALESCE(SUM(CASE WHEN a.state = 'proposed' THEN 1 ELSE 0 END), 0) AS proposed,
                COALESCE(SUM(CASE WHEN a.state != 'proposed' THEN 1 ELSE 0 END), 0) AS decided
         FROM actions a
         WHERE 1=1",
    );
    push_action_rbac_filter(&mut qb, &dir.allowed_backend_ids);
    let row = qb.build().fetch_one(pool).await.map_err(map_sqlx_err)?;
    Ok(ActionCounts {
        all: row.get("total"),
        proposed: row.get("proposed"),
        decided: row.get("decided"),
    })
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
