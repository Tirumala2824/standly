use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::IntoResponse,
    routing::{get, patch, post},
    Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::Row;
use std::collections::{HashMap, HashSet};

use crate::auth::rbac::{self, AuthUser};
use crate::db::{audit_log, propose_action};
use crate::error::{AppError, AppResult};
use crate::state::AppState;

const LEAD_PERM: &str = "commitments:verify";

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/updates", get(list_updates))
        .route("/api/updates/:update_id", patch(correct_update))
        .route(
            "/api/updates/:update_id/corrections",
            get(update_corrections),
        )
        .route("/api/commitments", get(list_commitments))
        .route(
            "/api/commitments/:commitment_id/events",
            get(commitment_events),
        )
        .route(
            "/api/commitments/:commitment_id/verify",
            post(verify_commitment),
        )
        .route(
            "/api/commitments/:commitment_id/status",
            post(correct_commitment_status),
        )
        .route("/api/insights", get(list_insights))
        .route("/api/insights/:insight_id", get(insight_detail))
        .route("/api/insights/:insight_id/review", post(review_insight))
        .route("/api/actions", get(list_actions))
        .route("/api/actions/:action_id/decision", post(decide_action))
        .route("/api/promises", get(list_promises))
        .route("/api/promises/:promise_id/state", post(set_promise_state))
        .route("/api/dependencies/graph", get(dependency_graph))
        .route("/api/aliases", post(add_alias))
        .route("/api/quality", get(quality))
        .route("/api/timeline", get(timeline))
        .route("/api/reports/daily", get(daily_report))
        .route("/api/reports/daily.md", get(daily_report_md))
        .route("/api/voice/status", get(voice_status))
        .route("/api/voice/query", post(voice_query))
}

#[derive(Debug, Deserialize)]
struct UpdatesQuery {
    employee_id: Option<i64>,
    date: Option<String>,
}

