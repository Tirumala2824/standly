use chrono::{Duration, NaiveDate};
use sqlx::{Row, SqlitePool};
use standly_domain::AuthUser;
use std::collections::HashSet;
use std::time::Instant;
use tempfile::TempDir;

async fn admin_user(pool: &SqlitePool) -> AuthUser {
    let role = standly_storage::rbac::resolve_role(pool, "c_level")
        .await
        .unwrap()
        .expect("c_level role must exist after seed_rbac_defaults");
    AuthUser {
        session_id: "sess-1".into(),
        account_id: "acct-admin".into(),
        name: "Admin Lead".into(),
        email: "admin@standly.local".into(),
        title: "CTO".into(),
        team: "".into(),
        role,
    }
}

async fn seed_dataset(pool: &SqlitePool, num_employees: usize, num_days: usize) -> String {
    let start = NaiveDate::from_ymd_opt(2026, 6, 1).unwrap();
    let last_day = start + Duration::days((num_days - 1) as i64);
    let last_day_str = last_day.format("%Y-%m-%d").to_string();

    let mut tx = pool.begin().await.unwrap();

    for i in 1..=num_employees {
        let name = format!("Engineer {i:02}");
        let phone = format!("+91900000{i:04}");
        let role = if i % 2 == 0 {
            "Backend Engineer (Core)"
        } else {
            "Frontend Engineer (Product)"
        };
        sqlx::query(
            "INSERT INTO employees (id, team_id, name, phone, role, consent)
             VALUES (?, 1, ?, ?, ?, 1)",
        )
        .bind(i as i64)
        .bind(&name)
        .bind(&phone)
        .bind(role)
        .execute(&mut *tx)
        .await
        .unwrap();
    }

    let mut call_id = 1i64;
    let mut update_id = 1i64;
    for d in 0..num_days {
        let day_str = (start + Duration::days(d as i64))
            .format("%Y-%m-%d")
            .to_string();
        for emp_id in 1..=num_employees {
            sqlx::query(
                "INSERT INTO calls (id, employee_id, status, source, call_date, processing_status)
                 VALUES (?, ?, 'completed', 'seed', ?, 'done')",
            )
            .bind(call_id)
            .bind(emp_id as i64)
            .bind(&day_str)
            .execute(&mut *tx)
            .await
            .unwrap();

            // ~20% of employees have active recurring blockers; ~10% had historical blockers now resolved
            let blockers = if emp_id <= num_employees / 5 && d >= num_days.saturating_sub(5) {
                r#"["Waiting for staging database credentials"]"#
            } else if emp_id > num_employees / 5
                && emp_id <= (num_employees * 3) / 10
                && d < num_days.saturating_sub(3)
                && d % 4 == 0
            {
                r#"["Old resolved CI flakiness blocker"]"#
            } else {
                "[]"
            };
            let deps = if emp_id == 1 && d == num_days - 1 {
                r#"["Waiting on Engineer 02 for API schema"]"#
            } else if emp_id == 2 && d == num_days - 1 {
                r#"["Waiting on Engineer 01 for auth token spec"]"#
            } else {
                "[]"
            };

            sqlx::query(
                "INSERT INTO updates (
                    id, employee_id, call_id, update_date, yesterday_update,
                    today_plan, blockers, dependencies, uncertain_dependencies
                ) VALUES (?, ?, ?, ?, 'Completed tasks', 'Continue sprint work', ?, ?, '[]')",
            )
            .bind(update_id)
            .bind(emp_id as i64)
            .bind(call_id)
            .bind(&day_str)
            .bind(blockers)
            .bind(deps)
            .execute(&mut *tx)
            .await
            .unwrap();

            // One commitment per employee on day 0 (delayed) and on last day (open)
            if d == 0 {
                let exp = (start + Duration::days(2)).format("%Y-%m-%d").to_string();
                sqlx::query(
                    "INSERT INTO commitments (
                        employee_id, source_update_id, description, expected_date, status
                    ) VALUES (?, ?, ?, ?, 'open')",
                )
                .bind(emp_id as i64)
                .bind(update_id)
                .bind(format!("Ship milestone for Engineer {emp_id:02}"))
                .bind(&exp)
                .execute(&mut *tx)
                .await
                .unwrap();
            }

            call_id += 1;
            update_id += 1;
        }
    }

    tx.commit().await.unwrap();
    last_day_str
}

