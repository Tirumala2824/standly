use axum::{
    body::Body,
    extract::{Path as AxumPath, State as AxumState},
    http::{header, Method, Request, StatusCode},
    routing::post,
    Json, Router,
};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use sqlx::Row;
use standly_api::build_app;
use standly_api::config::{Config, RunMode};
use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use tempfile::TempDir;
use tokio::net::TcpListener;
use tower::ServiceExt;

fn test_config(dir: &TempDir, ai_url: String) -> Config {
    Config {
        mode: RunMode::Demo,
        bind_addr: "127.0.0.1:0".into(),
        db_path: dir.path().join("bounded.db"),
        seeds_dir: std::path::PathBuf::from("../seeds"),
        ai_service_url: ai_url,
        internal_token: "test-int".into(),
        session_secret: "a".repeat(64),
        connector_encryption_key: "c".repeat(64),
        bolna_webhook_secret: Some("wh-check-val-12345".into()),
        bolna_webhook_allowed_ips: vec![],
        bolna_api_key: None,
        bolna_base_url: "https://api.bolna.ai".into(),
        bolna_agent_id: None,
        bolna_from_number: None,
        calling_window: "00:00-23:59".into(),
        demo_now: None,
        transcript_retention_days: 30,
        cors_origins: vec!["http://localhost:3000".into()],
        proxy_hops: 0,
        session_ttl_seconds: 3600,
        login_rate_limit_per_min: 100,
        webhook_rate_limit_per_min: 100,
        mcp_stdio_allowlist: vec![],
        mcp_default_timeout_ms: 15_000,
        mcp_max_timeout_ms: 60_000,
        mcp_stdio_max_memory_mb: 256,
        mcp_require_approval_writes: true,
    }
}

async fn body_json(res: axum::response::Response) -> Value {
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&bytes)
        .unwrap_or_else(|_| json!({ "raw": String::from_utf8_lossy(&bytes) }))
}

async fn login_cookie(app: &Router, email: &str, passcode: &str) -> String {
    let req = Request::builder()
        .method(Method::POST)
        .uri("/api/auth/login")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({ "email": email, "passcode": passcode }).to_string(),
        ))
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK, "login failed for {email}");
    let mut session = None;
    let mut csrf = None;
    for val in res.headers().get_all(header::SET_COOKIE) {
        let s = val.to_str().unwrap_or("");
        if let Some(rest) = s.strip_prefix("standly_session=") {
            session = rest.split(';').next().map(|v| v.to_string());
        }
        if let Some(rest) = s.strip_prefix("standly_csrf=") {
            csrf = rest.split(';').next().map(|v| v.to_string());
        }
    }
    format!(
        "standly_session={}; standly_csrf={}",
        session.unwrap(),
        csrf.unwrap()
    )
}

async fn explain_plan(pool: &sqlx::SqlitePool, sql: &str) -> Vec<String> {
    let rows = sqlx::query(&format!("EXPLAIN QUERY PLAN {sql}"))
        .fetch_all(pool)
        .await
        .expect("EXPLAIN QUERY PLAN failed");
    rows.into_iter()
        .map(|r| r.get::<String, _>("detail"))
        .collect()
}

fn assert_no_updates_table_scan(label: &str, plan: &[String]) {
    for line in plan {
        assert!(
            !line.contains("SCAN updates")
                && !line.contains("SCAN u ")
                && !line.ends_with("SCAN u"),
            "{label}: unexpected full-table scan on updates in query plan: {plan:?}"
        );
    }
    let uses_index = plan.iter().any(|l| {
        l.contains("USING INDEX")
            || l.contains("USING COVERING INDEX")
            || l.contains("INTEGER PRIMARY KEY")
    });
    assert!(
        uses_index,
        "{label}: expected index or primary-key lookup in query plan: {plan:?}"
    );
}