async fn list_updates(
    State(state): State<AppState>,
    user: AuthUser,
    Query(q): Query<UpdatesQuery>,
) -> AppResult<Json<Vec<Value>>> {
    let dir = rbac::build_directory(&state.pool, &user).await?;
    if let Some(eid) = q.employee_id {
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
    .fetch_all(&state.pool)
    .await?;

    let mut out = Vec::new();
    for r in rows {
        let eid: i64 = r.get("employee_id");
        if !dir.allowed_backend_ids.contains(&eid) {
            continue;
        }
        if let Some(feid) = q.employee_id {
            if eid != feid {
                continue;
            }
        }
        let udate: String = r.get("update_date");
        if let Some(ref fdate) = q.date {
            if &udate != fdate {
                continue;
            }
        }
        let b: String = r.get("blockers");
        let d: String = r.get("dependencies");
        let ud: String = r.get("uncertain_dependencies");
        out.push(json!({
            "id": r.get::<i64, _>("id"),
            "employee_id": eid,
            "employee_name": r.get::<String, _>("employee_name"),
            "call_id": r.get::<Option<i64>, _>("call_id"),
            "call_source": r.get::<Option<String>, _>("call_source"),
            "update_date": udate,
            "yesterday_update": r.get::<Option<String>, _>("yesterday_update"),
            "previous_commitment_status": r.get::<String, _>("previous_commitment_status"),
            "today_plan": r.get::<Option<String>, _>("today_plan"),
            "blockers": serde_json::from_str::<Value>(&b).unwrap_or_else(|_| json!([])),
            "dependencies": serde_json::from_str::<Value>(&d).unwrap_or_else(|_| json!([])),
            "uncertain_dependencies": serde_json::from_str::<Value>(&ud).unwrap_or_else(|_| json!([])),
            "expected_date": r.get::<Option<String>, _>("expected_date"),
            "notes": r.get::<Option<String>, _>("notes"),
            "extraction_method": r.get::<String, _>("extraction_method"),
            "corrected": r.get::<i64, _>("corrected") != 0,
            "created_at": r.get::<String, _>("created_at"),
        }));
    }
    Ok(Json(out))
}

#[derive(Debug, Deserialize)]
struct UpdateCorrectionIn {
    yesterday_update: Option<String>,
    today_plan: Option<String>,
    blockers: Option<Vec<String>>,
    dependencies: Option<Vec<String>>,
    uncertain_dependencies: Option<Vec<String>>,
    previous_commitment_status: Option<String>,
    note: Option<String>,
}

async fn correct_update(
    State(state): State<AppState>,
    user: AuthUser,
    Path(update_id): Path<i64>,
    Json(body): Json<UpdateCorrectionIn>,
) -> AppResult<Json<Value>> {
    let row = sqlx::query(
        "SELECT u.*, e.name AS employee_name FROM updates u JOIN employees e ON e.id = u.employee_id WHERE u.id = ?",
    )
    .bind(update_id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(|| AppError::NotFound("update not found".into()))?;

    let emp_id: i64 = row.get("employee_id");
    let emp_name: String = row.get("employee_name");
    let own = emp_name.eq_ignore_ascii_case(&user.name);
    if !own {
        let dir = rbac::build_directory(&state.pool, &user).await?;
        if !user.has_permission(LEAD_PERM) || !dir.allowed_backend_ids.contains(&emp_id) {
            return Err(AppError::Forbidden(
                "Only the engineer or a Tech Lead in scope can correct this update".into(),
            ));
        }
    }

    let mut changed = false;
    if let Some(ref v) = body.yesterday_update {
        let old: Option<String> = row.get("yesterday_update");
        sqlx::query("INSERT INTO corrections (update_id, field, old_value, new_value, corrected_by) VALUES (?, 'yesterday_update', ?, ?, ?)")
            .bind(update_id).bind(old).bind(v).bind(&user.name).execute(&state.pool).await?;
        sqlx::query("UPDATE updates SET yesterday_update = ?, corrected = 1 WHERE id = ?")
            .bind(v)
            .bind(update_id)
            .execute(&state.pool)
            .await?;
        changed = true;
    }
    if let Some(ref v) = body.today_plan {
        let old: Option<String> = row.get("today_plan");
        sqlx::query("INSERT INTO corrections (update_id, field, old_value, new_value, corrected_by) VALUES (?, 'today_plan', ?, ?, ?)")
            .bind(update_id).bind(old).bind(v).bind(&user.name).execute(&state.pool).await?;
        sqlx::query("UPDATE updates SET today_plan = ?, corrected = 1 WHERE id = ?")
            .bind(v)
            .bind(update_id)
            .execute(&state.pool)
            .await?;
        changed = true;
    }
    if let Some(ref v) = body.blockers {
        let old: String = row.get("blockers");
        let new_s = serde_json::to_string(v).unwrap_or_else(|_| "[]".into());
        sqlx::query("INSERT INTO corrections (update_id, field, old_value, new_value, corrected_by) VALUES (?, 'blockers', ?, ?, ?)")
            .bind(update_id).bind(old).bind(&new_s).bind(&user.name).execute(&state.pool).await?;
        sqlx::query("UPDATE updates SET blockers = ?, corrected = 1 WHERE id = ?")
            .bind(&new_s)
            .bind(update_id)
            .execute(&state.pool)
            .await?;
        changed = true;
    }
    if let Some(ref v) = body.dependencies {
        let old: String = row.get("dependencies");
        let new_s = serde_json::to_string(v).unwrap_or_else(|_| "[]".into());
        sqlx::query("INSERT INTO corrections (update_id, field, old_value, new_value, corrected_by) VALUES (?, 'dependencies', ?, ?, ?)")
            .bind(update_id).bind(old).bind(&new_s).bind(&user.name).execute(&state.pool).await?;
        sqlx::query("UPDATE updates SET dependencies = ?, corrected = 1 WHERE id = ?")
            .bind(&new_s)
            .bind(update_id)
            .execute(&state.pool)
            .await?;
        changed = true;
    }
    if let Some(ref v) = body.uncertain_dependencies {
        let old: String = row.get("uncertain_dependencies");
        let new_s = serde_json::to_string(v).unwrap_or_else(|_| "[]".into());
        sqlx::query("INSERT INTO corrections (update_id, field, old_value, new_value, corrected_by) VALUES (?, 'uncertain_dependencies', ?, ?, ?)")
            .bind(update_id).bind(old).bind(&new_s).bind(&user.name).execute(&state.pool).await?;
        sqlx::query("UPDATE updates SET uncertain_dependencies = ?, corrected = 1 WHERE id = ?")
            .bind(&new_s)
            .bind(update_id)
            .execute(&state.pool)
            .await?;
        changed = true;
    }
    if let Some(ref v) = body.previous_commitment_status {
        let old: String = row.get("previous_commitment_status");
        sqlx::query("INSERT INTO corrections (update_id, field, old_value, new_value, corrected_by) VALUES (?, 'previous_commitment_status', ?, ?, ?)")
            .bind(update_id).bind(old).bind(v).bind(&user.name).execute(&state.pool).await?;
        sqlx::query(
            "UPDATE updates SET previous_commitment_status = ?, corrected = 1 WHERE id = ?",
        )
        .bind(v)
        .bind(update_id)
        .execute(&state.pool)
        .await?;
        changed = true;
    }

    if !changed {
        return Err(AppError::Unprocessable("nothing to correct".into()));
    }

    let uid_s = update_id.to_string();
    audit_log(
        &state.pool,
        &user.name,
        "update_corrected",
        "update",
        Some(&uid_s),
        body.note.as_deref(),
    )
    .await;

    let updated = sqlx::query("SELECT * FROM updates WHERE id = ?")
        .bind(update_id)
        .fetch_one(&state.pool)
        .await?;
    let b: String = updated.get("blockers");
    let d: String = updated.get("dependencies");
    let ud: String = updated.get("uncertain_dependencies");
    Ok(Json(json!({
        "id": update_id,
        "employee_id": emp_id,
        "update_date": updated.get::<String, _>("update_date"),
        "yesterday_update": updated.get::<Option<String>, _>("yesterday_update"),
        "today_plan": updated.get::<Option<String>, _>("today_plan"),
        "previous_commitment_status": updated.get::<String, _>("previous_commitment_status"),
        "blockers": serde_json::from_str::<Value>(&b).unwrap_or_else(|_| json!([])),
        "dependencies": serde_json::from_str::<Value>(&d).unwrap_or_else(|_| json!([])),
        "uncertain_dependencies": serde_json::from_str::<Value>(&ud).unwrap_or_else(|_| json!([])),
        "corrected": true,
    })))
}

async fn update_corrections(
    State(state): State<AppState>,
    user: AuthUser,
    Path(update_id): Path<i64>,
) -> AppResult<Json<Vec<Value>>> {
    let emp_id: Option<i64> = sqlx::query_scalar("SELECT employee_id FROM updates WHERE id = ?")
        .bind(update_id)
        .fetch_optional(&state.pool)
        .await?;
    let dir = rbac::build_directory(&state.pool, &user).await?;
    let Some(eid) = emp_id else {
        return Err(AppError::NotFound("update not found".into()));
    };
    if !dir.allowed_backend_ids.contains(&eid) {
        return Err(AppError::NotFound("update not found".into()));
    }
    let rows = sqlx::query("SELECT * FROM corrections WHERE update_id = ? ORDER BY id")
        .bind(update_id)
        .fetch_all(&state.pool)
        .await?;
    Ok(Json(
        rows.into_iter()
            .map(|r| {
                json!({
                    "id": r.get::<i64, _>("id"),
                    "update_id": update_id,
                    "field": r.get::<String, _>("field"),
                    "old_value": r.get::<Option<String>, _>("old_value"),
                    "new_value": r.get::<Option<String>, _>("new_value"),
                    "corrected_by": r.get::<String, _>("corrected_by"),
                    "created_at": r.get::<String, _>("created_at"),
                })
            })
            .collect(),
    ))
}

#[derive(Debug, Deserialize)]
struct CommitmentsQuery {
    as_of: Option<String>,
    employee_id: Option<i64>,
    #[serde(default)]
    include_events: bool,
}

async fn fetch_commitments(
    state: &AppState,
    as_of: &str,
    allowed_ids: &HashSet<i64>,
    filter_emp: Option<i64>,
    include_events: bool,
) -> AppResult<Vec<Value>> {
    let rows = sqlx::query(
        "SELECT c.*, e.name AS employee_name, u.update_date AS source_date
         FROM commitments c
         JOIN employees e ON e.id = c.employee_id
         LEFT JOIN updates u ON u.id = c.source_update_id
         WHERE (u.update_date IS NULL OR u.update_date <= ?)
         ORDER BY c.employee_id, c.id",
    )
    .bind(as_of)
    .fetch_all(&state.pool)
    .await?;

    let mut out = Vec::new();
    for r in rows {
        let eid: i64 = r.get("employee_id");
        if !allowed_ids.contains(&eid) {
            continue;
        }
        if let Some(feid) = filter_emp {
            if eid != feid {
                continue;
            }
        }
        let cid: i64 = r.get("id");
        let status: String = r.get("status");
        let expected: Option<String> = r.get("expected_date");
        let reported_done = r.get::<i64, _>("reported_done") != 0;
        let verified = r.get::<i64, _>("verified") != 0;
        let effective = if (status == "open" || status == "in_progress")
            && expected.as_deref().map(|d| d < as_of).unwrap_or(false)
        {
            "delayed"
        } else {
            status.as_str()
        };
        let verification_label = if verified {
            Some("Lead verified")
        } else if reported_done {
            Some("Reported done · not verified")
        } else {
            None
        };

        let mut item = json!({
            "id": cid,
            "employee_id": eid,
            "employee_name": r.get::<String, _>("employee_name"),
            "source_update_id": r.get::<Option<i64>, _>("source_update_id"),
            "source_date": r.get::<Option<String>, _>("source_date"),
            "description": r.get::<String, _>("description"),
            "expected_date": expected,
            "status": status,
            "effective_status": effective,
            "reported_done": reported_done,
            "verified": verified,
            "verification_method": r.get::<Option<String>, _>("verification_method"),
            "verified_by": r.get::<Option<String>, _>("verified_by"),
            "verified_at": r.get::<Option<String>, _>("verified_at"),
            "verification_label": verification_label,
            "blocker": r.get::<Option<String>, _>("blocker"),
        });

        if include_events {
            let evs = sqlx::query(
                "SELECT ce.*, COALESCE(ce.event_date, u.update_date) AS day
                 FROM commitment_events ce LEFT JOIN updates u ON u.id = ce.source_update_id
                 WHERE ce.commitment_id = ? ORDER BY ce.id",
            )
            .bind(cid)
            .fetch_all(&state.pool)
            .await?
            .into_iter()
            .map(|e| {
                json!({
                    "id": e.get::<i64, _>("id"),
                    "commitment_id": cid,
                    "status": e.get::<String, _>("status"),
                    "note": e.get::<Option<String>, _>("note"),
                    "day": e.get::<Option<String>, _>("day"),
                    "actor": e.get::<String, _>("actor"),
                })
            })
            .collect::<Vec<_>>();
            if let Some(obj) = item.as_object_mut() {
                obj.insert("events".into(), json!(evs));
            }
        }
        out.push(item);
    }
    Ok(out)
}

async fn list_commitments(
    State(state): State<AppState>,
    user: AuthUser,
    Query(q): Query<CommitmentsQuery>,
) -> AppResult<Json<Vec<Value>>> {
    let dir = rbac::build_directory(&state.pool, &user).await?;
    if let Some(eid) = q.employee_id {
        if !dir.allowed_backend_ids.contains(&eid) {
            return Err(AppError::Forbidden(format!(
                "Forbidden: role \"{}\" cannot view commitments for employee {eid}",
                user.role.label
            )));
        }
    }
    let as_of = q.as_of.unwrap_or_else(|| state.config.today_ist());
    let rows = fetch_commitments(
        &state,
        &as_of,
        &dir.allowed_backend_ids,
        q.employee_id,
        q.include_events,
    )
    .await?;
    Ok(Json(rows))
}

async fn commitment_events(
    State(state): State<AppState>,
    user: AuthUser,
    Path(commitment_id): Path<i64>,
) -> AppResult<Json<Vec<Value>>> {
    let emp_id: Option<i64> =
        sqlx::query_scalar("SELECT employee_id FROM commitments WHERE id = ?")
            .bind(commitment_id)
            .fetch_optional(&state.pool)
            .await?;
    let dir = rbac::build_directory(&state.pool, &user).await?;
    if emp_id
        .map(|id| !dir.allowed_backend_ids.contains(&id))
        .unwrap_or(true)
    {
        return Err(AppError::NotFound("commitment not found".into()));
    }
    let rows = sqlx::query(
        "SELECT ce.*, COALESCE(ce.event_date, u.update_date) AS day
         FROM commitment_events ce LEFT JOIN updates u ON u.id = ce.source_update_id
         WHERE ce.commitment_id = ? ORDER BY ce.id",
    )
    .bind(commitment_id)
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(
        rows.into_iter()
            .map(|e| {
                json!({
                    "id": e.get::<i64, _>("id"),
                    "commitment_id": commitment_id,
                    "status": e.get::<String, _>("status"),
                    "note": e.get::<Option<String>, _>("note"),
                    "day": e.get::<Option<String>, _>("day"),
                    "actor": e.get::<String, _>("actor"),
                })
            })
            .collect(),
    ))
}

async fn verify_commitment(
    State(state): State<AppState>,
    user: AuthUser,
    Path(commitment_id): Path<i64>,
) -> AppResult<Json<Value>> {
    user.require_permission(LEAD_PERM)?;
    let row = sqlx::query("SELECT employee_id, status FROM commitments WHERE id = ?")
        .bind(commitment_id)
        .fetch_optional(&state.pool)
        .await?
        .ok_or_else(|| AppError::NotFound("commitment not found".into()))?;
    let dir = rbac::build_directory(&state.pool, &user).await?;
    let eid: i64 = row.get("employee_id");
    if !dir.allowed_backend_ids.contains(&eid) {
        return Err(AppError::NotFound("commitment not found".into()));
    }
    let status: String = row.get("status");
    if status != "reported_done" {
        return Err(AppError::Conflict(
            "only a commitment reported done can be verified".into(),
        ));
    }
    sqlx::query(
        "UPDATE commitments SET verified = 1, verification_method = 'lead', verified_by = ?, verified_at = datetime('now'), updated_at = datetime('now') WHERE id = ?",
    )
    .bind(&user.name)
    .bind(commitment_id)
    .execute(&state.pool)
    .await?;
    sqlx::query(
        "INSERT INTO commitment_events (commitment_id, status, note, event_date, actor) VALUES (?, 'verified', ?, ?, ?)",
    )
    .bind(commitment_id)
    .bind(format!("verified by {}", user.name))
    .bind(state.config.today_ist())
    .bind(&user.name)
    .execute(&state.pool)
    .await?;
    let cid_s = commitment_id.to_string();
    audit_log(
        &state.pool,
        &user.name,
        "commitment_verified",
        "commitment",
        Some(&cid_s),
        None,
    )
    .await;
    Ok(Json(json!({
        "id": commitment_id,
        "verified": true,
        "verification_method": "lead",
        "verified_by": user.name,
    })))
}

#[derive(Debug, Deserialize)]
struct CommitmentStatusIn {
    status: String,
    note: Option<String>,
}

async fn correct_commitment_status(
    State(state): State<AppState>,
    user: AuthUser,
    Path(commitment_id): Path<i64>,
    Json(body): Json<CommitmentStatusIn>,
) -> AppResult<Json<Value>> {
    user.require_permission(LEAD_PERM)?;
    if !matches!(
        body.status.as_str(),
        "open" | "in_progress" | "reported_done"
    ) {
        return Err(AppError::Unprocessable(
            "status must be open, in_progress or reported_done".into(),
        ));
    }
    let row = sqlx::query("SELECT employee_id FROM commitments WHERE id = ?")
        .bind(commitment_id)
        .fetch_optional(&state.pool)
        .await?
        .ok_or_else(|| AppError::NotFound("commitment not found".into()))?;
    let dir = rbac::build_directory(&state.pool, &user).await?;
    if !dir
        .allowed_backend_ids
        .contains(&row.get::<i64, _>("employee_id"))
    {
        return Err(AppError::NotFound("commitment not found".into()));
    }
    sqlx::query(
        "UPDATE commitments SET status = ?, reported_done = ?, verified = CASE WHEN ? = 'reported_done' THEN verified ELSE 0 END, updated_at = datetime('now') WHERE id = ?",
    )
    .bind(&body.status)
    .bind(if body.status == "reported_done" { 1 } else { 0 })
    .bind(&body.status)
    .bind(commitment_id)
    .execute(&state.pool)
    .await?;
    sqlx::query(
        "INSERT INTO commitment_events (commitment_id, status, note, event_date, actor) VALUES (?, ?, ?, ?, ?)",
    )
    .bind(commitment_id)
    .bind(&body.status)
    .bind(body.note.unwrap_or_else(|| format!("corrected by {}", user.name)))
    .bind(state.config.today_ist())
    .bind(&user.name)
    .execute(&state.pool)
    .await?;
    Ok(Json(json!({ "id": commitment_id, "status": body.status })))
}

#[derive(Debug, Deserialize)]
struct AsOfQuery {
    as_of: Option<String>,
}

async fn compute_scoped_insights(
    state: &AppState,
    as_of: &str,
    allowed_names: &HashSet<String>,
    allowed_ids: &HashSet<i64>,
) -> AppResult<Vec<Value>> {
    let rows = sqlx::query(
        "SELECT u.id, u.employee_id, e.name AS employee_name, u.update_date, u.blockers, u.dependencies
         FROM updates u JOIN employees e ON e.id = u.employee_id
         WHERE u.update_date <= ? ORDER BY u.update_date, u.id",
    )
    .bind(as_of)
    .fetch_all(&state.pool)
    .await?;

    let mut updates_json = Vec::new();
    let mut names_map: serde_json::Map<String, Value> = serde_json::Map::new();
    for r in &rows {
        let eid: i64 = r.get("employee_id");
        let name: String = r.get("employee_name");
        names_map.insert(eid.to_string(), json!(name));
        let b: String = r.get("blockers");
        let d: String = r.get("dependencies");
        updates_json.push(json!({
            "id": r.get::<i64, _>("id"),
            "employee_id": eid,
            "update_date": r.get::<String, _>("update_date"),
            "blockers": serde_json::from_str::<Value>(&b).unwrap_or_else(|_| json!([])),
            "dependencies": serde_json::from_str::<Value>(&d).unwrap_or_else(|_| json!([])),
        }));
    }

    let mut insights: Vec<Value> = Vec::new();

    // Try delegating dependency detection & blocker clustering to Python AI service skills
    if let Ok(dep_res) = state
        .ai
        .execute_skill(
            "dependency-detection",
            json!({ "updates": updates_json, "names": names_map, "as_of": as_of }),
            None,
        )
        .await
    {
        if let Some(arr) = dep_res
            .pointer("/output/insights")
            .and_then(|v| v.as_array())
        {
            for ins in arr {
                insights.push(ins.clone());
            }
        }
    }

    if let Ok(blk_res) = state
        .ai
        .execute_skill(
            "blocker-clustering",
            json!({ "updates": updates_json, "names": names_map }),
            None,
        )
        .await
    {
        if let Some(arr) = blk_res
            .pointer("/output/clusters")
            .and_then(|v| v.as_array())
        {
            for rb in arr {
                if rb.get("unresolved").and_then(|v| v.as_bool()) != Some(true) {
                    continue;
                }
                let emp = rb
                    .get("employee")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Unknown");
                let eid = rb.get("employee_id").and_then(|v| v.as_i64()).unwrap_or(0);
                let first_uid = rb
                    .get("first_update_id")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(0);
                let blocker = rb.get("blocker").and_then(|v| v.as_str()).unwrap_or("");
                let days_reported = rb
                    .get("days_reported")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(2);
                let first_seen = rb
                    .get("first_seen")
                    .and_then(|v| v.as_str())
                    .unwrap_or(as_of);
                let last_seen = rb
                    .get("last_seen")
                    .and_then(|v| v.as_str())
                    .unwrap_or(as_of);
                let quotes = rb
                    .get("quotes")
                    .and_then(|v| v.as_array())
                    .cloned()
                    .unwrap_or_default();
                let evidence: Vec<Value> = quotes
                    .into_iter()
                    .map(|q| {
                        json!({
                            "update_id": q.get("update_id"),
                            "employee": emp,
                            "update_date": last_seen,
                            "quote": q.get("quote"),
                        })
                    })
                    .collect();
                insights.push(json!({
                    "kind": "recurring_blocker",
                    "subject_key": format!("recurring:{eid}:{first_uid}"),
                    "status": "confirmed",
                    "severity": rb.get("severity").and_then(|v| v.as_str()).unwrap_or("medium"),
                    "employees": [emp],
                    "employee_ids": [eid],
                    "title": format!("Recurring blocker for {emp}"),
                    "body": format!("\"{blocker}\" has been reported on {days_reported} days ({first_seen} to {last_seen}) and is still unresolved."),
                    "evidence": evidence,
                    "days_reported": days_reported,
                    "first_seen": first_seen,
                    "recommended_action": "Tech Lead should resolve this blocker or name an owner for it.",
                }));
            }
        }
    }

    // Add delayed commitments with evidence
    let commits = fetch_commitments(state, as_of, allowed_ids, None, false).await?;
    for c in commits {
        if c.get("effective_status").and_then(|v| v.as_str()) == Some("delayed")
            && c.get("source_update_id").and_then(|v| v.as_i64()).is_some()
        {
            let cid = c.get("id").and_then(|v| v.as_i64()).unwrap_or(0);
            let emp = c
                .get("employee_name")
                .and_then(|v| v.as_str())
                .unwrap_or("Unknown");
            let eid = c.get("employee_id").and_then(|v| v.as_i64()).unwrap_or(0);
            let desc = c.get("description").and_then(|v| v.as_str()).unwrap_or("");
            let exp = c
                .get("expected_date")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            insights.push(json!({
                "kind": "delayed_commitment",
                "subject_key": format!("delayed:{cid}"),
                "status": "confirmed",
                "severity": "high",
                "employees": [emp],
                "employee_ids": [eid],
                "commitment_id": cid,
                "title": format!("Past its expected date: {desc}"),
                "body": format!("{emp} expected this by {exp} and it is still unresolved. Reported status only; not verified."),
                "evidence": [{
                    "update_id": c.get("source_update_id"),
                    "employee": emp,
                    "update_date": c.get("source_date"),
                    "quote": desc,
                }],
                "recommended_action": format!("Tech Lead to check with {emp} what is in the way and reset the date if needed."),
            }));
        }
    }

    // Attach stable IDs, lifecycle state, and filter by RBAC scope + non-empty evidence (CLAUDE.md rule 1)
    let mut scoped = Vec::new();
    for mut ins in insights {
        let has_ev = ins
            .get("evidence")
            .and_then(|v| v.as_array())
            .map(|a| !a.is_empty())
            .unwrap_or(false);
        if !has_ev {
            continue;
        }
        let visible = ins
            .get("employees")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|e| e.as_str())
                    .any(|name| allowed_names.contains(&name.to_lowercase()))
            })
            .unwrap_or(false);
        if !visible {
            continue;
        }
        let subject_key = ins
            .get("subject_key")
            .and_then(|v| v.as_str())
            .unwrap_or("unknown")
            .to_string();
        use sha2::{Digest, Sha256};
        let mut h = Sha256::new();
        h.update(subject_key.as_bytes());
        let id = format!("ins-{}", &hex::encode(h.finalize())[..12]);

        let latest_review = sqlx::query(
            "SELECT decision, reason, note, edited_summary, reviewer_name, created_at
             FROM insight_reviews WHERE insight_id = ? ORDER BY id DESC LIMIT 1",
        )
        .bind(&id)
        .fetch_optional(&state.pool)
        .await?;

        let (state_str, needs_review, review_json) = if let Some(rev) = latest_review {
            let dec: String = rev.get("decision");
            let st = match dec.as_str() {
                "resolved" => "resolved",
                "dismissed" => "dismissed",
                "deferred" => "deferred",
                _ => "reviewed",
            };
            (
                st,
                false,
                Some(json!({
                    "decision": dec,
                    "reason": rev.get::<Option<String>, _>("reason"),
                    "note": rev.get::<Option<String>, _>("note"),
                    "edited_summary": rev.get::<Option<String>, _>("edited_summary"),
                    "reviewer_name": rev.get::<String, _>("reviewer_name"),
                    "created_at": rev.get::<String, _>("created_at"),
                })),
            )
        } else {
            ("open", true, None)
        };

        if ins.get("kind").and_then(|v| v.as_str()) == Some("circular_dependency") {
            if let Some(emps) = ins.get("employees").and_then(|v| v.as_array()) {
                if emps.len() >= 2 {
                    let a = emps[0].as_str().unwrap_or("Engineer A");
                    let b = emps[1].as_str().unwrap_or("Engineer B");
                    let desc = format!(
                        "Hold a 15-minute sync between {a} and {b} to agree the interface they are both waiting on."
                    );
                    let _ = propose_action(
                        &state.pool,
                        "coordinate_sync",
                        &desc,
                        Some(&id),
                        None,
                        None,
                        &json!({ "employees": [a, b] }),
                        Some(as_of),
                    )
                    .await;
                }
            }
        }

        if let Some(obj) = ins.as_object_mut() {
            obj.insert("id".into(), json!(id));
            obj.insert("state".into(), json!(state_str));
            obj.insert("needs_review".into(), json!(needs_review));
            obj.insert("is_new".into(), json!(true));
            obj.insert("first_seen_date".into(), json!(as_of));
            obj.insert("last_seen_date".into(), json!(as_of));
            if let Some(rv) = review_json {
                obj.insert("review".into(), rv);
            }
        }
        scoped.push(ins);
    }
    scoped.sort_by(|a, b| {
        let sev_rank = |v: &Value| match v.get("severity").and_then(|s| s.as_str()) {
            Some("high") => 0u8,
            Some("medium") => 1,
            Some("low") => 2,
            _ => 9,
        };
        let kind_rank = |v: &Value| match v.get("kind").and_then(|s| s.as_str()) {
            Some("circular_dependency") => 0u8,
            Some("delayed_commitment") => 1,
            Some("recurring_blocker") => 2,
            Some("ambiguous_dependency") => 3,
            Some("one_way_dependency") => 4,
            _ => 9,
        };
        let title_a = a.get("title").and_then(|s| s.as_str()).unwrap_or("");
        let title_b = b.get("title").and_then(|s| s.as_str()).unwrap_or("");
        (sev_rank(a), kind_rank(a), title_a).cmp(&(sev_rank(b), kind_rank(b), title_b))
    });
    Ok(scoped)
}