async fn explain_plan(pool: &SqlitePool, sql: &str, binds: &[&str]) -> Vec<String> {
    let explain_sql = format!("EXPLAIN QUERY PLAN {sql}");
    let mut q = sqlx::query(&explain_sql);
    for b in binds {
        q = q.bind(*b);
    }
    let rows = q.fetch_all(pool).await.unwrap();
    rows.into_iter()
        .map(|r| r.get::<String, _>("detail"))
        .collect()
}

#[tokio::test]
async fn test_explain_query_plan_commitments_and_partial_blocker_index() {
    let dir = TempDir::new().unwrap();
    let pool = standly_storage::db::init_pool(&dir.path().join("plan.db"))
        .await
        .unwrap();
    // Re-running migrations on an existing DB must be idempotent.
    standly_storage::db::run_migrations(&pool).await.unwrap();

    let as_of = seed_dataset(&pool, 50, 30).await;

    // 1. list_commitments / fetch_commitments must use idx_commitments_employee_id with NO temp B-tree sort.
    let commit_plan = explain_plan(
        &pool,
        "SELECT c.*, e.name AS employee_name, u.update_date AS source_date, u.call_id AS source_call_id
         FROM commitments c
         JOIN employees e ON e.id = c.employee_id
         LEFT JOIN updates u ON u.id = c.source_update_id
         WHERE (u.update_date IS NULL OR u.update_date <= ?)
         ORDER BY c.employee_id, c.id",
        &[&as_of],
    )
    .await;
    let commit_plan_joined = commit_plan.join("\n");
    assert!(
        commit_plan_joined.contains("idx_commitments_employee_id"),
        "expected fetch_commitments to use idx_commitments_employee_id, got:\n{commit_plan_joined}"
    );
    assert!(
        !commit_plan_joined.contains("USE TEMP B-TREE FOR ORDER BY"),
        "expected fetch_commitments to omit temp B-tree sort, got:\n{commit_plan_joined}"
    );

    // 2. Filtered blocker query must use partial index idx_updates_blockers_emp_date.
    let blocker_plan = explain_plan(
        &pool,
        "SELECT id, employee_id, call_id, update_date, blockers
         FROM updates
         WHERE employee_id IN (1, 2, 3) AND update_date <= ? AND blockers != '[]'
         ORDER BY update_date, id",
        &[&as_of],
    )
    .await;
    let blocker_plan_joined = blocker_plan.join("\n");
    assert!(
        blocker_plan_joined.contains("idx_updates_blockers_emp_date"),
        "expected filtered blocker query to use partial index idx_updates_blockers_emp_date, got:\n{blocker_plan_joined}"
    );

    // 3. Today-only updates query must use idx_updates_date_emp.
    let today_plan = explain_plan(
        &pool,
        "SELECT employee_id, blockers
         FROM updates
         WHERE update_date = ? AND employee_id IN (1, 2, 3)",
        &[&as_of],
    )
    .await;
    let today_plan_joined = today_plan.join("\n");
    assert!(
        today_plan_joined.contains("idx_updates_date_emp"),
        "expected today updates query to use idx_updates_date_emp, got:\n{today_plan_joined}"
    );
}

