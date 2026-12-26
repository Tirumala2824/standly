use axum::{
    extract::{Query, State},
    response::IntoResponse,
    routing::get,
    Json, Router,
};
use serde::Deserialize;
use serde_json::Value;
use standly_domain::{
    DailyReport, MetaSummary, QualityResponse, SkillExecuteRequest, TimelineEvent,
};
use std::collections::HashMap;

use crate::auth::rbac::{ApiAuthUser, AuthUser};
use crate::error::AppResult;
use crate::routes::insights::{compute_scoped_insights_with_data, PreloadedInsightData};
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/meta/summary", get(meta_summary))
        .route("/api/quality", get(quality))
        .route("/api/timeline", get(timeline))
        .route("/api/reports/daily", get(daily_report))
        .route("/api/reports/daily.md", get(daily_report_md))
}

async fn meta_summary(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
) -> AppResult<Json<MetaSummary>> {
    Ok(Json(
        standly_storage::reports::meta_summary(&state.pool, &user).await?,
    ))
}

#[derive(Debug, Deserialize)]
struct DateQuery {
    date: Option<String>,
    team: Option<String>,
}

async fn quality(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
) -> AppResult<Json<QualityResponse>> {
    Ok(Json(
        standly_storage::insights::get_quality(&state.pool, &user).await?,
    ))
}

async fn timeline(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Query(q): Query<DateQuery>,
) -> AppResult<Json<Vec<TimelineEvent>>> {
    let day = q.date.unwrap_or_else(|| state.config.today_ist());
    Ok(Json(
        standly_storage::reports::list_timeline(&state.pool, &user, &day).await?,
    ))
}

async fn build_daily_report(
    state: &AppState,
    user: &AuthUser,
    day: &str,
    team: Option<&str>,
) -> AppResult<DailyReport> {
    let mut ctx =
        standly_storage::reports::load_report_context(&state.pool, user, day, team).await?;
    let preloaded = PreloadedInsightData {
        ai_updates: Some((
            std::mem::take(&mut ctx.ai_updates),
            std::mem::take(&mut ctx.ai_names),
        )),
        commitments: Some(std::mem::take(&mut ctx.commitments)),
    };
    let (insights, _) = compute_scoped_insights_with_data(
        state,
        day,
        &ctx.allowed_names,
        &ctx.scoped_ids,
        preloaded,
    )
    .await?;
    Ok(standly_storage::reports::assemble_daily_report(
        day, team, ctx, insights,
    ))
}

async fn daily_report(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Query(q): Query<DateQuery>,
) -> AppResult<Json<DailyReport>> {
    let day = q.date.unwrap_or_else(|| state.config.today_ist());
    Ok(Json(
        build_daily_report(&state, &user, &day, q.team.as_deref()).await?,
    ))
}

async fn daily_report_md(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Query(q): Query<DateQuery>,
) -> AppResult<impl IntoResponse> {
    let day = q.date.unwrap_or_else(|| state.config.today_ist());
    let report = build_daily_report(&state, &user, &day, q.team.as_deref()).await?;

    let mut input = HashMap::new();
    input.insert("date".into(), Value::String(day.clone()));
    input.insert(
        "summary".into(),
        serde_json::to_value(&report.summary).unwrap_or(Value::Null),
    );
    input.insert(
        "insights".into(),
        serde_json::to_value(&report.insights).unwrap_or(Value::Array(vec![])),
    );
    input.insert(
        "team_filter".into(),
        q.team.map(Value::String).unwrap_or(Value::Null),
    );

    match state
        .ai
        .execute_skill(
            "daily-brief-synthesis",
            &SkillExecuteRequest {
                input,
                config: None,
                context: None,
            },
        )
        .await
    {
        Ok(res) => {
            if let Some(md) = res.output.get("markdown").and_then(|v| v.as_str()) {
                return Ok((
                    [("content-type", "text/plain; charset=utf-8")],
                    md.to_string(),
                ));
            }
        }
        Err(err) => {
            tracing::warn!(
                route = "/api/reports/daily.md",
                skill = "daily-brief-synthesis",
                date = %day,
                error = %err,
                "ai-service skill execution failed; returning fallback daily brief"
            );
        }
    }
    let fallback = format!(
        "# Standly daily brief · {day}\n\n_Advisory only. Reported completion is not verified completion._\n"
    );
    Ok(([("content-type", "text/plain; charset=utf-8")], fallback))
}
