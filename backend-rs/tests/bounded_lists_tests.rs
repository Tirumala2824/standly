use std::time::Instant;

use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use standly_api::build_app;
use standly_api::config::{Config, RunMode};
use tempfile::TempDir;
use tower::ServiceExt;

fn test_config(dir: &TempDir, mode: RunMode) -> Config {
    Config {
        mode,
        bind_addr: "127.0.0.1:0".into(),
        db_path: dir.path().join("test.db"),
        seeds_dir: std::path::PathBuf::from("../seeds"),
        ai_service_url: "http://127.0.0.1:19999".into(),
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
        demo_now: chrono::DateTime::parse_from_rfc3339("2026-11-30T11:00:00+05:30").ok(),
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

async fn login_cookie(app: &axum::Router, email: &str, passcode: &str) -> String {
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
    for val in res.headers().get_all(header::SET_COOKIE) {
        let s = val.to_str().unwrap_or("");
        if let Some(rest) = s.strip_prefix("standly_session=") {
            if let Some(tok) = rest.split(';').next() {
                return format!("standly_session={tok}");
            }
        }
    }
    panic!("standly_session cookie missing for {email}");
}

async fn get_json_with_bytes(
    app: &axum::Router,
    uri: &str,
    cookie: &str,
) -> (StatusCode, Value, usize) {
    let req = Request::builder()
        .method(Method::GET)
        .uri(uri)
        .header(header::COOKIE, cookie)
        .body(Body::empty())
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    let len = bytes.len();
    let val = serde_json::from_slice(&bytes)
        .unwrap_or_else(|_| json!({ "raw": String::from_utf8_lossy(&bytes) }));
    (status, val, len)
}

#[tokio::test]
async fn test_calls_bounded_filters_counts_and_rbac_before_limit() {
    let dir = TempDir::new().unwrap();
    let (app, state) = build_app(test_config(&dir, RunMode::Demo)).await.unwrap();
    let cto_cookie = login_cookie(&app, "cto@technova.example", "exec-cto").await;
    let divya_cookie = login_cookie(&app, "divya.rao@technova.example", "team-fe").await;

    // Look up Divya Rao's employee_id and another employee's id
    let divya_id: i64 = sqlx::query_scalar("SELECT id FROM employees WHERE name = 'Divya Rao'")
        .fetch_one(&state.pool)
        .await
        .unwrap();
    let rahul_id: i64 = sqlx::query_scalar("SELECT id FROM employees WHERE name = 'Rahul Sharma'")
        .fetch_one(&state.pool)
        .await
        .unwrap();

    // Clear seeded calls so counts are deterministic
    sqlx::query("UPDATE updates SET call_id = NULL")
        .execute(&state.pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM calls")
        .execute(&state.pool)
        .await
        .unwrap();

    // Insert 4 older calls for Divya (in-scope for Divya)
    // - 1 live completed
    // - 1 simulated failed on today (retry_eligible -> attention)
    // - 1 seed completed with processing_status='failed' (attention)
    // - 1 live queued (attention)
    for (exec, src, st, proc_st, day) in [
        ("divya-1", "live", "completed", "processed", "2026-11-29"),
        ("divya-2", "simulated", "failed", "no_update", "2026-11-30"),
        ("divya-3", "seed", "completed", "failed", "2026-11-28"),
        ("divya-4", "live", "queued", "pending", "2026-11-30"),
    ] {
        sqlx::query(
            "INSERT INTO calls (employee_id, execution_id, status, source, call_date, processing_status)
             VALUES (?, ?, ?, ?, ?, ?)",
        )
        .bind(divya_id)
        .bind(exec)
        .bind(st)
        .bind(src)
        .bind(day)
        .bind(proc_st)
        .execute(&state.pool)
        .await
        .unwrap();
    }

    // Insert 10 NEWER calls for Rahul (out-of-scope for Divya, higher IDs)
    // One failed on a past day (NOT retry_eligible, NOT attention!)
    for i in 0..10 {
        let (st, src, day) = if i == 0 {
            ("failed", "live", "2026-11-20")
        } else {
            ("completed", "seed", "2026-11-29")
        };
        sqlx::query(
            "INSERT INTO calls (employee_id, execution_id, status, source, call_date, processing_status)
             VALUES (?, ?, ?, ?, ?, 'processed')",
        )
        .bind(rahul_id)
        .bind(format!("rahul-{i}"))
        .bind(st)
        .bind(src)
        .bind(day)
        .execute(&state.pool)
        .await
        .unwrap();
    }

    // 1. CTO sees all 14 calls when no params passed (backward compatibility)
    let (st, all_calls, _) = get_json_with_bytes(&app, "/api/calls", &cto_cookie).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(all_calls.as_array().unwrap().len(), 14);

    // 2. CTO counts match exact source & attention breakdown
    let (st, cto_counts, _) = get_json_with_bytes(&app, "/api/calls/counts", &cto_cookie).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(cto_counts["all"], 14);
    assert_eq!(cto_counts["live"], 3);
    assert_eq!(cto_counts["simulated"], 1);
    assert_eq!(cto_counts["seed"], 10);
    // Past-day failed call for Rahul is NOT retry_eligible, so only Divya's 3 attention calls count
    assert_eq!(cto_counts["attention"], 3);

    // 3. Source, status, attention_only, and limit filters
    let (st, live_calls, _) =
        get_json_with_bytes(&app, "/api/calls?source=live&limit=2", &cto_cookie).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(live_calls.as_array().unwrap().len(), 2);
    assert!(live_calls
        .as_array()
        .unwrap()
        .iter()
        .all(|c| c["source"] == "live"));

    let (st, att_calls, _) =
        get_json_with_bytes(&app, "/api/calls?attention_only=true&limit=2", &cto_cookie).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(att_calls.as_array().unwrap().len(), 2);

    let (st, zero_calls, _) = get_json_with_bytes(&app, "/api/calls?limit=0", &cto_cookie).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(zero_calls.as_array().unwrap().len(), 0);

    // 4. RBAC applied BEFORE LIMIT: Divya requests limit=3 despite 10 newer Rahul calls existing
    let (st, divya_calls, _) = get_json_with_bytes(&app, "/api/calls?limit=3", &divya_cookie).await;
    assert_eq!(st, StatusCode::OK);
    let divya_arr = divya_calls.as_array().unwrap();
    assert_eq!(
        divya_arr.len(),
        3,
        "RBAC must filter before LIMIT so Divya gets 3 in-scope calls"
    );
    assert!(divya_arr.iter().all(|c| c["employee_id"] == divya_id));

    // 5. Divya counts are scoped strictly to Divya
    let (st, divya_counts, _) = get_json_with_bytes(&app, "/api/calls/counts", &divya_cookie).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(divya_counts["all"], 4);
    assert_eq!(divya_counts["live"], 2);
    assert_eq!(divya_counts["simulated"], 1);
    assert_eq!(divya_counts["seed"], 1);
    assert_eq!(divya_counts["attention"], 3);
}

#[tokio::test]
async fn test_commitments_bounded_filters_counts_sort_and_rbac() {
    let dir = TempDir::new().unwrap();
    let (app, state) = build_app(test_config(&dir, RunMode::Demo)).await.unwrap();
    let cto_cookie = login_cookie(&app, "cto@technova.example", "exec-cto").await;
    let divya_cookie = login_cookie(&app, "divya.rao@technova.example", "team-fe").await;

    let divya_id: i64 = sqlx::query_scalar("SELECT id FROM employees WHERE name = 'Divya Rao'")
        .fetch_one(&state.pool)
        .await
        .unwrap();
    let rahul_id: i64 = sqlx::query_scalar("SELECT id FROM employees WHERE name = 'Rahul Sharma'")
        .fetch_one(&state.pool)
        .await
        .unwrap();

    sqlx::query("DELETE FROM commitment_events")
        .execute(&state.pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM commitments")
        .execute(&state.pool)
        .await
        .unwrap();

    // Insert 4 commitments for Rahul and 3 for Divya
    let insert_c = |emp_id: i64,
                    desc: &'static str,
                    exp: Option<&'static str>,
                    st: &'static str,
                    rd: i64,
                    ver: i64,
                    blk: Option<&'static str>| {
        let pool = state.pool.clone();
        async move {
            let res = sqlx::query(
                "INSERT INTO commitments (employee_id, description, expected_date, status, reported_done, verified, blocker)
                 VALUES (?, ?, ?, ?, ?, ?, ?)",
            )
            .bind(emp_id)
            .bind(desc)
            .bind(exp)
            .bind(st)
            .bind(rd)
            .bind(ver)
            .bind(blk)
            .execute(&pool)
            .await
            .unwrap();
            res.last_insert_rowid()
        }
    };

    // Rahul: 1 delayed (status=in_progress, expected < as_of, blocked, 3 events)
    let r1 = insert_c(
        rahul_id,
        "Ship auth%gateway",
        Some("2026-11-28"),
        "in_progress",
        0,
        0,
        Some("Waiting on DNS"),
    )
    .await;
    // Rahul: 1 reported_done awaiting verification (done_on 2026-11-30, 1 event)
    let r2 = insert_c(
        rahul_id,
        "Migrate billing schema",
        Some("2026-11-30"),
        "reported_done",
        1,
        0,
        None,
    )
    .await;
    // Rahul: 1 verified done (done_on 2026-11-29)
    let r3 = insert_c(
        rahul_id,
        "Rotate staging keys",
        Some("2026-11-29"),
        "reported_done",
        1,
        1,
        None,
    )
    .await;
    // Rahul: 1 in_progress not delayed, not blocked
    let _r4 = insert_c(
        rahul_id,
        "Write runbook",
        Some("2026-12-05"),
        "in_progress",
        0,
        0,
        None,
    )
    .await;

    // Divya: 1 open, blocked, 2 events
    let d1 = insert_c(
        divya_id,
        "Fix checkout modal",
        Some("2026-12-01"),
        "open",
        0,
        0,
        Some("Design review"),
    )
    .await;
    // Divya: 1 reported_done awaiting verification, done_on 2026-11-30
    let d2 = insert_c(
        divya_id,
        "Audit CSS tokens",
        Some("2026-11-30"),
        "reported_done",
        1,
        0,
        None,
    )
    .await;
    // Divya: 1 open, not blocked
    let _d3 = insert_c(
        divya_id,
        "Update icons",
        Some("2026-12-02"),
        "open",
        0,
        0,
        None,
    )
    .await;

    for (cid, ev_st, day) in [
        (r1, "open", "2026-11-26"),
        (r1, "in_progress", "2026-11-27"),
        (r1, "blocked", "2026-11-28"),
        (r2, "reported_done", "2026-11-30"),
        (r3, "reported_done", "2026-11-29"),
        (d1, "open", "2026-11-28"),
        (d1, "blocked", "2026-11-29"),
        (d2, "reported_done", "2026-11-30"),
    ] {
        sqlx::query(
            "INSERT INTO commitment_events (commitment_id, status, note, event_date, actor)
             VALUES (?, ?, 'note', ?, 'standly')",
        )
        .bind(cid)
        .bind(ev_st)
        .bind(day)
        .execute(&state.pool)
        .await
        .unwrap();
    }

    // 1. Counts for CTO
    let (st, counts, _) = get_json_with_bytes(
        &app,
        "/api/commitments/counts?as_of=2026-11-30",
        &cto_cookie,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(counts["all"], 7);
    assert_eq!(counts["active"], 4);
    assert_eq!(counts["awaiting"], 2);

    // 2. Counts with q search (literal '%' should match 'auth%gateway' and NOT act as wildcard)
    let (st, q_counts, _) = get_json_with_bytes(
        &app,
        "/api/commitments/counts?as_of=2026-11-30&view=active&q=%25",
        &cto_cookie,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(q_counts["matching"], 1);

    // 3. sort=events_desc + limit=2 + include_events=true returns top 2 by event count (r1 with 3, d1 with 2)
    let (st, sorted, _) = get_json_with_bytes(
        &app,
        "/api/commitments?as_of=2026-11-30&view=active&include_events=true&sort=events_desc&limit=2",
        &cto_cookie,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let arr = sorted.as_array().unwrap();
    assert_eq!(arr.len(), 2);
    assert_eq!(arr[0]["id"], r1);
    assert_eq!(arr[0]["events"].as_array().unwrap().len(), 3);
    assert_eq!(arr[1]["id"], d1);
    assert_eq!(arr[1]["events"].as_array().unwrap().len(), 2);

    // 4. done_on without include_events
    let (st, done_today, _) = get_json_with_bytes(
        &app,
        "/api/commitments?as_of=2026-11-30&done_on=2026-11-30",
        &cto_cookie,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let done_arr = done_today.as_array().unwrap();
    assert_eq!(done_arr.len(), 2);
    assert!(done_arr.iter().all(|c| c.get("events").is_none()));

    // 5. blocked_only
    let (st, blocked, _) = get_json_with_bytes(
        &app,
        "/api/commitments?as_of=2026-11-30&blocked_only=true&limit=15",
        &cto_cookie,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(blocked.as_array().unwrap().len(), 2);

    // 6. status=open,delayed (matches r1 delayed, d1 open, d3 open; excludes r4 in_progress and reported_done)
    let (st, open_or_delayed, _) = get_json_with_bytes(
        &app,
        "/api/commitments?as_of=2026-11-30&status=open,delayed",
        &cto_cookie,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(open_or_delayed.as_array().unwrap().len(), 3);

    // 7. status=open,delayed&limit=1 (used by /ask)
    let (st, ask_check, _) = get_json_with_bytes(
        &app,
        "/api/commitments?as_of=2026-11-30&status=open,delayed&limit=1",
        &cto_cookie,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(ask_check.as_array().unwrap().len(), 1);

    // 8. employee_names + view=active (used by /items/[id])
    let (st, by_names, _) = get_json_with_bytes(
        &app,
        "/api/commitments?as_of=2026-11-30&view=active&employee_names=Divya%20Rao&limit=8",
        &cto_cookie,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(by_names.as_array().unwrap().len(), 2);
    assert!(by_names
        .as_array()
        .unwrap()
        .iter()
        .all(|c| c["employee_name"] == "Divya Rao"));

    // 9. RBAC before LIMIT for Divya
    let (st, divya_list, _) = get_json_with_bytes(
        &app,
        "/api/commitments?as_of=2026-11-30&view=active&limit=2",
        &divya_cookie,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let d_arr = divya_list.as_array().unwrap();
    assert_eq!(d_arr.len(), 2);
    assert!(d_arr.iter().all(|c| c["employee_id"] == divya_id));

    let (st, divya_counts, _) = get_json_with_bytes(
        &app,
        "/api/commitments/counts?as_of=2026-11-30",
        &divya_cookie,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(divya_counts["all"], 3);
    assert_eq!(divya_counts["active"], 2);
    assert_eq!(divya_counts["awaiting"], 1);
}

#[tokio::test]
async fn test_actions_bounded_filters_counts_and_rbac_before_limit() {
    let dir = TempDir::new().unwrap();
    let (app, state) = build_app(test_config(&dir, RunMode::Demo)).await.unwrap();
    let cto_cookie = login_cookie(&app, "cto@technova.example", "exec-cto").await;
    let divya_cookie = login_cookie(&app, "divya.rao@technova.example", "team-fe").await;

    let divya_id: i64 = sqlx::query_scalar("SELECT id FROM employees WHERE name = 'Divya Rao'")
        .fetch_one(&state.pool)
        .await
        .unwrap();
    let rahul_id: i64 = sqlx::query_scalar("SELECT id FROM employees WHERE name = 'Rahul Sharma'")
        .fetch_one(&state.pool)
        .await
        .unwrap();

    sqlx::query("DELETE FROM actions")
        .execute(&state.pool)
        .await
        .unwrap();

    // 2 proposed + 2 approved for Divya, 1 proposed with NULL target (visible to all), and 6 newer proposed + 4 newer rejected for Rahul
    for (idx, (tid, st)) in [
        (Some(divya_id), "proposed"),
        (Some(divya_id), "proposed"),
        (Some(divya_id), "approved"),
        (Some(divya_id), "delivered"),
        (None, "proposed"),
        (Some(rahul_id), "proposed"),
        (Some(rahul_id), "proposed"),
        (Some(rahul_id), "proposed"),
        (Some(rahul_id), "proposed"),
        (Some(rahul_id), "proposed"),
        (Some(rahul_id), "proposed"),
        (Some(rahul_id), "rejected"),
        (Some(rahul_id), "rejected"),
        (Some(rahul_id), "rejected"),
        (Some(rahul_id), "rejected"),
    ]
    .into_iter()
    .enumerate()
    {
        sqlx::query(
            "INSERT INTO actions (insight_id, kind, description, target_employee_id, payload, state, created_date)
             VALUES (?, 'follow_up_question', ?, ?, '{}', ?, '2026-11-30')",
        )
        .bind(format!("ins-{idx}"))
        .bind(format!("Action {idx}"))
        .bind(tid)
        .bind(st)
        .execute(&state.pool)
        .await
        .unwrap();
    }

    // CTO counts
    let (st, cto_counts, _) = get_json_with_bytes(&app, "/api/actions/counts", &cto_cookie).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(cto_counts["all"], 15);
    assert_eq!(cto_counts["proposed"], 9);
    assert_eq!(cto_counts["decided"], 6);

    // CTO bounded proposed (limit=4) and decided (exclude_state=proposed&limit=3)
    let (st, prop4, _) =
        get_json_with_bytes(&app, "/api/actions?state=proposed&limit=4", &cto_cookie).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(prop4.as_array().unwrap().len(), 4);
    assert!(prop4
        .as_array()
        .unwrap()
        .iter()
        .all(|a| a["state"] == "proposed"));

    let (st, dec3, _) = get_json_with_bytes(
        &app,
        "/api/actions?exclude_state=proposed&limit=3",
        &cto_cookie,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(dec3.as_array().unwrap().len(), 3);
    assert!(dec3
        .as_array()
        .unwrap()
        .iter()
        .all(|a| a["state"] != "proposed"));

    // Divya RBAC before LIMIT: sees her 2 proposed + 1 NULL-target proposed = 3 proposed despite 6 newer Rahul proposed
    let (st, divya_prop, _) =
        get_json_with_bytes(&app, "/api/actions?state=proposed&limit=3", &divya_cookie).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(divya_prop.as_array().unwrap().len(), 3);

    let (st, divya_counts, _) =
        get_json_with_bytes(&app, "/api/actions/counts", &divya_cookie).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(divya_counts["all"], 5);
    assert_eq!(divya_counts["proposed"], 3);
    assert_eq!(divya_counts["decided"], 2);
}

#[tokio::test]
async fn test_50_employee_30_day_benchmark_payload_reduction() {
    let dir = TempDir::new().unwrap();
    let (app, state) = build_app(test_config(&dir, RunMode::Demo)).await.unwrap();
    let cto_cookie = login_cookie(&app, "cto@technova.example", "exec-cto").await;

    // Seed 50 employees, 30 days -> 1,500 calls, 250 commitments, 750 commitment_events, 120 actions
    let team_id: i64 = sqlx::query_scalar("SELECT id FROM teams LIMIT 1")
        .fetch_one(&state.pool)
        .await
        .unwrap();

    sqlx::query("DELETE FROM commitment_events")
        .execute(&state.pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM commitments")
        .execute(&state.pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM actions")
        .execute(&state.pool)
        .await
        .unwrap();
    sqlx::query("UPDATE updates SET call_id = NULL")
        .execute(&state.pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM calls")
        .execute(&state.pool)
        .await
        .unwrap();

    let mut emp_ids: Vec<(i64, String)> = Vec::new();
    for i in 0..50 {
        let name = format!("Bench Engineer {i:02}");
        let res = sqlx::query(
            "INSERT INTO employees (team_id, name, phone, role, consent)
             VALUES (?, ?, ?, 'Engineer · Platform', 1)",
        )
        .bind(team_id)
        .bind(&name)
        .bind(format!("+9198000000{i:02}"))
        .execute(&state.pool)
        .await
        .unwrap();
        emp_ids.push((res.last_insert_rowid(), name));
    }

    let mut tx = state.pool.begin().await.unwrap();

    // 1,500 calls across 30 days (50 * 30)
    for day_idx in 1..=30 {
        let day = format!("2026-11-{day_idx:02}");
        for (e_idx, (eid, _)) in emp_ids.iter().enumerate() {
            let src = if e_idx % 10 == 0 {
                "live"
            } else if e_idx % 5 == 0 {
                "simulated"
            } else {
                "seed"
            };
            let st = if day_idx == 30 && e_idx < 6 {
                "failed"
            } else {
                "completed"
            };
            sqlx::query(
                "INSERT INTO calls (employee_id, execution_id, status, provider_status, source, call_date, duration_seconds, processing_status)
                 VALUES (?, ?, ?, 'completed', ?, ?, 95.0, 'processed')",
            )
            .bind(eid)
            .bind(format!("bench-exec-{day_idx:02}-{e_idx:02}"))
            .bind(st)
            .bind(src)
            .bind(&day)
            .execute(&mut *tx)
            .await
            .unwrap();
        }
    }

    // 250 commitments (5 per employee) with 3 events each = 750 events
    for (e_idx, (eid, _)) in emp_ids.iter().enumerate() {
        for c_idx in 0..5 {
            let is_done = c_idx == 4;
            let status = if is_done {
                "reported_done"
            } else if c_idx == 0 {
                "open"
            } else {
                "in_progress"
            };
            let blocker = if !is_done && c_idx == 1 {
                Some("Waiting on upstream staging environment deployment and schema migration")
            } else {
                None
            };
            let exp = if c_idx == 0 {
                "2026-11-28"
            } else {
                "2026-12-03"
            };
            let res = sqlx::query(
                "INSERT INTO commitments (employee_id, description, expected_date, status, reported_done, verified, blocker)
                 VALUES (?, ?, ?, ?, ?, ?, ?)",
            )
            .bind(eid)
            .bind(format!(
                "Deliver milestone {c_idx} for service component {e_idx:02} with integration tests"
            ))
            .bind(exp)
            .bind(status)
            .bind(if is_done { 1 } else { 0 })
            .bind(if is_done && e_idx % 2 == 0 { 1 } else { 0 })
            .bind(blocker)
            .execute(&mut *tx)
            .await
            .unwrap();
            let cid = res.last_insert_rowid();
            for ev_i in 0..3 {
                let ev_st = if is_done && ev_i == 2 {
                    "reported_done"
                } else if ev_i == 0 {
                    "open"
                } else {
                    "in_progress"
                };
                let ev_day = if is_done && ev_i == 2 && e_idx < 5 {
                    "2026-11-30"
                } else {
                    "2026-11-27"
                };
                sqlx::query(
                    "INSERT INTO commitment_events (commitment_id, status, note, event_date, actor)
                     VALUES (?, ?, 'standup progress update recorded', ?, 'standly')",
                )
                .bind(cid)
                .bind(ev_st)
                .bind(ev_day)
                .execute(&mut *tx)
                .await
                .unwrap();
            }
        }
    }

    // 120 actions (10 proposed, 110 decided)
    for i in 0..120 {
        let (eid, _) = emp_ids[i % emp_ids.len()];
        let st = if i < 10 { "proposed" } else { "approved" };
        sqlx::query(
            "INSERT INTO actions (insight_id, kind, description, target_employee_id, payload, state, created_date)
             VALUES (?, 'follow_up_question', ?, ?, '{\"question\":\"Any update on the dependency?\"}', ?, '2026-11-30')",
        )
        .bind(format!("bench-ins-{i}"))
        .bind(format!("Follow up on dependency item #{i} during next standup call"))
        .bind(eid)
        .bind(st)
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();

    // --- Measure /api/calls ---
    let t0 = Instant::now();
    let (_, _, calls_unbounded_bytes) = get_json_with_bytes(&app, "/api/calls", &cto_cookie).await;
    let calls_unbounded_ms = t0.elapsed().as_secs_f64() * 1000.0;

    let t1 = Instant::now();
    let (_, calls_page, calls_b1) =
        get_json_with_bytes(&app, "/api/calls?limit=120", &cto_cookie).await;
    let (_, calls_att, calls_b2) =
        get_json_with_bytes(&app, "/api/calls?attention_only=true&limit=10", &cto_cookie).await;
    let (_, calls_cnt, calls_b3) =
        get_json_with_bytes(&app, "/api/calls/counts", &cto_cookie).await;
    let calls_bounded_ms = t1.elapsed().as_secs_f64() * 1000.0;
    let calls_bounded_bytes = calls_b1 + calls_b2 + calls_b3;
    assert_eq!(calls_page.as_array().unwrap().len(), 120);
    assert_eq!(calls_att.as_array().unwrap().len(), 6);
    assert_eq!(calls_cnt["all"], 1500);

    // --- Measure /api/commitments ---
    let t2 = Instant::now();
    let (_, _, comm_unbounded_bytes) = get_json_with_bytes(
        &app,
        "/api/commitments?as_of=2026-11-30&include_events=true",
        &cto_cookie,
    )
    .await;
    let comm_unbounded_ms = t2.elapsed().as_secs_f64() * 1000.0;

    let t3 = Instant::now();
    let (_, comm_page, comm_b1) = get_json_with_bytes(
        &app,
        "/api/commitments?as_of=2026-11-30&view=active&include_events=true&sort=events_desc&limit=80",
        &cto_cookie,
    )
    .await;
    let (_, comm_cnt, comm_b2) = get_json_with_bytes(
        &app,
        "/api/commitments/counts?as_of=2026-11-30",
        &cto_cookie,
    )
    .await;
    let comm_bounded_ms = t3.elapsed().as_secs_f64() * 1000.0;
    let comm_bounded_bytes = comm_b1 + comm_b2;
    assert_eq!(comm_page.as_array().unwrap().len(), 80);
    assert_eq!(comm_cnt["all"], 250);

    // /brief bounded commitments
    let (_, brief_done, brief_b1) = get_json_with_bytes(
        &app,
        "/api/commitments?as_of=2026-11-30&done_on=2026-11-30",
        &cto_cookie,
    )
    .await;
    let (_, brief_blk, brief_b2) = get_json_with_bytes(
        &app,
        "/api/commitments?as_of=2026-11-30&blocked_only=true&limit=15",
        &cto_cookie,
    )
    .await;
    let brief_bounded_bytes = brief_b1 + brief_b2;
    assert_eq!(brief_done.as_array().unwrap().len(), 5);
    assert_eq!(brief_blk.as_array().unwrap().len(), 15);

    // /items/[id] bounded commitments
    let (_, item_rel, item_bounded_bytes) = get_json_with_bytes(
        &app,
        "/api/commitments?as_of=2026-11-30&view=active&employee_names=Bench%20Engineer%2000,Bench%20Engineer%2001&limit=8",
        &cto_cookie,
    )
    .await;
    assert_eq!(item_rel.as_array().unwrap().len(), 8);

    // /ask bounded commitments
    let (_, ask_one, ask_bounded_bytes) = get_json_with_bytes(
        &app,
        "/api/commitments?as_of=2026-11-30&status=open,delayed&limit=1",
        &cto_cookie,
    )
    .await;
    assert_eq!(ask_one.as_array().unwrap().len(), 1);

    // --- Measure /api/actions ---
    let (_, _, actions_unbounded_bytes) =
        get_json_with_bytes(&app, "/api/actions", &cto_cookie).await;
    let (_, dash_act, dash_b1) =
        get_json_with_bytes(&app, "/api/actions?state=proposed&limit=4", &cto_cookie).await;
    let (_, act_cnt, dash_b2) = get_json_with_bytes(&app, "/api/actions/counts", &cto_cookie).await;
    let dash_bounded_bytes = dash_b1 + dash_b2;
    assert_eq!(dash_act.as_array().unwrap().len(), 4);
    assert_eq!(act_cnt["proposed"], 10);
    assert_eq!(act_cnt["decided"], 110);

    let (_, rev_prop, rev_b1) =
        get_json_with_bytes(&app, "/api/actions?state=proposed", &cto_cookie).await;
    let (_, rev_dec, rev_b2) = get_json_with_bytes(
        &app,
        "/api/actions?exclude_state=proposed&limit=8",
        &cto_cookie,
    )
    .await;
    let review_bounded_bytes = rev_b1 + rev_b2 + dash_b2;
    assert_eq!(rev_prop.as_array().unwrap().len(), 10);
    assert_eq!(rev_dec.as_array().unwrap().len(), 8);

    let pct_reduction = |before: usize, after: usize| -> f64 {
        ((before as f64 - after as f64) / before as f64) * 100.0
    };

    let calls_red = pct_reduction(calls_unbounded_bytes, calls_bounded_bytes);
    let comm_red = pct_reduction(comm_unbounded_bytes, comm_bounded_bytes);
    let brief_red = pct_reduction(comm_unbounded_bytes, brief_bounded_bytes);
    let item_red = pct_reduction(comm_unbounded_bytes, item_bounded_bytes);
    let ask_red = pct_reduction(comm_unbounded_bytes, ask_bounded_bytes);
    let dash_red = pct_reduction(actions_unbounded_bytes, dash_bounded_bytes);
    let rev_red = pct_reduction(actions_unbounded_bytes, review_bounded_bytes);

    eprintln!("=== 50-employee / 30-day benchmark ===");
    eprintln!("/calls:       {calls_unbounded_bytes}B ({calls_unbounded_ms:.2}ms) -> {calls_bounded_bytes}B ({calls_bounded_ms:.2}ms) [{calls_red:.1}% reduction]");
    eprintln!("/commitments: {comm_unbounded_bytes}B ({comm_unbounded_ms:.2}ms) -> {comm_bounded_bytes}B ({comm_bounded_ms:.2}ms) [{comm_red:.1}% reduction]");
    eprintln!("/brief:       {comm_unbounded_bytes}B -> {brief_bounded_bytes}B [{brief_red:.1}% reduction]");
    eprintln!(
        "/items/[id]:  {comm_unbounded_bytes}B -> {item_bounded_bytes}B [{item_red:.1}% reduction]"
    );
    eprintln!(
        "/ask:         {comm_unbounded_bytes}B -> {ask_bounded_bytes}B [{ask_red:.1}% reduction]"
    );
    eprintln!("/ (actions):  {actions_unbounded_bytes}B -> {dash_bounded_bytes}B [{dash_red:.1}% reduction]");
    eprintln!("/review:      {actions_unbounded_bytes}B -> {review_bounded_bytes}B [{rev_red:.1}% reduction]");

    assert!(calls_red >= 60.0, "/calls reduction {calls_red:.1}% < 60%");
    assert!(
        comm_red >= 60.0,
        "/commitments reduction {comm_red:.1}% < 60%"
    );
    assert!(brief_red >= 60.0, "/brief reduction {brief_red:.1}% < 60%");
    assert!(
        item_red >= 60.0,
        "/items/[id] reduction {item_red:.1}% < 60%"
    );
    assert!(ask_red >= 60.0, "/ask reduction {ask_red:.1}% < 60%");
    assert!(dash_red >= 60.0, "/ actions reduction {dash_red:.1}% < 60%");
    assert!(
        rev_red >= 60.0,
        "/review actions reduction {rev_red:.1}% < 60%"
    );
}
