use axum::{
    extract::{Query, State},
    response::IntoResponse,
    routing::get,
    Json, Router,
};
use chrono::NaiveDate;
use serde::Deserialize;
use serde_json::Value;
use standly_domain::{
    AppError, DailyReport, HeatmapMetric, HeatmapRange, HeatmapResponse, MetaSummary,
    QualityResponse, SkillExecuteRequest, TimelineEvent,
};
use std::collections::HashMap;

use crate::auth::rbac::{ApiAuthUser, AuthUser};
use crate::error::AppResult;
use crate::routes::insights::compute_scoped_insights;
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/meta/summary", get(meta_summary))
        .route("/api/quality", get(quality))
        .route("/api/timeline", get(timeline))
        .route("/api/reports/daily", get(daily_report))
        .route("/api/reports/daily.md", get(daily_report_md))
        .route("/api/analytics/heatmap", get(analytics_heatmap))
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

#[derive(Debug, Deserialize)]
struct HeatmapQuery {
    range: Option<String>,
    as_of: Option<String>,
    team: Option<String>,
    metric: Option<String>,
}

fn parse_heatmap_range(raw: Option<&str>) -> Result<HeatmapRange, AppError> {
    match raw.map(str::trim) {
        None | Some("") | Some("today") => Ok(HeatmapRange::Today),
        Some("week") => Ok(HeatmapRange::Week),
        Some("month") => Ok(HeatmapRange::Month),
        Some(other) => Err(AppError::BadRequest(format!(
            "Invalid range \"{other}\": expected one of today, week, month"
        ))),
    }
}

fn parse_heatmap_metric(raw: Option<&str>) -> Result<HeatmapMetric, AppError> {
    match raw.map(str::trim) {
        None | Some("") | Some("updates") => Ok(HeatmapMetric::Updates),
        Some("calls") => Ok(HeatmapMetric::Calls),
        Some("blockers") => Ok(HeatmapMetric::Blockers),
        Some("calling_windows") => Ok(HeatmapMetric::CallingWindows),
        Some(other) => Err(AppError::BadRequest(format!(
            "Invalid metric \"{other}\": expected one of calls, updates, blockers, calling_windows"
        ))),
    }
}

fn parse_iso_date(raw: Option<&str>, fallback: &str) -> Result<NaiveDate, AppError> {
    let candidate = match raw.map(str::trim) {
        None | Some("") => fallback,
        Some(val) => val,
    };
    if candidate.len() != 10 {
        return Err(AppError::BadRequest(format!(
            "Invalid as_of \"{candidate}\": expected ISO date YYYY-MM-DD"
        )));
    }
    NaiveDate::parse_from_str(candidate, "%Y-%m-%d").map_err(|_| {
        AppError::BadRequest(format!(
            "Invalid as_of \"{candidate}\": expected ISO date YYYY-MM-DD"
        ))
    })
}

async fn analytics_heatmap(
    State(state): State<AppState>,
    ApiAuthUser(user): ApiAuthUser,
    Query(q): Query<HeatmapQuery>,
) -> AppResult<Json<HeatmapResponse>> {
    let range = parse_heatmap_range(q.range.as_deref())?;
    let metric = parse_heatmap_metric(q.metric.as_deref())?;
    let fallback_today = state.config.today_ist();
    let as_of = parse_iso_date(q.as_of.as_deref(), &fallback_today)?;
    let team = q.team.as_deref().map(str::trim).filter(|s| !s.is_empty());

    let res =
        standly_storage::reports::compute_heatmap(&state.pool, &user, range, as_of, team, metric)
            .await?;
    Ok(Json(res))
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
    let ctx = standly_storage::reports::load_report_context(&state.pool, user, day, team).await?;
    let insights = compute_scoped_insights(state, day, &ctx.allowed_names, &ctx.scoped_ids).await?;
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
