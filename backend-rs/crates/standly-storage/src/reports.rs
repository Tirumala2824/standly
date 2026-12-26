use chrono::{
    DateTime, Datelike, Duration, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Timelike, Utc,
};
use chrono_tz::Tz;
use sqlx::{Row, SqlitePool};
use standly_domain::{
    AppResult, AuthUser, DailyReport, DataProvenance, EffectiveCommitmentStatus, HeatmapDailyTotal,
    HeatmapDateBounds, HeatmapDayRow, HeatmapGranularity, HeatmapMetric, HeatmapRange,
    HeatmapResponse, Insight, MetaSummary, ReportEmployeeRef, ReportSummary, ReportTeamMember,
    TimelineEvent, TimelineEventType,
};
use std::collections::{HashMap, HashSet};

use crate::{calls, commitments, map_sqlx_err, rbac};

pub struct ReportContext {
    pub scoped_ids: HashSet<i64>,
    pub allowed_names: HashSet<String>,
    pub eligible: Vec<(i64, String)>,
    pub skipped: Vec<ReportEmployeeRef>,
    pub latest_by_emp: HashMap<i64, ReportTeamMember>,
    pub updates_today: usize,
    pub blockers_today: usize,
    pub reported_today: HashSet<i64>,
    pub incomplete_commitments: usize,
    pub awaiting_verification: usize,
}

pub async fn load_report_context(
    pool: &SqlitePool,
    user: &AuthUser,
    day: &str,
    team: Option<&str>,
) -> AppResult<ReportContext> {
    let dir = rbac::build_directory(pool, user).await?;
    let emp_rows = sqlx::query("SELECT id, name, role, consent, skip_date FROM employees")
        .fetch_all(pool)
        .await
        .map_err(map_sqlx_err)?;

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
            skipped.push(ReportEmployeeRef {
                employee_id: id,
                employee: name,
            });
        } else if consent {
            eligible.push((id, name));
        }
    }

    let updates_rows =
        sqlx::query("SELECT * FROM updates WHERE update_date <= ? ORDER BY update_date, id")
            .bind(day)
            .fetch_all(pool)
            .await
            .map_err(map_sqlx_err)?;

    let mut latest_by_emp: HashMap<i64, ReportTeamMember> = HashMap::new();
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
            ReportTeamMember {
                employee_id: eid,
                employee: emp_names.get(&eid).cloned().unwrap_or_default(),
                latest_update_date: udate.clone(),
                yesterday_update: r.get("yesterday_update"),
                today_plan: r.get("today_plan"),
                blockers,
                source_update_id: r.get("id"),
                call_id: r.get("call_id"),
                reported_today: udate == day,
            },
        );
    }

    let commits = commitments::fetch_commitments(pool, day, &scoped_ids, None, false).await?;
    let incomplete_commitments = commits
        .iter()
        .filter(|c| {
            matches!(
                c.effective_status,
                EffectiveCommitmentStatus::Open
                    | EffectiveCommitmentStatus::InProgress
                    | EffectiveCommitmentStatus::Delayed
            )
        })
        .count();
    let awaiting_verification = commits
        .iter()
        .filter(|c| c.reported_done && !c.verified)
        .count();

    Ok(ReportContext {
        scoped_ids,
        allowed_names: dir.allowed_names,
        eligible,
        skipped,
        latest_by_emp,
        updates_today,
        blockers_today,
        reported_today,
        incomplete_commitments,
        awaiting_verification,
    })
}