async fn list_insights(
    State(state): State<AppState>,
    user: AuthUser,
    Query(q): Query<AsOfQuery>,
) -> AppResult<Json<Vec<Value>>> {
    let dir = rbac::build_directory(&state.pool, &user).await?;
    let day = q.as_of.unwrap_or_else(|| state.config.today_ist());
    Ok(Json(
        compute_scoped_insights(&state, &day, &dir.allowed_names, &dir.allowed_backend_ids).await?,
    ))
}

async fn insight_detail(
    State(state): State<AppState>,
    user: AuthUser,
    Path(insight_id): Path<String>,
    Query(q): Query<AsOfQuery>,
) -> AppResult<Json<Value>> {
    let dir = rbac::build_directory(&state.pool, &user).await?;
    let day = q.as_of.unwrap_or_else(|| state.config.today_ist());
    let list =
        compute_scoped_insights(&state, &day, &dir.allowed_names, &dir.allowed_backend_ids).await?;
    list.into_iter()
        .find(|i| i.get("id").and_then(|v| v.as_str()) == Some(insight_id.as_str()))
        .map(Json)
        .ok_or_else(|| AppError::NotFound("insight not found for that date".into()))
}

#[derive(Debug, Deserialize)]
struct InsightReviewIn {
    decision: String,
    reason: Option<String>,
    note: Option<String>,
    edited_summary: Option<String>,
    as_of: String,
}