#[tokio::test]
async fn test_targeted_queries_parity_and_multi_update_same_day() {
    let dir = TempDir::new().unwrap();
    let pool = standly_storage::db::init_pool(&dir.path().join("parity.db"))
        .await
        .unwrap();
    standly_storage::rbac::seed_rbac_defaults(&pool, false)
        .await
        .unwrap();

    // Seed 3 employees:
    // Emp 1: has recurring blocker on day 1 and day 2 (update #1 on day 2 has blocker, update #2 on day 2 has [])
    //        -> must STILL be detected as having an unresolved blocker on latest date!
    // Emp 2: had blocker on day 1, resolved on day 2 (only update on day 2 has [])
    //        -> must be EXCLUDED from list_blocker_history_for_ai!
    // Emp 3: updated 5 days ago (outside 3-day dependency window)
    //        -> must be EXCLUDED from list_latest_updates_for_dependencies(as_of, 3),
    //           but INCLUDED in load_report_context.latest_by_emp!
    for (id, name) in [(1i64, "Rahul Mehta"), (2, "Priya Nair"), (3, "Arjun Verma")] {
        sqlx::query(
            "INSERT INTO employees (id, team_id, name, phone, role, consent)
             VALUES (?, 1, ?, '+919999999999', 'Engineer (Core)', 1)",
        )
        .bind(id)
        .bind(name)
        .execute(&pool)
        .await
        .unwrap();
    }

    // Calls for call_id verification
    sqlx::query(
        "INSERT INTO calls (id, employee_id, status, source, call_date, processing_status)
         VALUES (101, 1, 'completed', 'seed', '2026-12-17', 'done'),
                (102, 1, 'completed', 'seed', '2026-12-18', 'done')",
    )
    .execute(&pool)
    .await
    .unwrap();

    // Updates
    sqlx::query(
        "INSERT INTO updates (id, employee_id, call_id, update_date, today_plan, blockers, dependencies)
         VALUES
            (1, 1, 101, '2026-12-17', 'Work on auth', '[\"Waiting for staging keys\"]', '[]'),
            (2, 1, 102, '2026-12-18', 'Morning update', '[\"Still waiting for staging keys\"]', '[\"Waiting on Priya Nair\"]'),
            (3, 1, 102, '2026-12-18', 'Afternoon follow-up', '[]', '[]'),
            (4, 2, NULL, '2026-12-17', 'Fix build', '[\"CI runner down\"]', '[]'),
            (5, 2, NULL, '2026-12-18', 'Build green', '[]', '[]'),
            (6, 3, NULL, '2026-12-10', 'Old update', '[\"Old blocker\"]', '[\"Waiting on Rahul Mehta\"]')",
    )
    .execute(&pool)
    .await
    .unwrap();

    // Delayed commitment referencing update #1 (call_id = 101)
    sqlx::query(
        "INSERT INTO commitments (id, employee_id, source_update_id, description, expected_date, status)
         VALUES (10, 1, 1, 'Finish OAuth integration', '2026-12-16', 'open')",
    )
    .execute(&pool)
    .await
    .unwrap();

    // Verify load_report_context
    let user = admin_user(&pool).await;
    let ctx = standly_storage::reports::load_report_context(&pool, &user, "2026-12-18", None)
        .await
        .unwrap();
    assert_eq!(ctx.updates_today, 3, "2 updates for emp 1 + 1 for emp 2");
    assert_eq!(
        ctx.blockers_today, 1,
        "1 blocker reported across today's updates"
    );
    assert_eq!(ctx.reported_today, HashSet::from([1, 2]));
    assert_eq!(ctx.latest_by_emp.len(), 3);
    // Emp 1's latest update on 2026-12-18 is id=3 (higher id on same date)
    assert_eq!(ctx.latest_by_emp[&1].source_update_id, 3);
    assert_eq!(
        ctx.latest_by_emp[&1].today_plan.as_deref(),
        Some("Afternoon follow-up")
    );
    assert!(ctx.latest_by_emp[&1].blockers.is_empty());
    // Emp 3 is included in team_rows with reported_today = false
    assert_eq!(ctx.latest_by_emp[&3].source_update_id, 6);
    assert!(!ctx.latest_by_emp[&3].reported_today);

    // Verify list_blocker_history_for_ai:
    // Emp 1 MUST be included (had blocker on update #2 on latest date 2026-12-18 even though update #3 had [])
    // Emp 2 MUST be excluded (no blockers on latest date 2026-12-18)
    // Emp 3 MUST be included (latest date 2026-12-10 has blocker)
    let blocker_rows = standly_storage::updates::list_blocker_history_for_ai(&pool, "2026-12-18")
        .await
        .unwrap();
    let blocker_ids: Vec<i64> = blocker_rows
        .iter()
        .map(|v| v["id"].as_i64().unwrap())
        .collect();
    assert_eq!(blocker_ids, vec![6, 1, 2]);
    for row in &blocker_rows {
        assert!(row.get("dependencies").is_none(), "must skip dependencies");
        assert!(
            row.get("uncertain_dependencies").is_none(),
            "must skip uncertain_dependencies"
        );
    }

    // Verify list_latest_updates_for_dependencies (3-day window: 2026-12-15..=2026-12-18):
    // Emp 1 -> id 3, Emp 2 -> id 5, Emp 3 -> excluded (2026-12-10 < 2026-12-15)
    let dep_rows =
        standly_storage::updates::list_latest_updates_for_dependencies(&pool, "2026-12-18", 3)
            .await
            .unwrap();
    let dep_ids: Vec<i64> = dep_rows.iter().map(|v| v["id"].as_i64().unwrap()).collect();
    assert_eq!(dep_ids, vec![3, 5]);

    // Verify fetch_commitments populates source_call_id and delayed_commitment_insights uses it
    let commits = standly_storage::commitments::fetch_commitments(
        &pool,
        "2026-12-18",
        &HashSet::from([1, 2, 3]),
        None,
        false,
    )
    .await
    .unwrap();
    assert_eq!(commits.len(), 1);
    assert_eq!(commits[0].source_call_id, Some(101));
    // Wire JSON of Commitment must NOT leak source_call_id
    let commit_json = serde_json::to_value(&commits[0]).unwrap();
    assert!(commit_json.get("source_call_id").is_none());

    let delayed = standly_storage::insights::delayed_commitment_insights(commits);
    assert_eq!(delayed.len(), 1);
    assert_eq!(delayed[0].evidence[0].call_id, Some(101));
}