#[tokio::test]
async fn test_explain_query_plan_uses_indexes_not_table_scans() {
    let dir = TempDir::new().unwrap();
    let pool = standly_storage::db::init_pool(&dir.path().join("plan.db"))
        .await
        .unwrap();

    // Seed 10 employees x 60 days = 600 updates so SQLite cost planner sees realistic cardinality.
    for i in 1..=10i64 {
        sqlx::query(
            "INSERT INTO employees (id, team_id, name, phone, role, consent)
             VALUES (?, 1, ?, '+910000000000', 'Backend · Platform', 1)",
        )
        .bind(i)
        .bind(format!("Eng {i}"))
        .execute(&pool)
        .await
        .unwrap();
    }
    let start = chrono::NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
    for day_offset in 0..60i64 {
        let d = (start + chrono::Duration::days(day_offset))
            .format("%Y-%m-%d")
            .to_string();
        for eid in 1..=10i64 {
            let blockers = if day_offset % 10 == 0 {
                r#"["waiting on staging"]"#
            } else {
                "[]"
            };
            sqlx::query(
                "INSERT INTO updates (employee_id, update_date, yesterday_update, today_plan, blockers, dependencies)
                 VALUES (?, ?, 'did work', 'plan work', ?, '[]')",
            )
            .bind(eid)
            .bind(&d)
            .bind(blockers)
            .execute(&pool)
            .await
            .unwrap();
        }
    }
    sqlx::query("ANALYZE").execute(&pool).await.unwrap();

    // 1. list_updates (filtered by employee + date, allowed_ids + date, allowed_ids only)
    assert_no_updates_table_scan(
        "list_updates(emp + date)",
        &explain_plan(
            &pool,
            "SELECT u.*, e.name AS employee_name, c.source AS call_source
             FROM updates u JOIN employees e ON e.id = u.employee_id
             LEFT JOIN calls c ON c.id = u.call_id
             WHERE u.employee_id = 1 AND u.update_date = '2026-02-28'
             ORDER BY u.update_date DESC, u.id DESC",
        )
        .await,
    );
    assert_no_updates_table_scan(
        "list_updates(in + date)",
        &explain_plan(
            &pool,
            "SELECT u.*, e.name AS employee_name, c.source AS call_source
             FROM updates u JOIN employees e ON e.id = u.employee_id
             LEFT JOIN calls c ON c.id = u.call_id
             WHERE u.employee_id IN (1, 2, 3) AND u.update_date = '2026-02-28'
             ORDER BY u.update_date DESC, u.id DESC",
        )
        .await,
    );
    assert_no_updates_table_scan(
        "list_updates(in only)",
        &explain_plan(
            &pool,
            "SELECT u.*, e.name AS employee_name, c.source AS call_source
             FROM updates u JOIN employees e ON e.id = u.employee_id
             LEFT JOIN calls c ON c.id = u.call_id
             WHERE u.employee_id IN (1, 2, 3)
             ORDER BY u.update_date DESC, u.id DESC",
        )
        .await,
    );

    // 2. load_report_context (today counts + single latest per scoped employee)
    assert_no_updates_table_scan(
        "load_report_context(today)",
        &explain_plan(
            &pool,
            "SELECT employee_id, blockers
             FROM updates
             WHERE update_date = '2026-02-28' AND employee_id IN (1, 2, 3)",
        )
        .await,
    );
    assert_no_updates_table_scan(
        "load_report_context(latest)",
        &explain_plan(
            &pool,
            "SELECT u.id, u.employee_id, u.update_date, u.yesterday_update, u.today_plan, u.blockers, u.call_id
             FROM employees e
             JOIN updates u ON u.id = (
                 SELECT u2.id
                 FROM updates u2
                 WHERE u2.employee_id = e.id AND u2.update_date <= '2026-02-28'
                 ORDER BY u2.update_date DESC, u2.id DESC
                 LIMIT 1
             )
             WHERE e.id IN (1, 2, 3)",
        )
        .await,
    );

    // 3. list_updates_for_ai (names EXISTS + 3-day latest per employee)
    assert_no_updates_table_scan(
        "list_updates_for_ai(names)",
        &explain_plan(
            &pool,
            "SELECT e.id, e.name
             FROM employees e
             WHERE EXISTS (
                 SELECT 1 FROM updates u WHERE u.employee_id = e.id AND u.update_date <= '2026-02-28'
             )",
        )
        .await,
    );
    assert_no_updates_table_scan(
        "list_updates_for_ai(3-day latest)",
        &explain_plan(
            &pool,
            "SELECT u.id, u.employee_id, e.name AS employee_name, u.update_date, u.blockers, u.dependencies
             FROM employees e
             JOIN updates u ON u.id = (
                 SELECT u2.id
                 FROM updates u2
                 WHERE u2.employee_id = e.id
                   AND u2.update_date >= '2026-02-25'
                   AND u2.update_date <= '2026-02-28'
                 ORDER BY u2.update_date DESC, u2.id DESC
                 LIMIT 1
             )
             ORDER BY u.update_date, u.id",
        )
        .await,
    );

    // 4. list_updates_for_blocker_clustering (scoped non-empty blockers)
    assert_no_updates_table_scan(
        "list_updates_for_blocker_clustering(blockers)",
        &explain_plan(
            &pool,
            "SELECT u.id, u.employee_id, e.name AS employee_name, u.update_date, u.blockers
             FROM updates u
             JOIN employees e ON e.id = u.employee_id
             WHERE u.employee_id IN (1, 2, 3)
               AND u.update_date <= '2026-02-28'
               AND u.blockers != '[]'
               AND u.blockers != ''
             ORDER BY u.update_date, u.id",
        )
        .await,
    );

    // 5. list_scoped_updates_for_voice (day, top-6 per employee, cited IDs)
    assert_no_updates_table_scan(
        "list_scoped_updates_for_voice(day)",
        &explain_plan(
            &pool,
            "SELECT u.id, u.employee_id, e.name AS employee_name, u.call_id, u.update_date,
                    u.yesterday_update, u.today_plan, u.blockers
             FROM updates u
             JOIN employees e ON e.id = u.employee_id
             WHERE u.update_date = '2026-02-28' AND u.employee_id IN (1, 2, 3)
             ORDER BY u.update_date DESC, u.id DESC",
        )
        .await,
    );
    assert_no_updates_table_scan(
        "list_scoped_updates_for_voice(top-6)",
        &explain_plan(
            &pool,
            "SELECT u.id, u.employee_id, e.name AS employee_name, u.call_id, u.update_date,
                    u.yesterday_update, u.today_plan, u.blockers
             FROM updates u
             JOIN employees e ON e.id = u.employee_id
             WHERE u.employee_id = 1 AND u.update_date <= '2026-02-28'
             ORDER BY u.update_date DESC, u.id DESC
             LIMIT 6",
        )
        .await,
    );
    assert_no_updates_table_scan(
        "list_scoped_updates_for_voice(cited)",
        &explain_plan(
            &pool,
            "SELECT u.id, u.employee_id, e.name AS employee_name, u.call_id, u.update_date,
                    u.yesterday_update, u.today_plan, u.blockers
             FROM updates u
             JOIN employees e ON e.id = u.employee_id
             WHERE u.id IN (1, 25, 50)
               AND u.employee_id IN (1, 2, 3)
               AND u.update_date <= '2026-02-28'",
        )
        .await,
    );
}