async fn review_insight(
    State(state): State<AppState>,
    user: AuthUser,
    Path(insight_id): Path<String>,
    Json(body): Json<InsightReviewIn>,
) -> AppResult<(StatusCode, Json<Value>)> {
    user.require_permission(LEAD_PERM)?;
    if !matches!(
        body.decision.as_str(),
        "accepted" | "dismissed" | "deferred" | "resolved" | "clarification_requested" | "edited"
    ) {
        return Err(AppError::Unprocessable("invalid review decision".into()));
    }
    let dir = rbac::build_directory(&state.pool, &user).await?;
    let list = compute_scoped_insights(
        &state,
        &body.as_of,
        &dir.allowed_names,
        &dir.allowed_backend_ids,
    )
    .await?;
    let insight = list
        .into_iter()
        .find(|i| i.get("id").and_then(|v| v.as_str()) == Some(insight_id.as_str()))
        .ok_or_else(|| AppError::NotFound("insight not found for that date".into()))?;

    let kind = insight
        .get("kind")
        .and_then(|v| v.as_str())
        .unwrap_or("unknown");
    let snapshot = serde_json::to_string(&insight).unwrap_or_else(|_| "{}".into());

    let res = sqlx::query(
        "INSERT INTO insight_reviews (insight_id, kind, decision, reason, note, edited_summary, reviewer_id, reviewer_name, insight_snapshot)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&insight_id)
    .bind(kind)
    .bind(&body.decision)
    .bind(&body.reason)
    .bind(&body.note)
    .bind(&body.edited_summary)
    .bind(&user.account_id)
    .bind(&user.name)
    .bind(snapshot)
    .execute(&state.pool)
    .await?;

    Ok((
        StatusCode::CREATED,
        Json(json!({
            "id": res.last_insert_rowid(),
            "insight_id": insight_id,
            "decision": body.decision,
            "reason": body.reason,
            "note": body.note,
            "edited_summary": body.edited_summary,
            "reviewer_name": user.name,
        })),
    ))
}

#[derive(Debug, Deserialize)]
struct ActionsQuery {
    state: Option<String>,
}

async fn list_actions(
    State(state): State<AppState>,
    user: AuthUser,
    Query(q): Query<ActionsQuery>,
) -> AppResult<Json<Vec<Value>>> {
    let dir = rbac::build_directory(&state.pool, &user).await?;
    let rows = if let Some(ref st) = q.state {
        sqlx::query("SELECT a.*, e.name AS target_name FROM actions a LEFT JOIN employees e ON e.id = a.target_employee_id WHERE a.state = ? ORDER BY CASE a.state WHEN 'proposed' THEN 0 ELSE 1 END, a.id DESC")
            .bind(st)
            .fetch_all(&state.pool)
            .await?
    } else {
        sqlx::query("SELECT a.*, e.name AS target_name FROM actions a LEFT JOIN employees e ON e.id = a.target_employee_id ORDER BY CASE a.state WHEN 'proposed' THEN 0 ELSE 1 END, a.id DESC")
            .fetch_all(&state.pool)
            .await?
    };

    let out = rows
        .into_iter()
        .filter(|r| {
            let tid: Option<i64> = r.get("target_employee_id");
            tid.map(|id| dir.allowed_backend_ids.contains(&id))
                .unwrap_or(true)
        })
        .map(|r| {
            let p: String = r.get("payload");
            let kind: String = r.get("kind");
            let executes = match kind.as_str() {
                "coordinate_sync" => "Records your approval only. No calendar is connected; book the sync yourself.",
                "follow_up_question" => "Adds this question to the engineer's next Standly call.",
                "relay_eta" => "Adds a short paraphrase of the ETA to the waiting engineer's next Standly call.",
                _ => "Records your approval.",
            };
            json!({
                "id": r.get::<i64, _>("id"),
                "insight_id": r.get::<Option<String>, _>("insight_id"),
                "promise_id": r.get::<Option<i64>, _>("promise_id"),
                "kind": kind,
                "description": r.get::<String, _>("description"),
                "target_employee_id": r.get::<Option<i64>, _>("target_employee_id"),
                "target_name": r.get::<Option<String>, _>("target_name"),
                "payload": serde_json::from_str::<Value>(&p).unwrap_or_else(|_| json!({})),
                "state": r.get::<String, _>("state"),
                "decided_by": r.get::<Option<String>, _>("decided_by"),
                "decided_at": r.get::<Option<String>, _>("decided_at"),
                "decision_note": r.get::<Option<String>, _>("decision_note"),
                "created_date": r.get::<Option<String>, _>("created_date"),
                "executes": executes,
            })
        })
        .collect();
    Ok(Json(out))
}

#[derive(Debug, Deserialize)]
struct ActionDecisionIn {
    decision: String,
    note: Option<String>,
}

async fn decide_action(
    State(state): State<AppState>,
    user: AuthUser,
    Path(action_id): Path<i64>,
    Json(body): Json<ActionDecisionIn>,
) -> AppResult<Json<Value>> {
    user.require_permission(LEAD_PERM)?;
    if body.decision != "approved" && body.decision != "rejected" {
        return Err(AppError::Unprocessable(
            "decision must be approved or rejected".into(),
        ));
    }
    let res = sqlx::query(
        "UPDATE actions SET state = ?, decided_by = ?, decided_at = datetime('now'), decision_note = ? WHERE id = ? AND state = 'proposed'",
    )
    .bind(&body.decision)
    .bind(&user.name)
    .bind(&body.note)
    .bind(action_id)
    .execute(&state.pool)
    .await?;
    if res.rows_affected() == 0 {
        return Err(AppError::NotFound(
            "action not found or already decided".into(),
        ));
    }
    Ok(Json(
        json!({ "id": action_id, "state": body.decision, "decided_by": user.name }),
    ))
}

async fn list_promises(
    State(state): State<AppState>,
    user: AuthUser,
    Query(q): Query<AsOfQuery>,
) -> AppResult<Json<Vec<Value>>> {
    let dir = rbac::build_directory(&state.pool, &user).await?;
    let as_of = q.as_of.unwrap_or_else(|| state.config.today_ist());
    let rows = sqlx::query(
        "SELECT p.*, o.name AS owner_name, b.name AS beneficiary_name, u.update_date AS source_date
         FROM promises p JOIN employees o ON o.id = p.owner_id JOIN employees b ON b.id = p.beneficiary_id
         LEFT JOIN updates u ON u.id = p.source_update_id
         WHERE p.created_date IS NULL OR p.created_date <= ? ORDER BY p.id DESC",
    )
    .bind(&as_of)
    .fetch_all(&state.pool)
    .await?;
    let out = rows
        .into_iter()
        .filter(|r| {
            dir.allowed_backend_ids
                .contains(&r.get::<i64, _>("owner_id"))
                || dir
                    .allowed_backend_ids
                    .contains(&r.get::<i64, _>("beneficiary_id"))
        })
        .map(|r| {
            let st: String = r.get("state");
            json!({
                "id": r.get::<i64, _>("id"),
                "owner_id": r.get::<i64, _>("owner_id"),
                "owner_name": r.get::<String, _>("owner_name"),
                "beneficiary_id": r.get::<i64, _>("beneficiary_id"),
                "beneficiary_name": r.get::<String, _>("beneficiary_name"),
                "subject": r.get::<String, _>("subject"),
                "due_date": r.get::<Option<String>, _>("due_date"),
                "due_time": r.get::<Option<String>, _>("due_time"),
                "source_update_id": r.get::<Option<i64>, _>("source_update_id"),
                "quote": r.get::<Option<String>, _>("quote"),
                "state": st,
                "effective_state": st,
                "created_date": r.get::<Option<String>, _>("created_date"),
            })
        })
        .collect();
    Ok(Json(out))
}

#[derive(Debug, Deserialize)]
struct PromiseStateIn {
    state: String,
}

async fn ensure_promise_in_scope(
    pool: &sqlx::SqlitePool,
    user: &AuthUser,
    promise_id: i64,
) -> AppResult<()> {
    let dir = rbac::build_directory(pool, user).await?;
    let row = sqlx::query("SELECT owner_id, beneficiary_id FROM promises WHERE id = ?")
        .bind(promise_id)
        .fetch_optional(pool)
        .await?
        .ok_or_else(|| AppError::NotFound("promise not found".into()))?;
    let owner_id: i64 = row.get("owner_id");
    let beneficiary_id: i64 = row.get("beneficiary_id");
    if !dir.allowed_backend_ids.contains(&owner_id)
        && !dir.allowed_backend_ids.contains(&beneficiary_id)
    {
        return Err(AppError::NotFound("promise not found".into()));
    }
    Ok(())
}

async fn set_promise_state(
    State(state): State<AppState>,
    user: AuthUser,
    Path(promise_id): Path<i64>,
    Json(body): Json<PromiseStateIn>,
) -> AppResult<Json<Value>> {
    user.require_permission(LEAD_PERM)?;
    if !matches!(body.state.as_str(), "open" | "delivered" | "cancelled") {
        return Err(AppError::Unprocessable("invalid promise state".into()));
    }
    ensure_promise_in_scope(&state.pool, &user, promise_id).await?;
    let res =
        sqlx::query("UPDATE promises SET state = ?, updated_at = datetime('now') WHERE id = ?")
            .bind(&body.state)
            .bind(promise_id)
            .execute(&state.pool)
            .await?;
    if res.rows_affected() == 0 {
        return Err(AppError::NotFound("promise not found".into()));
    }
    Ok(Json(json!({ "id": promise_id, "state": body.state })))
}

async fn dependency_graph(
    State(state): State<AppState>,
    user: AuthUser,
    Query(q): Query<AsOfQuery>,
) -> AppResult<Json<Value>> {
    let dir = rbac::build_directory(&state.pool, &user).await?;
    let day = q.as_of.unwrap_or_else(|| state.config.today_ist());
    let rows = sqlx::query(
        "SELECT u.id, u.employee_id, e.name AS employee_name, u.update_date, u.blockers, u.dependencies
         FROM updates u JOIN employees e ON e.id = u.employee_id WHERE u.update_date <= ?",
    )
    .bind(&day)
    .fetch_all(&state.pool)
    .await?;

    let mut updates_json = Vec::new();
    let mut names_map: serde_json::Map<String, Value> = serde_json::Map::new();
    for r in rows {
        let eid: i64 = r.get("employee_id");
        names_map.insert(eid.to_string(), json!(r.get::<String, _>("employee_name")));
        let b: String = r.get("blockers");
        let d: String = r.get("dependencies");
        updates_json.push(json!({
            "id": r.get::<i64, _>("id"),
            "employee_id": eid,
            "update_date": r.get::<String, _>("update_date"),
            "blockers": serde_json::from_str::<Value>(&b).unwrap_or_else(|_| json!([])),
            "dependencies": serde_json::from_str::<Value>(&d).unwrap_or_else(|_| json!([])),
        }));
    }

    if let Ok(res) = state
        .ai
        .execute_skill(
            "dependency-detection",
            json!({ "updates": updates_json, "names": names_map, "as_of": day }),
            None,
        )
        .await
    {
        if let Some(mut graph) = res.pointer("/output/graph").cloned() {
            if let Some(edges) = graph.get("edges").and_then(|v| v.as_array()) {
                let filtered: Vec<Value> = edges
                    .iter()
                    .filter(|e| {
                        let f = e.get("from_id").and_then(|v| v.as_i64()).unwrap_or(-1);
                        let t = e.get("to_id").and_then(|v| v.as_i64()).unwrap_or(-1);
                        dir.allowed_backend_ids.contains(&f) || dir.allowed_backend_ids.contains(&t)
                    })
                    .cloned()
                    .collect();
                if let Some(obj) = graph.as_object_mut() {
                    obj.insert("edges".into(), json!(filtered));
                    obj.insert("promises".into(), json!([]));
                }
            }
            return Ok(Json(graph));
        }
    }

    Ok(Json(
        json!({ "as_of": day, "nodes": [], "edges": [], "promises": [] }),
    ))
}

#[derive(Debug, Deserialize)]
struct AliasIn {
    alias: String,
    employee_id: i64,
    speaker_id: Option<i64>,
}

async fn add_alias(
    State(state): State<AppState>,
    user: AuthUser,
    Json(body): Json<AliasIn>,
) -> AppResult<(StatusCode, Json<Value>)> {
    user.require_permission(LEAD_PERM)?;
    let dir = rbac::build_directory(&state.pool, &user).await?;
    if !dir.allowed_backend_ids.contains(&body.employee_id) {
        return Err(AppError::NotFound("employee not found".into()));
    }
    sqlx::query(
        "INSERT INTO person_aliases (alias, employee_id, speaker_id, source) VALUES (?, ?, ?, 'lead')
         ON CONFLICT (alias, speaker_id) DO UPDATE SET employee_id = excluded.employee_id",
    )
    .bind(body.alias.trim())
    .bind(body.employee_id)
    .bind(body.speaker_id)
    .execute(&state.pool)
    .await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({
            "alias": body.alias.trim(),
            "employee_id": body.employee_id,
            "speaker_id": body.speaker_id,
        })),
    ))
}