pub fn assemble_daily_report(
    day: &str,
    team: Option<&str>,
    ctx: ReportContext,
    insights: Vec<Insight>,
) -> DailyReport {
    let not_called_yet: Vec<ReportEmployeeRef> = ctx
        .eligible
        .iter()
        .filter(|(id, _)| !ctx.reported_today.contains(id))
        .map(|(id, name)| ReportEmployeeRef {
            employee_id: *id,
            employee: name.clone(),
        })
        .collect();

    let mut team_rows: Vec<ReportTeamMember> = ctx.latest_by_emp.into_values().collect();
    team_rows.sort_by_key(|t| t.employee_id);
    let active_blockers: usize = team_rows.iter().map(|t| t.blockers.len()).sum();

    let mut definitions = HashMap::new();
    definitions.insert(
        "eligible_engineers".into(),
        "In scope, consented, and not skipping this day.".into(),
    );
    definitions.insert(
        "calls_completed".into(),
        "Calls that produced a structured update dated this day.".into(),
    );
    definitions.insert(
        "calls_pending".into(),
        "Calls placed this day still waiting on Bolna.".into(),
    );
    definitions.insert(
        "calls_failed".into(),
        "Calls placed this day that failed or had no response.".into(),
    );
    definitions.insert(
        "active_blockers".into(),
        "Blockers in each person's latest update.".into(),
    );
    definitions.insert(
        "new_insights".into(),
        "Insights first detected on this day.".into(),
    );

    let key_insights = insights.iter().map(|i| i.title.clone()).collect();
    let recommended_actions = insights
        .iter()
        .map(|i| i.recommended_action.clone())
        .collect();
    let needs_review = insights
        .iter()
        .filter(|i| i.needs_review == Some(true))
        .count();

    DailyReport {
        date: day.to_string(),
        team_filter: team.map(|s| s.to_string()),
        summary: ReportSummary {
            employees_registered: ctx.scoped_ids.len(),
            eligible_engineers: ctx.eligible.len(),
            calls_completed: ctx.reported_today.len(),
            calls_pending: 0,
            calls_failed: 0,
            not_called_yet: not_called_yet.len(),
            skipped_today: ctx.skipped.len(),
            updates_today: ctx.updates_today,
            blockers_reported_today: ctx.blockers_today,
            active_blockers,
            commitments_incomplete: ctx.incomplete_commitments,
            awaiting_verification: ctx.awaiting_verification,
            insight_count: insights.len(),
            new_insights: insights.len(),
            needs_review,
        },
        definitions,
        not_called_yet,
        skipped: ctx.skipped,
        key_insights,
        recommended_actions,
        insights,
        team: team_rows,
    }
}

pub async fn list_timeline(
    pool: &SqlitePool,
    user: &AuthUser,
    day: &str,
) -> AppResult<Vec<TimelineEvent>> {
    let dir = rbac::build_directory(pool, user).await?;
    let rows = sqlx::query(
        "SELECT u.id, u.employee_id, e.name, u.blockers, u.call_id, c.source, u.created_at
         FROM updates u JOIN employees e ON e.id = u.employee_id
         LEFT JOIN calls c ON c.id = u.call_id WHERE u.update_date = ? ORDER BY u.id DESC",
    )
    .bind(day)
    .fetch_all(pool)
    .await
    .map_err(map_sqlx_err)?;

    let mut events = Vec::new();
    for r in rows {
        let eid: i64 = r.get("employee_id");
        if !dir.allowed_backend_ids.contains(&eid) {
            continue;
        }
        let b_s: String = r.get("blockers");
        let blockers: Vec<String> = serde_json::from_str(&b_s).unwrap_or_default();
        events.push(TimelineEvent {
            event_type: TimelineEventType::Update,
            at: r.get("created_at"),
            employee: r.get("name"),
            update_id: Some(r.get("id")),
            call_id: r.get("call_id"),
            commitment_id: None,
            source: r.get("source"),
            text: if blockers.is_empty() {
                "Update recorded".to_string()
            } else {
                format!("{} blocker(s) reported", blockers.len())
            },
        });
    }
    Ok(events)
}