#[derive(Clone, Default)]
struct MockAiState {
    captured: Arc<Mutex<Vec<(String, Value)>>>,
}

async fn mock_execute_skill(
    AxumState(state): AxumState<MockAiState>,
    AxumPath(skill_id): AxumPath<String>,
    Json(body): Json<Value>,
) -> Json<Value> {
    let input = body.get("input").cloned().unwrap_or(json!({}));
    state
        .captured
        .lock()
        .unwrap()
        .push((skill_id.clone(), input.clone()));

    let output = match skill_id.as_str() {
        "dependency-detection" => {
            let as_of = input
                .get("as_of")
                .and_then(|v| v.as_str())
                .unwrap_or("2026-04-30");
            json!({
                "insights": [],
                "graph": { "as_of": as_of, "nodes": [], "edges": [] }
            })
        }
        "blocker-clustering" => json!({ "clusters": [], "unresolved_count": 0 }),
        "ask-standly" => {
            let q = input.get("question").and_then(|v| v.as_str()).unwrap_or("");
            let day = input
                .get("date")
                .and_then(|v| v.as_str())
                .unwrap_or("2026-04-30");
            json!({
                "question": q,
                "lead": "Mock grounded answer",
                "spoken": "Mock grounded answer",
                "items": [],
                "sources": [],
                "matchedInsightId": null,
                "handledBy": "ai-service",
                "intent": "search",
                "date": day,
                "grounded": false
            })
        }
        _ => json!({}),
    };

    Json(json!({
        "skill_id": skill_id,
        "status": "ok",
        "output": output
    }))
}