async fn quality(State(state): State<AppState>, user: AuthUser) -> AppResult<Json<Value>> {
    user.require_permission(LEAD_PERM)?;
    let dir = rbac::build_directory(&state.pool, &user).await?;

    let review_rows = sqlx::query(
        "SELECT r.kind, r.decision, r.insight_snapshot FROM insight_reviews r
         JOIN (SELECT insight_id, MAX(id) AS last_id FROM insight_reviews
               WHERE decision != 'edited' GROUP BY insight_id) l ON l.last_id = r.id",
    )
    .fetch_all(&state.pool)
    .await?;

    let mut by_kind_map: std::collections::BTreeMap<String, HashMap<String, i64>> =
        std::collections::BTreeMap::new();
    for r in review_rows {
        let snapshot_str: Option<String> = r.get("insight_snapshot");
        let snapshot: Value = snapshot_str
            .as_deref()
            .and_then(|s| serde_json::from_str(s).ok())
            .unwrap_or_else(|| json!({}));
        let visible = snapshot
            .get("employees")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|e| e.as_str())
                    .any(|name| dir.allowed_names.contains(&name.to_lowercase()))
            })
            .unwrap_or(false);
        if !visible {
            continue;
        }
        let kind: String = r.get("kind");
        let decision: String = r.get("decision");
        let entry = by_kind_map.entry(kind).or_insert_with(|| {
            let mut m = HashMap::new();
            for d in [
                "accepted",
                "dismissed",
                "resolved",
                "deferred",
                "clarification_requested",
            ] {
                m.insert(d.to_string(), 0);
            }
            m
        });
        *entry.entry(decision).or_insert(0) += 1;
    }

    let by_kind: Vec<Value> = by_kind_map
        .into_iter()
        .map(|(kind, counts)| {
            let accepted = *counts.get("accepted").unwrap_or(&0);
            let dismissed = *counts.get("dismissed").unwrap_or(&0);
            let resolved = *counts.get("resolved").unwrap_or(&0);
            let deferred = *counts.get("deferred").unwrap_or(&0);
            let clarification_requested = *counts.get("clarification_requested").unwrap_or(&0);
            let reviewed: i64 = counts.values().sum();
            let judged = accepted + dismissed;
            let acceptance = if judged > 0 {
                Some(((accepted as f64 / judged as f64) * 1000.0).round() / 1000.0)
            } else {
                None
            };
            json!({
                "kind": kind,
                "reviewed": reviewed,
                "accepted": accepted,
                "dismissed": dismissed,
                "resolved": resolved,
                "deferred": deferred,
                "clarification_requested": clarification_requested,
                "acceptance": acceptance,
            })
        })
        .collect();

    let corr_rows = sqlx::query(
        "SELECT c.field, u.employee_id FROM corrections c JOIN updates u ON u.id = c.update_id",
    )
    .fetch_all(&state.pool)
    .await?;
    let mut corr_counts: HashMap<String, i64> = HashMap::new();
    for r in corr_rows {
        let eid: i64 = r.get("employee_id");
        if dir.allowed_backend_ids.contains(&eid) {
            *corr_counts.entry(r.get::<String, _>("field")).or_insert(0) += 1;
        }
    }
    let mut corr_vec: Vec<(String, i64)> = corr_counts.into_iter().collect();
    corr_vec.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let corrs: Vec<Value> = corr_vec
        .into_iter()
        .map(|(field, n)| json!({ "field": field, "n": n }))
        .collect();

    Ok(Json(json!({ "by_kind": by_kind, "corrections": corrs })))
}

