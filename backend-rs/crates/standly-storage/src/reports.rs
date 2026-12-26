use sqlx::{Row, SqlitePool};
use standly_domain::{
    AppResult, AuthUser, Commitment, DailyReport, EffectiveCommitmentStatus, Insight, MetaSummary,
    ReportEmployeeRef, ReportSummary, ReportTeamMember, TimelineEvent, TimelineEventType,
};
use std::collections::{HashMap, HashSet};

use crate::{commitments, map_sqlx_err, rbac};

pub struct ReportContext {
    pub scoped_ids: HashSet<i64>,
    pub allowed_names: HashSet<String>,
    pub eligible: Vec<(i64, String)>,
    pub skipped: Vec<ReportEmployeeRef>,
    pub latest_by_emp: HashMap<i64, ReportTeamMember>,
    pub updates_today: usize,
    pub blockers_today: usize,
    pub reported_today: HashSet<i64>,
    pub commits: Vec<Commitment>,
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

    let mut latest_by_emp: HashMap<i64, ReportTeamMember> = HashMap::new();
    let mut updates_today = 0usize;
    let mut blockers_today = 0usize;
    let mut reported_today: HashSet<i64> = HashSet::new();

    if !scoped_ids.is_empty() {
        let mut sorted_ids: Vec<i64> = scoped_ids.iter().copied().collect();
        sorted_ids.sort_unstable();
        let placeholders = vec!["?"; sorted_ids.len()].join(",");

        // 1. Targeted latest-per-employee query: uses idx_updates_emp_date_id_desc with LIMIT 1
        //    so SQLite performs a single B-tree seek per scoped employee (O(E log N)), never
        //    scanning historical rows as standup history grows.
        let latest_sql = format!(
            "SELECT u.id, u.employee_id, u.call_id, u.update_date, u.yesterday_update, u.today_plan, u.blockers
             FROM employees e
             JOIN updates u ON u.id = (
                 SELECT u2.id
                 FROM updates u2
                 WHERE u2.employee_id = e.id AND u2.update_date <= ?
                 ORDER BY u2.update_date DESC, u2.id DESC
                 LIMIT 1
             )
             WHERE e.id IN ({placeholders})"
        );
        let mut latest_q = sqlx::query(&latest_sql).bind(day);
        for id in &sorted_ids {
            latest_q = latest_q.bind(*id);
        }
        let latest_rows = latest_q.fetch_all(pool).await.map_err(map_sqlx_err)?;

        for r in latest_rows {
            let eid: i64 = r.get("employee_id");
            let udate: String = r.get("update_date");
            let b_s: String = r.get("blockers");
            let blockers: Vec<String> = if b_s == "[]" {
                Vec::new()
            } else {
                serde_json::from_str(&b_s).unwrap_or_default()
            };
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

        // 2. Targeted today-only query: only rows where `update_date = day`.
        let today_sql = format!(
            "SELECT employee_id, blockers
             FROM updates
             WHERE update_date = ? AND employee_id IN ({placeholders})"
        );
        let mut today_q = sqlx::query(&today_sql).bind(day);
        for id in &sorted_ids {
            today_q = today_q.bind(*id);
        }
        let today_rows = today_q.fetch_all(pool).await.map_err(map_sqlx_err)?;

        for r in today_rows {
            let eid: i64 = r.get("employee_id");
            let b_s: String = r.get("blockers");
            updates_today += 1;
            if b_s != "[]" {
                let blockers: Vec<String> = serde_json::from_str(&b_s).unwrap_or_default();
                blockers_today += blockers.len();
            }
            reported_today.insert(eid);
        }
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
        commits,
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