#[tokio::test]
async fn test_bounded_ai_and_voice_payloads_regression() {
    let mock_state = MockAiState::default();
    let mock_router = Router::new()
        .route(
            "/internal/skills/:skill_id/execute",
            post(mock_execute_skill),
        )
        .with_state(mock_state.clone());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, mock_router).await.unwrap();
    });

    let dir = TempDir::new().unwrap();
    let (app, state) = build_app(test_config(&dir, format!("http://{addr}")))
        .await
        .unwrap();

    // Clear seeded updates/commitments/calls and build a 90-day multi-team dataset.
    sqlx::query("DELETE FROM commitment_events")
        .execute(&state.pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM commitments")
        .execute(&state.pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM promises")
        .execute(&state.pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM corrections")
        .execute(&state.pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM updates")
        .execute(&state.pool)
        .await
        .unwrap();

    // Login as seeded Backend Tech Lead (scoped to Backend team only, not Frontend/Infra).
    let cookie = login_cookie(&app, "rahul.sharma@technova.example", "lead-be").await;

    // Fetch all employees to know which are Backend vs other teams.
    let emps: Vec<(i64, String, Option<String>)> =
        sqlx::query_as("SELECT id, name, role FROM employees ORDER BY id")
            .fetch_all(&state.pool)
            .await
            .unwrap();
    assert!(emps.len() >= 2, "expected seeded employees");

    let start = chrono::NaiveDate::from_ymd_opt(2026, 2, 1).unwrap();
    let as_of = (start + chrono::Duration::days(89))
        .format("%Y-%m-%d")
        .to_string();
    let cutoff = (start + chrono::Duration::days(86))
        .format("%Y-%m-%d")
        .to_string();

    let mut old_cited_update_id: Option<i64> = None;
    // Fetch scoped employees visible to rahul.sharma@technova.example via RBAC.
    let emp_req = Request::builder()
        .uri("/api/employees")
        .header(header::COOKIE, &cookie)
        .body(Body::empty())
        .unwrap();
    let emp_res = app.clone().oneshot(emp_req).await.unwrap();
    assert_eq!(emp_res.status(), StatusCode::OK);
    let visible_emps = body_json(emp_res).await;
    let scoped_ids: HashSet<i64> = visible_emps
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["id"].as_i64().unwrap())
        .collect();
    assert!(
        !scoped_ids.is_empty() && scoped_ids.len() < emps.len(),
        "expected Backend lead to see a strict subset of employees: scoped={scoped_ids:?}, all={emps:?}"
    );
    let first_scoped_emp = *scoped_ids.iter().min().unwrap();

    for day_offset in 0..90i64 {
        let d = (start + chrono::Duration::days(day_offset))
            .format("%Y-%m-%d")
            .to_string();
        for (eid, _, _) in &emps {
            // Only 4 days out of 90 have blockers; 86 days have empty blockers.
            let blockers = if day_offset == 87 || day_offset == 88 || day_offset == 89 {
                r#"["staging db migration lock"]"#
            } else if day_offset == 20 {
                r#"["transient ci flake"]"#
            } else {
                "[]"
            };
            let deps = if day_offset == 89 {
                r#"["waiting on schema review"]"#
            } else {
                "[]"
            };
            let res = sqlx::query(
                "INSERT INTO updates (employee_id, update_date, yesterday_update, today_plan, blockers, dependencies)
                 VALUES (?, ?, 'shipped PR', 'continue sprint', ?, ?)",
            )
            .bind(*eid)
            .bind(&d)
            .bind(blockers)
            .bind(deps)
            .execute(&state.pool)
            .await
            .unwrap();
            if day_offset == 10 && *eid == first_scoped_emp {
                old_cited_update_id = Some(res.last_insert_rowid());
            }
        }
    }

    // Add a delayed commitment citing the old update from day 10 (outside top-6 recent).
    let cited_uid = old_cited_update_id.unwrap();
    sqlx::query(
        "INSERT INTO commitments (employee_id, source_update_id, description, expected_date, status)
         VALUES (?, ?, 'Deliver API migration', '2026-02-20', 'open')",
    )
    .bind(first_scoped_emp)
    .bind(cited_uid)
    .execute(&state.pool)
    .await
    .unwrap();

    // Call GET /api/insights?as_of=...
    let req = Request::builder()
        .uri(format!("/api/insights?as_of={as_of}"))
        .header(header::COOKIE, &cookie)
        .body(Body::empty())
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    // Call GET /api/dependencies/graph?as_of=...
    let req = Request::builder()
        .uri(format!("/api/dependencies/graph?as_of={as_of}"))
        .header(header::COOKIE, &cookie)
        .body(Body::empty())
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    // Call GET /api/reports/daily?date=...
    let req = Request::builder()
        .uri(format!("/api/reports/daily?date={as_of}"))
        .header(header::COOKIE, &cookie)
        .body(Body::empty())
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let report = body_json(res).await;
    assert_eq!(
        report["summary"]["employees_registered"].as_u64().unwrap() as usize,
        scoped_ids.len()
    );
    assert_eq!(
        report["summary"]["updates_today"].as_u64().unwrap() as usize,
        scoped_ids.len()
    );
    assert_eq!(
        report["summary"]["blockers_reported_today"]
            .as_u64()
            .unwrap() as usize,
        scoped_ids.len()
    );
    assert_eq!(report["team"].as_array().unwrap().len(), scoped_ids.len());

    // Call POST /api/voice/query
    let csrf = cookie.split("standly_csrf=").nth(1).unwrap().to_string();
    let req = Request::builder()
        .method(Method::POST)
        .uri("/api/voice/query")
        .header(header::COOKIE, &cookie)
        .header("x-csrf-token", &csrf)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({ "question": "What commitments are overdue?", "date": as_of }).to_string(),
        ))
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    let captured = mock_state.captured.lock().unwrap().clone();

    // Verify dependency-detection received at most 1 update per employee in [as_of - 3 days, as_of].
    let dep_calls: Vec<&Value> = captured
        .iter()
        .filter(|(id, _)| id == "dependency-detection")
        .map(|(_, v)| v)
        .collect();
    assert!(!dep_calls.is_empty(), "expected dependency-detection call");
    for dep_in in dep_calls {
        let updates = dep_in["updates"].as_array().unwrap();
        assert!(
            updates.len() <= emps.len(),
            "dependency-detection received {} updates for {} employees (unbounded history!)",
            updates.len(),
            emps.len()
        );
        let mut seen_emps = HashSet::new();
        for u in updates {
            let udate = u["update_date"].as_str().unwrap();
            let eid = u["employee_id"].as_i64().unwrap();
            assert!(
                udate >= cutoff.as_str() && udate <= as_of.as_str(),
                "dependency-detection update {udate} outside [{cutoff}, {as_of}]"
            );
            assert!(
                seen_emps.insert(eid),
                "dependency-detection received multiple updates for employee {eid}"
            );
        }
        // Cross-team names must remain present.
        let names = dep_in["names"].as_object().unwrap();
        assert_eq!(names.len(), emps.len());
    }

    // Verify blocker-clustering received ONLY scoped employees, no `dependencies` key, and bounded rows.
    let blk_calls: Vec<&Value> = captured
        .iter()
        .filter(|(id, _)| id == "blocker-clustering")
        .map(|(_, v)| v)
        .collect();
    assert!(!blk_calls.is_empty(), "expected blocker-clustering call");
    for blk_in in blk_calls {
        let updates = blk_in["updates"].as_array().unwrap();
        // Each scoped employee has only 4 blocker rows out of 90 days (and day 89 is also latest).
        assert!(
            updates.len() <= scoped_ids.len() * 5,
            "blocker-clustering received {} updates (expected <= {} bounded rows)",
            updates.len(),
            scoped_ids.len() * 5
        );
        for u in updates {
            let eid = u["employee_id"].as_i64().unwrap();
            assert!(
                scoped_ids.contains(&eid),
                "blocker-clustering leaked out-of-scope employee {eid}"
            );
            assert!(
                u.get("dependencies").is_none(),
                "blocker-clustering payload must omit `dependencies` field"
            );
        }
    }

    // Verify ask-standly received bounded updates including the cited old update from day 10.
    let ask_in = captured
        .iter()
        .find(|(id, _)| id == "ask-standly")
        .map(|(_, v)| v)
        .expect("expected ask-standly call");
    let voice_updates = ask_in["updates"].as_array().unwrap();
    // Each scoped employee has at most 6 recent updates + 1 cited old update.
    assert!(
        voice_updates.len() <= scoped_ids.len() * 6 + 1,
        "ask-standly received {} updates (expected bounded <= {})",
        voice_updates.len(),
        scoped_ids.len() * 6 + 1
    );
    let voice_ids: HashSet<i64> = voice_updates
        .iter()
        .map(|u| u["id"].as_i64().unwrap())
        .collect();
    assert!(
        voice_ids.contains(&cited_uid),
        "ask-standly payload must include update_id {cited_uid} cited by commitment"
    );
    for u in voice_updates {
        let eid = u["employee_id"].as_i64().unwrap();
        assert!(scoped_ids.contains(&eid));
        assert!(u["update_date"].as_str().unwrap() <= as_of.as_str());
    }

    // Also check GET /api/updates filtered by employee_id and date returns exact 1 row.
    let req = Request::builder()
        .uri(format!(
            "/api/updates?employee_id={first_scoped_emp}&date={as_of}"
        ))
        .header(header::COOKIE, &cookie)
        .body(Body::empty())
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let filtered = body_json(res).await;
    let arr = filtered.as_array().unwrap();
    assert_eq!(arr.len(), 1);
    assert_eq!(arr[0]["employee_id"], first_scoped_emp);
    assert_eq!(arr[0]["update_date"], as_of);
}