#[derive(Debug, Deserialize)]
struct DateQuery {
    date: Option<String>,
    team: Option<String>,
}

async fn timeline(
    State(state): State<AppState>,
    user: AuthUser,
    Query(q): Query<DateQuery>,
) -> AppResult<Json<Vec<Value>>> {
    let dir = rbac::build_directory(&state.pool, &user).await?;
    let day = q.date.unwrap_or_else(|| state.config.today_ist());
    let rows = sqlx::query(
        "SELECT u.id, u.employee_id, e.name, u.blockers, u.call_id, c.source, u.created_at
         FROM updates u JOIN employees e ON e.id = u.employee_id
         LEFT JOIN calls c ON c.id = u.call_id WHERE u.update_date = ? ORDER BY u.id DESC",
    )
    .bind(&day)
    .fetch_all(&state.pool)
    .await?;
    let mut events = Vec::new();
    for r in rows {
        let eid: i64 = r.get("employee_id");
        if !dir.allowed_backend_ids.contains(&eid) {
            continue;
        }
        let b_s: String = r.get("blockers");
        let blockers: Vec<String> = serde_json::from_str(&b_s).unwrap_or_default();
        events.push(json!({
            "type": "update",
            "at": r.get::<String, _>("created_at"),
            "employee": r.get::<String, _>("name"),
            "update_id": r.get::<i64, _>("id"),
            "call_id": r.get::<Option<i64>, _>("call_id"),
            "source": r.get::<Option<String>, _>("source"),
            "text": if blockers.is_empty() {
                "Update recorded".to_string()
            } else {
                format!("{} blocker(s) reported", blockers.len())
            },
        }));
    }
    Ok(Json(events))
}

