use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    routing::{get, post},
    Json, Router,
};
use serde::Deserialize;
use serde_json::Value;
use standly_domain::{
    AddAliasRequest, AliasResponse, AppError, Commitment, DependencyGraphData, Insight,
    InsightReviewCreatedResponse, InsightReviewRequest, SkillExecuteRequest,
};
use std::collections::{HashMap, HashSet};

use crate::auth::rbac::{self, ApiAuthUser};
use crate::error::AppResult;
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/insights", get(list_insights))
        .route("/api/insights/:insight_id", get(insight_detail))
        .route("/api/insights/:insight_id/review", post(review_insight))
        .route("/api/dependencies/graph", get(dependency_graph))
        .route("/api/aliases", post(add_alias))
}

#[derive(Debug, Deserialize)]
struct AsOfQuery {
    as_of: Option<String>,
}

const DEPENDENCY_WINDOW_DAYS: i64 = 3;

pub async fn compute_scoped_insights(
    state: &AppState,
    as_of: &str,
    allowed_names: &HashSet<String>,
    allowed_ids: &HashSet<i64>,
) -> AppResult<Vec<Insight>> {
    compute_scoped_insights_with_commitments(state, as_of, allowed_names, allowed_ids, None).await
}

pub async fn compute_scoped_insights_with_commitments(
    state: &AppState,
    as_of: &str,
    allowed_names: &HashSet<String>,
    allowed_ids: &HashSet<i64>,
    prefetched_commits: Option<Vec<Commitment>>,
) -> AppResult<Vec<Insight>> {
    let names_map = standly_storage::updates::list_employee_names(&state.pool).await?;
    let dep_updates = standly_storage::updates::list_latest_updates_for_dependencies(
        &state.pool,
        as_of,
        DEPENDENCY_WINDOW_DAYS,
    )
    .await?;
    let blocker_updates =
        standly_storage::updates::list_blocker_history_for_ai(&state.pool, as_of).await?;

    let mut candidates: Vec<Insight> = Vec::new();

    if !dep_updates.is_empty() {
        let mut dep_input = HashMap::new();
        dep_input.insert("updates".into(), Value::Array(dep_updates));
        dep_input.insert(
            "names".into(),
            Value::Object(names_map.clone().into_iter().collect()),
        );
        dep_input.insert("as_of".into(), Value::String(as_of.to_string()));
        match state
            .ai
            .execute_skill(
                "dependency-detection",
                &SkillExecuteRequest {
                    input: dep_input,
                    config: None,
                    context: None,
                },
            )
            .await
        {
            Ok(dep_res) => {
                if let Some(arr) = dep_res.output.get("insights").and_then(|v| v.as_array()) {
                    for item in arr {
                        if let Some(ins) = standly_storage::insights::parse_ai_insight(item) {
                            candidates.push(ins);
                        }
                    }
                }
            }
            Err(err) => {
                tracing::warn!(
                    route = "compute_scoped_insights",
                    skill = "dependency-detection",
                    as_of = %as_of,
                    error = %err,
                    "ai-service skill execution failed; skipping dependency insights"
                );
            }
        }
    }

    if !blocker_updates.is_empty() {
        let mut blk_input = HashMap::new();
        blk_input.insert("updates".into(), Value::Array(blocker_updates));
        blk_input.insert(
            "names".into(),
            Value::Object(names_map.into_iter().collect()),
        );
        blk_input.insert("already_sorted".into(), Value::Bool(true));
        match state
            .ai
            .execute_skill(
                "blocker-clustering",
                &SkillExecuteRequest {
                    input: blk_input,
                    config: None,
                    context: None,
                },
            )
            .await
        {
            Ok(blk_res) => {
                if let Some(arr) = blk_res.output.get("clusters").and_then(|v| v.as_array()) {
                    for rb in arr {
                        if let Some(ins) =
                            standly_storage::insights::parse_blocker_cluster_insight(rb, as_of)
                        {
                            candidates.push(ins);
                        }
                    }
                }
            }
            Err(err) => {
                tracing::warn!(
                    route = "compute_scoped_insights",
                    skill = "blocker-clustering",
                    as_of = %as_of,
                    error = %err,
                    "ai-service skill execution failed; skipping recurring blocker insights"
                );
            }
        }
    }

    let commits = match prefetched_commits {
        Some(c) => c,
        None => {
            standly_storage::commitments::fetch_commitments(
                &state.pool,
                as_of,
                allowed_ids,
                None,
                false,
            )
            .await?
        }
    };
    candidates.extend(standly_storage::insights::delayed_commitment_insights(
        commits,
    ));

    let insights = standly_storage::insights::finalize_scoped_insights(
        &state.pool,
        as_of,
        allowed_names,
        candidates,
    )
    .await?;

    for ins in &insights {
        if ins.kind == standly_domain::InsightKind::CircularDependency && ins.employees.len() >= 2 {
            let a = &ins.employees[0];
            let b = &ins.employees[1];
            let desc = format!(
                "Hold a 15-minute sync between {a} and {b} to agree the interface they are both waiting on."
            );
            let _ = crate::db::propose_action(
                &state.pool,
                "coordinate_sync",
                &desc,
                Some(&ins.id),
                None,
                None,
                &serde_json::json!({ "employees": ins.employees }),
                Some(as_of),
            )
            .await;
        }
    }

    Ok(insights)
}