pub async fn meta_summary(pool: &SqlitePool, user: &AuthUser) -> AppResult<MetaSummary> {
    let dir = rbac::build_directory(pool, user).await?;
    let visible_people_count = dir.visible_users.len();
    let mut ids: Vec<i64> = dir.allowed_backend_ids.into_iter().collect();
    ids.sort_unstable();

    if ids.is_empty() {
        return Ok(MetaSummary {
            visible_people_count,
            calls_count: 0,
            total_updates_count: 0,
            latest_update_date: None,
            available_update_dates: Vec::new(),
        });
    }

    let placeholders = vec!["?"; ids.len()].join(",");
    let can_read_calls =
        user.has_permission("calls:read_all") || user.has_permission("calls:read_own");

    let calls_count = if can_read_calls {
        let sql = format!(
            "SELECT COUNT(*) AS cnt FROM calls c JOIN employees e ON e.id = c.employee_id WHERE c.employee_id IN ({placeholders})"
        );
        let mut q = sqlx::query(&sql);
        for id in &ids {
            q = q.bind(*id);
        }
        q.fetch_one(pool)
            .await
            .map_err(map_sqlx_err)?
            .get::<i64, _>("cnt")
    } else {
        0
    };

    let sql = format!(
        "SELECT u.update_date, COUNT(*) AS cnt FROM updates u \
         JOIN employees e ON e.id = u.employee_id \
         WHERE u.employee_id IN ({placeholders}) \
         GROUP BY u.update_date ORDER BY u.update_date ASC"
    );
    let mut q = sqlx::query(&sql);
    for id in &ids {
        q = q.bind(*id);
    }
    let rows = q.fetch_all(pool).await.map_err(map_sqlx_err)?;

    let mut available_update_dates = Vec::with_capacity(rows.len());
    let mut total_updates_count = 0i64;
    for r in rows {
        let d: String = r.get("update_date");
        let cnt: i64 = r.get("cnt");
        available_update_dates.push(d);
        total_updates_count += cnt;
    }
    let latest_update_date = available_update_dates.last().cloned();

    Ok(MetaSummary {
        visible_people_count,
        calls_count,
        total_updates_count,
        latest_update_date,
        available_update_dates,
    })
}

const WEEKDAY_LABELS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const DEFAULT_WORKSPACE_TZ: &str = "Asia/Kolkata";

struct ScopedEmployee {
    id: i64,
    calling_window_start: String,
    calling_window_end: String,
    timezone: String,
}

struct EventRow {
    event_date: String,
    created_at: String,
    source_kind: EventSourceKind,
    weight: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EventSourceKind {
    Live,
    Simulated,
    Seed,
}

fn parse_timestamp_in_tz(raw: &str, tz: Tz) -> Option<DateTime<Tz>> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(dt) = DateTime::parse_from_rfc3339(trimmed) {
        return Some(dt.with_timezone(&tz));
    }
    for fmt in [
        "%Y-%m-%d %H:%M:%S",
        "%Y-%m-%d %H:%M:%S%.f",
        "%Y-%m-%dT%H:%M:%S",
        "%Y-%m-%dT%H:%M:%S%.f",
    ] {
        if let Ok(ndt) = NaiveDateTime::parse_from_str(trimmed, fmt) {
            return Some(Utc.from_utc_datetime(&ndt).with_timezone(&tz));
        }
    }
    None
}

fn time_in_calling_window(local_time: NaiveTime, start: NaiveTime, end: NaiveTime) -> bool {
    if start == end {
        local_time.hour() == start.hour()
    } else if start < end {
        local_time >= start && local_time < end
    } else {
        // Overnight window wrapping past midnight (e.g., 22:00-02:00)
        local_time >= start || local_time < end
    }
}

fn init_empty_matrix() -> Vec<HeatmapDayRow> {
    WEEKDAY_LABELS
        .iter()
        .enumerate()
        .map(|(idx, label)| HeatmapDayRow {
            day_of_week: idx as u8,
            day_label: (*label).to_string(),
            hours: vec![0; 24],
            total: 0,
        })
        .collect()
}

fn build_date_series(start_date: NaiveDate, end_date: NaiveDate) -> Vec<NaiveDate> {
    let mut dates = Vec::new();
    let mut cur = start_date;
    while cur <= end_date {
        dates.push(cur);
        cur += Duration::days(1);
    }
    dates
}

fn finalize_matrix_and_max(matrix: &mut [HeatmapDayRow]) -> i64 {
    let mut max_bucket = 0i64;
    for row in matrix.iter_mut() {
        let mut row_total = 0i64;
        for &cnt in &row.hours {
            row_total += cnt;
            if cnt > max_bucket {
                max_bucket = cnt;
            }
        }
        row.total = row_total;
    }
    max_bucket
}

fn resolve_provenance(has_live: bool, has_simulated: bool, has_seed: bool) -> DataProvenance {
    let count = usize::from(has_live) + usize::from(has_simulated) + usize::from(has_seed);
    if count > 1 {
        DataProvenance::Mixed
    } else if has_seed {
        DataProvenance::Seed
    } else if has_simulated {
        DataProvenance::Simulated
    } else {
        DataProvenance::Live
    }
}