async fn build_daily_report_value(
    state: &AppState,
    user: &AuthUser,
    day: &str,
    team: Option<&str>,
) -> AppResult<Value> {
    let dir = rbac::build_directory(&state.pool, user).await?;
    let emp_rows = sqlx::query("SELECT id, name, role, consent, skip_date FROM employees")
        .fetch_all(&state.pool)
        .await?;

    let mut scoped_ids: HashSet<i64> = HashSet::new();
    let mut emp_names: HashMap<i64, String> = HashMap::new();
    let mut eligible = Vec::new();
    let mut skipped = Vec::new();

    for r in emp_rows {
        let id: i64 = r.get("id");
        if !dir.allowed_backend_ids.contains(&id) {
            continue;
        }
        let role: Option<String> = r.get("role");
        if let Some(t) = team {
            if !rbac::parse_team(role.as_deref()).eq_ignore_ascii_case(t) {
                continue;
            }
        }
        let name: String = r.get("name");
        scoped_ids.insert(id);
        emp_names.insert(id, name.clone());
        let consent = r.get::<i64, _>("consent") != 0;
        let skip_date: Option<String> = r.get("skip_date");
        if skip_date.as_deref() == Some(day) {
            skipped.push(json!({ "employee_id": id, "employee": name }));
        } else if consent {
            eligible.push((id, name));
        }
    }

    let updates_rows =
        sqlx::query("SELECT * FROM updates WHERE update_date <= ? ORDER BY update_date, id")
            .bind(day)
            .fetch_all(&state.pool)
            .await?;
    let mut latest_by_emp: HashMap<i64, Value> = HashMap::new();
    let mut updates_today = 0usize;
    let mut blockers_today = 0usize;
    let mut reported_today: HashSet<i64> = HashSet::new();

    for r in updates_rows {
        let eid: i64 = r.get("employee_id");
        if !scoped_ids.contains(&eid) {
            continue;
        }
        let udate: String = r.get("update_date");
        let b_s: String = r.get("blockers");
        let blockers: Vec<String> = serde_json::from_str(&b_s).unwrap_or_default();
        if udate == day {
            updates_today += 1;
            blockers_today += blockers.len();
            reported_today.insert(eid);
        }
        latest_by_emp.insert(
            eid,
            json!({
                "employee_id": eid,
                "employee": emp_names.get(&eid).cloned().unwrap_or_default(),
                "latest_update_date": udate,
                "yesterday_update": r.get::<Option<String>, _>("yesterday_update"),
                "today_plan": r.get::<Option<String>, _>("today_plan"),
                "blockers": blockers,
                "source_update_id": r.get::<i64, _>("id"),
                "call_id": r.get::<Option<i64>, _>("call_id"),
                "reported_today": udate == day,
            }),
        );
    }

    let commits = fetch_commitments(state, day, &scoped_ids, None, false).await?;
    let incomplete = commits
        .iter()
        .filter(|c| {
            matches!(
                c.get("effective_status").and_then(|v| v.as_str()),
                Some("open" | "in_progress" | "delayed")
            )
        })
        .count();
    let awaiting_verification = commits
        .iter()
        .filter(|c| {
            c.get("reported_done").and_then(|v| v.as_bool()) == Some(true)
                && c.get("verified").and_then(|v| v.as_bool()) != Some(true)
        })
        .count();

    let insights = compute_scoped_insights(state, day, &dir.allowed_names, &scoped_ids).await?;
    let not_called_yet: Vec<Value> = eligible
        .iter()
        .filter(|(id, _)| !reported_today.contains(id))
        .map(|(id, name)| json!({ "employee_id": id, "employee": name }))
        .collect();

    let mut team_rows: Vec<Value> = latest_by_emp.into_values().collect();
    team_rows.sort_by_key(|v| v.get("employee_id").and_then(|x| x.as_i64()).unwrap_or(0));
    let active_blockers: usize = team_rows
        .iter()
        .filter_map(|t| {
            t.get("blockers")
                .and_then(|b| b.as_array())
                .map(|a| a.len())
        })
        .sum();

    Ok(json!({
        "date": day,
        "team_filter": team,
        "summary": {
            "employees_registered": scoped_ids.len(),
            "eligible_engineers": eligible.len(),
            "calls_completed": reported_today.len(),
            "calls_pending": 0,
            "calls_failed": 0,
            "not_called_yet": not_called_yet.len(),
            "skipped_today": skipped.len(),
            "updates_today": updates_today,
            "blockers_reported_today": blockers_today,
            "active_blockers": active_blockers,
            "commitments_incomplete": incomplete,
            "awaiting_verification": awaiting_verification,
            "insight_count": insights.len(),
            "new_insights": insights.len(),
            "needs_review": insights.iter().filter(|i| i.get("needs_review").and_then(|v| v.as_bool()) == Some(true)).count(),
        },
        "definitions": {
            "eligible_engineers": "In scope, consented, and not skipping this day.",
            "calls_completed": "Calls that produced a structured update dated this day.",
            "calls_pending": "Calls placed this day still waiting on Bolna.",
            "calls_failed": "Calls placed this day that failed or had no response.",
            "active_blockers": "Blockers in each person's latest update.",
            "new_insights": "Insights first detected on this day.",
        },
        "not_called_yet": not_called_yet,
        "skipped": skipped,
        "key_insights": insights.iter().filter_map(|i| i.get("title").cloned()).collect::<Vec<_>>(),
        "recommended_actions": insights.iter().filter_map(|i| i.get("recommended_action").cloned()).collect::<Vec<_>>(),
        "insights": insights,
        "team": team_rows,
    }))
}