#[tokio::test]
async fn test_targeted_queries_do_not_scan_empty_history_and_scale_stably() {
    for num_days in [30usize, 90, 180] {
        let dir = TempDir::new().unwrap();
        let pool = standly_storage::db::init_pool(&dir.path().join(format!("scale_{num_days}.db")))
            .await
            .unwrap();
        standly_storage::rbac::seed_rbac_defaults(&pool, false)
            .await
            .unwrap();
        let user = admin_user(&pool).await;
        let as_of = seed_dataset(&pool, 50, num_days).await;

        // Regression check 1: dependency window query returns at most 50 rows regardless of history length.
        let dep_rows =
            standly_storage::updates::list_latest_updates_for_dependencies(&pool, &as_of, 3)
                .await
                .unwrap();
        assert_eq!(
            dep_rows.len(),
            50,
            "dependency query must return at most 1 row per employee (got {} for {num_days} days)",
            dep_rows.len()
        );

        // Regression check 2: blocker history query returns ONLY non-empty blocker rows for active blocked employees (10 employees * 5 days = 50 rows).
        let blocker_rows = standly_storage::updates::list_blocker_history_for_ai(&pool, &as_of)
            .await
            .unwrap();
        assert_eq!(
            blocker_rows.len(),
            50,
            "blocker query must not scan empty historical rows or resolved employees (got {} for {num_days} days)",
            blocker_rows.len()
        );

        // Regression check 3: load_report_context stays fast across 30, 90, and 180 days.
        let mut durations_ms = Vec::with_capacity(20);
        for _ in 0..20 {
            let t0 = Instant::now();
            let ctx = standly_storage::reports::load_report_context(&pool, &user, &as_of, None)
                .await
                .unwrap();
            durations_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
            assert_eq!(ctx.latest_by_emp.len(), 50);
            assert_eq!(ctx.updates_today, 50);
            assert_eq!(ctx.reported_today.len(), 50);
        }
        durations_ms.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let p95 = durations_ms[(durations_ms.len() * 95) / 100];
        println!("[scale {num_days}d] load_report_context p95 = {p95:.2}ms");
        assert!(
            p95 < 50.0,
            "load_report_context p95 latency at {num_days} days was {p95:.2}ms (expected < 50ms)"
        );
    }
}