fn seed_rows_have_distinct_event_timestamps(rows: &[EventRow], tz: Tz) -> bool {
    let seed_rows: Vec<&EventRow> = rows
        .iter()
        .filter(|r| r.source_kind == EventSourceKind::Seed)
        .collect();
    if seed_rows.len() <= 1 {
        return false;
    }
    let mut distinct_ts: HashSet<&str> = HashSet::with_capacity(seed_rows.len());
    for row in &seed_rows {
        let Some(local_dt) = parse_timestamp_in_tz(&row.created_at, tz) else {
            return false;
        };
        let ts_date = local_dt.date_naive().format("%Y-%m-%d").to_string();
        if ts_date != row.event_date {
            return false;
        }
        distinct_ts.insert(row.created_at.trim());
    }
    distinct_ts.len() == seed_rows.len()
}

pub async fn compute_heatmap(
    pool: &SqlitePool,
    user: &AuthUser,
    range: HeatmapRange,
    as_of: NaiveDate,
    team: Option<&str>,
    metric: HeatmapMetric,
) -> AppResult<HeatmapResponse> {
    if metric == HeatmapMetric::Calls {
        calls::require_call_read(user)?;
    }

    let workspace_tz: Tz = DEFAULT_WORKSPACE_TZ
        .parse()
        .unwrap_or(chrono_tz::Asia::Kolkata);
    let span_days: i64 = match range {
        HeatmapRange::Today => 0,
        HeatmapRange::Week => 6,
        HeatmapRange::Month => 29,
    };
    let start_date = as_of - Duration::days(span_days);
    let end_date = as_of;
    let start_str = start_date.format("%Y-%m-%d").to_string();
    let end_str = end_date.format("%Y-%m-%d").to_string();
    let as_of_str = as_of.format("%Y-%m-%d").to_string();
    let date_series = build_date_series(start_date, end_date);

    let dir = rbac::build_directory(pool, user).await?;
    let emp_rows = sqlx::query(
        "SELECT id, role, calling_window_start, calling_window_end, timezone FROM employees",
    )
    .fetch_all(pool)
    .await
    .map_err(map_sqlx_err)?;

    let mut scoped_employees: Vec<ScopedEmployee> = Vec::new();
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
        scoped_employees.push(ScopedEmployee {
            id,
            calling_window_start: r.get("calling_window_start"),
            calling_window_end: r.get("calling_window_end"),
            timezone: r.get("timezone"),
        });
    }

    let mut matrix = init_empty_matrix();
    let mut daily_map: HashMap<String, i64> = date_series
        .iter()
        .map(|d| (d.format("%Y-%m-%d").to_string(), 0i64))
        .collect();

    if scoped_employees.is_empty() {
        let daily_totals = date_series
            .iter()
            .map(|d| HeatmapDailyTotal {
                date: d.format("%Y-%m-%d").to_string(),
                count: 0,
            })
            .collect();
        return Ok(HeatmapResponse {
            range,
            metric,
            as_of: as_of_str,
            start_date: start_str,
            end_date: end_str,
            timezone: DEFAULT_WORKSPACE_TZ.to_string(),
            team_filter: team.map(|s| s.to_string()),
            granularity: HeatmapGranularity::Hourly,
            data_provenance: DataProvenance::Live,
            total_count: 0,
            max_bucket: 0,
            matrix,
            daily_totals,
            available_date_bounds: HeatmapDateBounds {
                earliest: None,
                latest: None,
            },
            provenance_notice: None,
        });
    }

    if metric == HeatmapMetric::CallingWindows {
        let mut total_count = 0i64;
        for d in &date_series {
            let d_str = d.format("%Y-%m-%d").to_string();
            let weekday_idx = d.weekday().num_days_from_monday() as usize;
            let mut day_total = 0i64;
            for hour in 0u32..24u32 {
                let Some(naive_dt) = d.and_hms_opt(hour, 0, 0) else {
                    continue;
                };
                let Some(ws_dt) = workspace_tz.from_local_datetime(&naive_dt).earliest() else {
                    continue;
                };
                let mut active_emps = 0i64;
                for emp in &scoped_employees {
                    let emp_tz: Tz = emp.timezone.parse().unwrap_or(workspace_tz);
                    let emp_time = ws_dt.with_timezone(&emp_tz).time();
                    let win_start = NaiveTime::parse_from_str(&emp.calling_window_start, "%H:%M")
                        .unwrap_or_else(|_| NaiveTime::from_hms_opt(10, 0, 0).unwrap());
                    let win_end = NaiveTime::parse_from_str(&emp.calling_window_end, "%H:%M")
                        .unwrap_or_else(|_| NaiveTime::from_hms_opt(18, 0, 0).unwrap());
                    if time_in_calling_window(emp_time, win_start, win_end) {
                        active_emps += 1;
                    }
                }
                matrix[weekday_idx].hours[hour as usize] += active_emps;
                day_total += active_emps;
            }
            daily_map.insert(d_str, day_total);
            total_count += day_total;
        }
        let max_bucket = finalize_matrix_and_max(&mut matrix);
        let daily_totals = date_series
            .iter()
            .map(|d| {
                let key = d.format("%Y-%m-%d").to_string();
                let count = *daily_map.get(&key).unwrap_or(&0);
                HeatmapDailyTotal { date: key, count }
            })
            .collect();
        return Ok(HeatmapResponse {
            range,
            metric,
            as_of: as_of_str,
            start_date: start_str.clone(),
            end_date: end_str.clone(),
            timezone: DEFAULT_WORKSPACE_TZ.to_string(),
            team_filter: team.map(|s| s.to_string()),
            granularity: HeatmapGranularity::Hourly,
            data_provenance: DataProvenance::Live,
            total_count,
            max_bucket,
            matrix,
            daily_totals,
            available_date_bounds: HeatmapDateBounds {
                earliest: Some(start_str),
                latest: Some(end_str),
            },
            provenance_notice: None,
        });
    }

    let mut ids: Vec<i64> = scoped_employees.iter().map(|e| e.id).collect();
    ids.sort_unstable();
    let placeholders = vec!["?"; ids.len()].join(",");

    let (events, bounds) = match metric {
        HeatmapMetric::Calls => {
            let bounds_sql = format!(
                "SELECT MIN(COALESCE(call_date, substr(created_at, 1, 10))) AS min_d, \
                        MAX(COALESCE(call_date, substr(created_at, 1, 10))) AS max_d \
                 FROM calls WHERE employee_id IN ({placeholders})"
            );
            let mut bq = sqlx::query(&bounds_sql);
            for id in &ids {
                bq = bq.bind(*id);
            }
            let b_row = bq.fetch_one(pool).await.map_err(map_sqlx_err)?;
            let bounds = HeatmapDateBounds {
                earliest: b_row.get("min_d"),
                latest: b_row.get("max_d"),
            };

            let sql = format!(
                "SELECT COALESCE(call_date, substr(created_at, 1, 10)) AS event_date, \
                        created_at, source \
                 FROM calls \
                 WHERE employee_id IN ({placeholders}) \
                   AND COALESCE(call_date, substr(created_at, 1, 10)) >= ? \
                   AND COALESCE(call_date, substr(created_at, 1, 10)) <= ?"
            );
            let mut q = sqlx::query(&sql);
            for id in &ids {
                q = q.bind(*id);
            }
            q = q.bind(&start_str).bind(&end_str);
            let rows = q.fetch_all(pool).await.map_err(map_sqlx_err)?;
            let mut events = Vec::with_capacity(rows.len());
            for r in rows {
                let source: String = r.get("source");
                let source_kind = match source.as_str() {
                    "seed" => EventSourceKind::Seed,
                    "simulated" => EventSourceKind::Simulated,
                    _ => EventSourceKind::Live,
                };
                events.push(EventRow {
                    event_date: r.get("event_date"),
                    created_at: r.get("created_at"),
                    source_kind,
                    weight: 1,
                });
            }
            (events, bounds)
        }
        HeatmapMetric::Updates | HeatmapMetric::Blockers => {
            let bounds_sql = format!(
                "SELECT MIN(update_date) AS min_d, MAX(update_date) AS max_d \
                 FROM updates WHERE employee_id IN ({placeholders})"
            );
            let mut bq = sqlx::query(&bounds_sql);
            for id in &ids {
                bq = bq.bind(*id);
            }
            let b_row = bq.fetch_one(pool).await.map_err(map_sqlx_err)?;
            let bounds = HeatmapDateBounds {
                earliest: b_row.get("min_d"),
                latest: b_row.get("max_d"),
            };

            let sql = format!(
                "SELECT u.update_date, u.created_at, u.extraction_method, u.blockers, c.source AS call_source \
                 FROM updates u \
                 LEFT JOIN calls c ON c.id = u.call_id \
                 WHERE u.employee_id IN ({placeholders}) \
                   AND u.update_date >= ? AND u.update_date <= ?"
            );
            let mut q = sqlx::query(&sql);
            for id in &ids {
                q = q.bind(*id);
            }
            q = q.bind(&start_str).bind(&end_str);
            let rows = q.fetch_all(pool).await.map_err(map_sqlx_err)?;
            let mut events = Vec::with_capacity(rows.len());
            for r in rows {
                let weight = if metric == HeatmapMetric::Blockers {
                    let b_s: String = r.get("blockers");
                    let blockers: Vec<String> = serde_json::from_str(&b_s).unwrap_or_default();
                    blockers.len() as i64
                } else {
                    1
                };
                if weight <= 0 {
                    continue;
                }
                let extraction_method: String = r.get("extraction_method");
                let call_source: Option<String> = r.get("call_source");
                let source_kind =
                    if extraction_method == "seed" || call_source.as_deref() == Some("seed") {
                        EventSourceKind::Seed
                    } else if call_source.as_deref() == Some("simulated") {
                        EventSourceKind::Simulated
                    } else {
                        EventSourceKind::Live
                    };
                events.push(EventRow {
                    event_date: r.get("update_date"),
                    created_at: r.get("created_at"),
                    source_kind,
                    weight,
                });
            }
            (events, bounds)
        }
        HeatmapMetric::CallingWindows => unreachable!("handled above"),
    };

    let seed_has_real_hours = seed_rows_have_distinct_event_timestamps(&events, workspace_tz);

    let mut has_live = false;
    let mut has_simulated = false;
    let mut has_seed = false;
    let mut has_hourly_events = false;
    let mut has_date_only_seed = false;
    let mut total_count = 0i64;

    for ev in &events {
        total_count += ev.weight;
        if let Some(slot) = daily_map.get_mut(&ev.event_date) {
            *slot += ev.weight;
        }
        match ev.source_kind {
            EventSourceKind::Live => has_live = true,
            EventSourceKind::Simulated => has_simulated = true,
            EventSourceKind::Seed => has_seed = true,
        }

        if ev.source_kind == EventSourceKind::Seed && !seed_has_real_hours {
            has_date_only_seed = true;
            continue;
        }

        if let Some(local_dt) = parse_timestamp_in_tz(&ev.created_at, workspace_tz) {
            let weekday_idx = local_dt.weekday().num_days_from_monday() as usize;
            let hour_idx = local_dt.hour() as usize;
            matrix[weekday_idx].hours[hour_idx] += ev.weight;
            has_hourly_events = true;
        }
    }

    let data_provenance = resolve_provenance(has_live, has_simulated, has_seed);
    let (granularity, provenance_notice) = if has_date_only_seed && !has_hourly_events {
        (
            HeatmapGranularity::DateOnlySeed,
            Some(
                "Seeded records contain dates without per-event timestamps. Daily totals are shown, while hourly buckets remain empty to avoid synthetic seed-time spikes."
                    .to_string(),
            ),
        )
    } else if has_date_only_seed && has_hourly_events {
        (
            HeatmapGranularity::Hourly,
            Some(
                "Hourly buckets include only timestamped live and simulated events. Date-only seeded records are counted in daily totals only."
                    .to_string(),
            ),
        )
    } else {
        (HeatmapGranularity::Hourly, None)
    };

    let max_bucket = finalize_matrix_and_max(&mut matrix);
    let daily_totals = date_series
        .iter()
        .map(|d| {
            let key = d.format("%Y-%m-%d").to_string();
            let count = *daily_map.get(&key).unwrap_or(&0);
            HeatmapDailyTotal { date: key, count }
        })
        .collect();

    Ok(HeatmapResponse {
        range,
        metric,
        as_of: as_of_str,
        start_date: start_str,
        end_date: end_str,
        timezone: DEFAULT_WORKSPACE_TZ.to_string(),
        team_filter: team.map(|s| s.to_string()),
        granularity,
        data_provenance,
        total_count,
        max_bucket,
        matrix,
        daily_totals,
        available_date_bounds: bounds,
        provenance_notice,
    })
}