async fn daily_report(
    State(state): State<AppState>,
    user: AuthUser,
    Query(q): Query<DateQuery>,
) -> AppResult<Json<Value>> {
    let day = q.date.unwrap_or_else(|| state.config.today_ist());
    Ok(Json(
        build_daily_report_value(&state, &user, &day, q.team.as_deref()).await?,
    ))
}

async fn daily_report_md(
    State(state): State<AppState>,
    user: AuthUser,
    Query(q): Query<DateQuery>,
) -> AppResult<impl IntoResponse> {
    let day = q.date.unwrap_or_else(|| state.config.today_ist());
    let report = build_daily_report_value(&state, &user, &day, q.team.as_deref()).await?;
    if let Ok(res) = state
        .ai
        .execute_skill(
            "daily-brief-synthesis",
            json!({
                "date": day,
                "summary": report.get("summary"),
                "insights": report.get("insights"),
                "team_filter": q.team,
            }),
            None,
        )
        .await
    {
        if let Some(md) = res.pointer("/output/markdown").and_then(|v| v.as_str()) {
            return Ok((
                [("content-type", "text/plain; charset=utf-8")],
                md.to_string(),
            ));
        }
    }
    let fallback = format!(
        "# Standly daily brief · {day}\n\n_Advisory only. Reported completion is not verified completion._\n"
    );
    Ok(([("content-type", "text/plain; charset=utf-8")], fallback))
}

async fn voice_status(State(state): State<AppState>, user: AuthUser) -> Json<Value> {
    let configured = state.config.bolna_api_key.is_some() && state.config.bolna_agent_id.is_some();
    let mode = if state.config.bolna_live() && configured {
        "live"
    } else if state.config.is_demo() {
        "simulated"
    } else {
        "dry_run"
    };
    Json(json!({
        "provider": "bolna",
        "mode": mode,
        "app_mode": state.config.mode.as_str(),
        "configured": configured,
        "baseUrl": state.config.bolna_base_url,
        "callingWindowDefault": state.config.calling_window,
        "canInitiateCalls": user.has_permission("calls:initiate"),
        "canUseVoice": user.has_permission("voice:use"),
    }))
}

#[derive(Debug, Deserialize)]
struct VoiceQueryIn {
    question: String,
    date: Option<String>,
}

async fn voice_query(
    State(state): State<AppState>,
    user: AuthUser,
    Json(body): Json<VoiceQueryIn>,
) -> AppResult<Json<Value>> {
    user.require_permission("voice:use")?;
    let day = body.date.unwrap_or_else(|| state.config.today_ist());
    let dir = rbac::build_directory(&state.pool, &user).await?;
    let insights =
        compute_scoped_insights(&state, &day, &dir.allowed_names, &dir.allowed_backend_ids).await?;
    let commits = fetch_commitments(&state, &day, &dir.allowed_backend_ids, None, false).await?;
    let updates_rows = sqlx::query(
        "SELECT u.*, e.name AS employee_name FROM updates u JOIN employees e ON e.id = u.employee_id ORDER BY u.update_date DESC, u.id DESC",
    )
    .fetch_all(&state.pool)
    .await?;
    let updates: Vec<Value> = updates_rows
        .into_iter()
        .filter(|r| {
            dir.allowed_backend_ids
                .contains(&r.get::<i64, _>("employee_id"))
        })
        .map(|r| {
            let b: String = r.get("blockers");
            json!({
                "id": r.get::<i64, _>("id"),
                "employee_id": r.get::<i64, _>("employee_id"),
                "employee_name": r.get::<String, _>("employee_name"),
                "call_id": r.get::<Option<i64>, _>("call_id"),
                "update_date": r.get::<String, _>("update_date"),
                "yesterday_update": r.get::<Option<String>, _>("yesterday_update"),
                "today_plan": r.get::<Option<String>, _>("today_plan"),
                "blockers": serde_json::from_str::<Value>(&b).unwrap_or_else(|_| json!([])),
            })
        })
        .collect();

    if let Ok(res) = state
        .ai
        .execute_skill(
            "ask-standly",
            json!({
                "question": body.question,
                "date": day,
                "updates": updates,
                "insights": insights,
                "commitments": commits,
            }),
            None,
        )
        .await
    {
        if let Some(out) = res.get("output") {
            return Ok(Json(out.clone()));
        }
    }

    Ok(Json(json!({
        "question": body.question,
        "lead": "AI service unavailable",
        "spoken": "The Standly AI service is currently unreachable; no answer was guessed.",
        "items": [],
        "sources": [],
        "matchedInsightId": null,
        "handledBy": "rust-fallback",
        "intent": "none",
        "date": day,
        "grounded": false,
    })))
}