async fn list_insights(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Query(q): Query<AsOfQuery>,
) -> AppResult<Json<Vec<Insight>>> {
    let dir = rbac::build_directory(&state.pool, &user).await?;
    let day = q.as_of.unwrap_or_else(|| state.config.today_ist());
    Ok(Json(
        compute_scoped_insights(&state, &day, &dir.allowed_names, &dir.allowed_backend_ids).await?,
    ))
}

async fn insight_detail(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Path(insight_id): Path<String>,
    Query(q): Query<AsOfQuery>,
) -> AppResult<Json<Insight>> {
    let dir = rbac::build_directory(&state.pool, &user).await?;
    let day = q.as_of.unwrap_or_else(|| state.config.today_ist());
    let list =
        compute_scoped_insights(&state, &day, &dir.allowed_names, &dir.allowed_backend_ids).await?;
    list.into_iter()
        .find(|i| i.id == insight_id)
        .map(Json)
        .ok_or_else(|| AppError::NotFound("insight not found for that date".into()).into())
}

async fn review_insight(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Path(insight_id): Path<String>,
    Json(body): Json<InsightReviewRequest>,
) -> AppResult<(StatusCode, Json<InsightReviewCreatedResponse>)> {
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
        .find(|i| i.id == insight_id)
        .ok_or_else(|| AppError::NotFound("insight not found for that date".into()))?;
    let res = standly_storage::insights::record_insight_review(
        &state.pool,
        &user,
        &insight_id,
        &insight,
        body,
    )
    .await?;
    Ok((StatusCode::CREATED, Json(res)))
}

async fn dependency_graph(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Query(q): Query<AsOfQuery>,
) -> AppResult<Json<DependencyGraphData>> {
    let dir = rbac::build_directory(&state.pool, &user).await?;
    let day = q.as_of.unwrap_or_else(|| state.config.today_ist());
    let names_map = standly_storage::updates::list_employee_names(&state.pool).await?;
    let updates_json = standly_storage::updates::list_latest_updates_for_dependencies(
        &state.pool,
        &day,
        DEPENDENCY_WINDOW_DAYS,
    )
    .await?;
    if updates_json.is_empty() {
        return Ok(Json(DependencyGraphData {
            as_of: day,
            nodes: vec![],
            edges: vec![],
            promises: vec![],
        }));
    }

    let mut dep_input = HashMap::new();
    dep_input.insert("updates".into(), Value::Array(updates_json));
    dep_input.insert(
        "names".into(),
        Value::Object(names_map.into_iter().collect()),
    );
    dep_input.insert("as_of".into(), Value::String(day.clone()));

    match state
        .ai
        .execute_skill(
            "dependency-detection",
            &SkillExecuteRequest {
                input: dep_input,
                config: None,
                context: None,
            },
        )
        .await
    {
        Ok(res) => {
            if let Some(graph_val) = res.output.get("graph") {
                match serde_json::from_value::<DependencyGraphData>(graph_val.clone()) {
                    Ok(mut graph) => {
                        let role_rows: Vec<(i64, Option<String>)> =
                            sqlx::query_as("SELECT id, role FROM employees")
                                .fetch_all(&state.pool)
                                .await
                                .unwrap_or_default();
                        let team_by_id: HashMap<i64, String> = role_rows
                            .into_iter()
                            .map(|(id, role)| {
                                (id, standly_storage::rbac::parse_team(role.as_deref()))
                            })
                            .collect();
                        graph.edges.retain(|e| {
                            dir.allowed_backend_ids.contains(&e.from_id)
                                || dir.allowed_backend_ids.contains(&e.to_id)
                        });
                        let active_ids: HashSet<i64> = graph
                            .edges
                            .iter()
                            .flat_map(|e| [e.from_id, e.to_id])
                            .collect();
                        graph.nodes.retain(|n| active_ids.contains(&n.id));
                        for node in &mut graph.nodes {
                            if node.team.is_empty() {
                                if let Some(t) = team_by_id.get(&node.id) {
                                    node.team = t.clone();
                                }
                            }
                        }
                        graph.promises = vec![];
                        return Ok(Json(graph));
                    }
                    Err(err) => {
                        tracing::warn!(
                            route = "/api/dependencies/graph",
                            as_of = %day,
                            error = %err,
                            "failed to deserialize dependency graph from ai-service"
                        );
                    }
                }
            }
        }
        Err(err) => {
            tracing::warn!(
                route = "/api/dependencies/graph",
                skill = "dependency-detection",
                as_of = %day,
                error = %err,
                "ai-service skill execution failed; returning empty dependency graph"
            );
        }
    }

    Ok(Json(DependencyGraphData {
        as_of: day,
        nodes: vec![],
        edges: vec![],
        promises: vec![],
    }))
}

async fn add_alias(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Json(body): Json<AddAliasRequest>,
) -> AppResult<(StatusCode, Json<AliasResponse>)> {
    let res = standly_storage::insights::add_alias(&state.pool, &user, body).await?;
    Ok((StatusCode::CREATED, Json(res)))
}