#[tokio::test]
async fn test_empty_scope_and_secondary_sql_pushdowns() {
    let dir = TempDir::new().unwrap();
    let pool = standly_storage::db::init_pool(&dir.path().join("empty.db"))
        .await
        .unwrap();

    let empty_ids: HashSet<i64> = HashSet::new();
    let (blk_updates, blk_names) = standly_storage::updates::list_updates_for_blocker_clustering(
        &pool,
        "2026-04-30",
        &empty_ids,
    )
    .await
    .unwrap();
    assert!(blk_updates.is_empty());
    assert!(blk_names.is_empty());

    let voice_updates = standly_storage::updates::list_scoped_updates_for_voice(
        &pool,
        &empty_ids,
        "2026-04-30",
        &HashSet::from([1, 2]),
    )
    .await
    .unwrap();
    assert!(voice_updates.is_empty());

    let commits = standly_storage::commitments::fetch_commitments(
        &pool,
        "2026-04-30",
        &empty_ids,
        None,
        false,
    )
    .await
    .unwrap();
    assert!(commits.is_empty());

    // Out-of-scope filter_emp returns empty without error.
    let scoped = HashSet::from([1i64]);
    let commits_out = standly_storage::commitments::fetch_commitments(
        &pool,
        "2026-04-30",
        &scoped,
        Some(999),
        false,
    )
    .await
    .unwrap();
    assert!(commits_out.is_empty());

    // Verify migration 003 index exists in sqlite_master.
    let idx: Option<(String,)> = sqlx::query_as(
        "SELECT name FROM sqlite_master WHERE type = 'index' AND name = 'idx_updates_date_emp_id'",
    )
    .fetch_optional(&pool)
    .await
    .unwrap();
    assert!(
        idx.is_some(),
        "idx_updates_date_emp_id migration must be applied"
    );
}
