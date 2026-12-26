use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use axum::routing::post;
use axum::{Json, Router};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use standly_api::build_app;
use standly_api::config::{Config, RunMode};
use tempfile::TempDir;
use tokio::net::TcpListener;
use tower::ServiceExt;

fn make_config(dir: &TempDir, mode: RunMode) -> Config {
    Config {
        mode,
        bind_addr: "127.0.0.1:0".into(),
        db_path: dir.path().join("batch_test.db"),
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
        demo_now: chrono::DateTime::parse_from_rfc3339("2026-12-18T10:30:00+05:30").ok(),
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

async fn login_as(app: &axum::Router, email: &str, passcode: &str) -> (String, String) {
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
    (session.unwrap(), csrf.unwrap())
}

async fn authed_post(
    app: &axum::Router,
    uri: &str,
    session: &str,
    csrf: &str,
    payload: Value,
) -> (StatusCode, Value) {
    let req = Request::builder()
        .method(Method::POST)
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .header(
            header::COOKIE,
            format!("standly_session={session}; standly_csrf={csrf}"),
        )
        .header("x-csrf-token", csrf)
        .body(Body::from(payload.to_string()))
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let body = body_json(res).await;
    (status, body)
}

#[allow(clippy::too_many_arguments)]
async fn insert_employee(
    pool: &sqlx::SqlitePool,
    name: &str,
    role: &str,
    phone: &str,
    consent: i64,
    skip_date: Option<&str>,
    cw_start: &str,
    cw_end: &str,
) -> i64 {
    let team_id: i64 = sqlx::query_scalar("SELECT id FROM teams ORDER BY id LIMIT 1")
        .fetch_optional(pool)
        .await
        .unwrap()
        .unwrap_or(1);
    let res = sqlx::query(
        "INSERT INTO employees (team_id, name, role, phone, language, consent, skip_date, calling_window_start, calling_window_end, timezone)
         VALUES (?, ?, ?, ?, 'en', ?, ?, ?, ?, 'Asia/Kolkata')",
    )
    .bind(team_id)
    .bind(name)
    .bind(role)
    .bind(phone)
    .bind(consent)
    .bind(skip_date)
    .bind(cw_start)
    .bind(cw_end)
    .execute(pool)
    .await
    .unwrap();
    res.last_insert_rowid()
}

#[tokio::test]
async fn test_batch_calls_forbidden_without_permission() {
    let dir = TempDir::new().unwrap();
    let (app, _state) = build_app(make_config(&dir, RunMode::Demo)).await.unwrap();
    let (session, csrf) = login_as(&app, "divya.rao@technova.example", "team-fe").await;

    let (status_prev, _) =
        authed_post(&app, "/api/calls/batch/preview", &session, &csrf, json!({})).await;
    assert_eq!(status_prev, StatusCode::FORBIDDEN);

    let (status_init, _) = authed_post(
        &app,
        "/api/calls/batch/initiate",
        &session,
        &csrf,
        json!({}),
    )
    .await;
    assert_eq!(status_init, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn test_batch_calls_guards_dedup_audit_actions_and_demo_mode() {
    let dir = TempDir::new().unwrap();
    let (app, state) = build_app(make_config(&dir, RunMode::Demo)).await.unwrap();
    let (session, csrf) = login_as(&app, "em.platform@technova.example", "mgr-eng").await;

    let today = state.config.today_ist();
    let emp_eligible = insert_employee(
        &state.pool,
        "Alpha Eligible",
        "Engineer · Squad Alpha",
        "+919900000101",
        1,
        None,
        "09:00",
        "18:00",
    )
    .await;
    let emp_no_consent = insert_employee(
        &state.pool,
        "Beta NoConsent",
        "Engineer · Squad Alpha",
        "+919900000102",
        0,
        None,
        "09:00",
        "18:00",
    )
    .await;
    let emp_skipping = insert_employee(
        &state.pool,
        "Gamma Skipping",
        "Engineer · Squad Alpha",
        "+919900000103",
        1,
        Some(&today),
        "09:00",
        "18:00",
    )
    .await;
    let emp_out_window = insert_employee(
        &state.pool,
        "Delta OutWindow",
        "Engineer · Squad Alpha",
        "+919900000104",
        1,
        None,
        "14:00",
        "18:00",
    )
    .await;
    let emp_completed = insert_employee(
        &state.pool,
        "Epsilon Completed",
        "Engineer · Squad Alpha",
        "+919900000105",
        1,
        None,
        "09:00",
        "18:00",
    )
    .await;
    let emp_failed_prev = insert_employee(
        &state.pool,
        "Zeta Retryable",
        "Engineer · Squad Alpha",
        "+919900000106",
        1,
        None,
        "09:00",
        "18:00",
    )
    .await;
    let _emp_other_team = insert_employee(
        &state.pool,
        "Eta OtherSquad",
        "Engineer · Squad Beta",
        "+919900000107",
        1,
        None,
        "09:00",
        "18:00",
    )
    .await;

    // Seed an already-completed call today for Epsilon, and a failed call today for Zeta (still retryable).
    sqlx::query(
        "INSERT INTO calls (employee_id, execution_id, status, source, call_date) VALUES (?, 'exec-done', 'completed', 'simulated', ?)",
    )
    .bind(emp_completed)
    .bind(&today)
    .execute(&state.pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO calls (employee_id, execution_id, status, source, call_date) VALUES (?, 'exec-fail', 'failed', 'simulated', ?)",
    )
    .bind(emp_failed_prev)
    .bind(&today)
    .execute(&state.pool)
    .await
    .unwrap();

    // Seed an approved follow-up action targeting Alpha Eligible.
    let action_id: i64 = sqlx::query(
        "INSERT INTO actions (kind, description, target_employee_id, payload, state)
         VALUES ('follow_up_question', 'Check migration ETA', ?, '{\"question\":\"When will migration land?\"}', 'approved')",
    )
    .bind(emp_eligible)
    .execute(&state.pool)
    .await
    .unwrap()
    .last_insert_rowid();

    // 1. Preview Squad Alpha
    let (status, prev) = authed_post(
        &app,
        "/api/calls/batch/preview",
        &session,
        &csrf,
        json!({ "team": "Squad Alpha" }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(prev["is_simulated"], true);
    assert_eq!(prev["mode"], "simulated");

    let eligible_ids: Vec<i64> = prev["eligible"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["employee_id"].as_i64().unwrap())
        .collect();
    assert_eq!(eligible_ids, vec![emp_eligible, emp_failed_prev]);

    let skipped_codes: std::collections::HashMap<i64, String> = prev["skipped"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| {
            (
                s["employee_id"].as_i64().unwrap(),
                s["reason_code"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    assert_eq!(
        skipped_codes.get(&emp_no_consent).map(String::as_str),
        Some("no_consent")
    );
    assert_eq!(
        skipped_codes.get(&emp_skipping).map(String::as_str),
        Some("skipped_today")
    );
    assert_eq!(
        skipped_codes.get(&emp_out_window).map(String::as_str),
        Some("outside_calling_window")
    );
    assert_eq!(
        skipped_codes.get(&emp_completed).map(String::as_str),
        Some("already_called_today")
    );

    // 2. Initiate Squad Alpha
    let (status, init) = authed_post(
        &app,
        "/api/calls/batch/initiate",
        &session,
        &csrf,
        json!({ "team": "Squad Alpha" }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(init["is_simulated"], true);
    assert_eq!(init["mode"], "simulated");
    assert_eq!(init["failed"].as_array().unwrap().len(), 0);

    let initiated = init["initiated"].as_array().unwrap();
    assert_eq!(initiated.len(), 2);
    for item in initiated {
        assert_eq!(item["source"], "simulated");
        assert_eq!(item["is_simulated"], true);
    }
    let alpha_call_id = initiated
        .iter()
        .find(|i| i["employee_id"] == emp_eligible)
        .unwrap()["call_id"]
        .as_i64()
        .unwrap();

    // Verify approved action was marked delivered for Alpha's call
    let (action_state, delivered_call_id): (String, Option<i64>) =
        sqlx::query_as("SELECT state, delivered_call_id FROM actions WHERE id = ?")
            .bind(action_id)
            .fetch_one(&state.pool)
            .await
            .unwrap();
    assert_eq!(action_state, "delivered");
    assert_eq!(delivered_call_id, Some(alpha_call_id));

    // Verify audit_log entries exist for both initiated calls
    let cid_str = alpha_call_id.to_string();
    let (audit_count,): (i64,) = sqlx::query_as(
        "SELECT COUNT(*) FROM audit_log WHERE action = 'call_initiated' AND target_id = ?",
    )
    .bind(&cid_str)
    .fetch_one(&state.pool)
    .await
    .unwrap();
    assert_eq!(audit_count, 1);

    // 3. Re-running batch initiate does not place duplicate calls
    let (status, second) = authed_post(
        &app,
        "/api/calls/batch/initiate",
        &session,
        &csrf,
        json!({ "team": "Squad Alpha" }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(second["initiated"].as_array().unwrap().len(), 0);
    let second_skipped: std::collections::HashMap<i64, String> = second["skipped"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| {
            (
                s["employee_id"].as_i64().unwrap(),
                s["reason_code"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    assert_eq!(
        second_skipped.get(&emp_eligible).map(String::as_str),
        Some("already_called_today")
    );
    assert_eq!(
        second_skipped.get(&emp_failed_prev).map(String::as_str),
        Some("already_called_today")
    );
}

#[tokio::test]
async fn test_batch_calls_enforces_team_lead_scope_on_explicit_ids() {
    let dir = TempDir::new().unwrap();
    let (app, state) = build_app(make_config(&dir, RunMode::Demo)).await.unwrap();
    // Rahul Sharma is team_lead for Backend Development (scope = "team")
    let (session, csrf) = login_as(&app, "rahul.sharma@technova.example", "lead-be").await;

    let emp_be = insert_employee(
        &state.pool,
        "Backend InScope",
        "Engineer · Backend Development",
        "+919900000201",
        1,
        None,
        "09:00",
        "18:00",
    )
    .await;
    let emp_fe = insert_employee(
        &state.pool,
        "Frontend OutOfScope",
        "Engineer · Frontend Development",
        "+919900000202",
        1,
        None,
        "09:00",
        "18:00",
    )
    .await;

    let (status, init) = authed_post(
        &app,
        "/api/calls/batch/initiate",
        &session,
        &csrf,
        json!({ "employee_ids": [emp_be, emp_fe, 999999] }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let initiated = init["initiated"].as_array().unwrap();
    assert_eq!(initiated.len(), 1);
    assert_eq!(initiated[0]["employee_id"], emp_be);

    let skipped: std::collections::HashMap<i64, String> = init["skipped"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| {
            (
                s["employee_id"].as_i64().unwrap(),
                s["reason_code"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    assert_eq!(
        skipped.get(&emp_fe).map(String::as_str),
        Some("out_of_scope")
    );
    assert_eq!(
        skipped.get(&999999).map(String::as_str),
        Some("out_of_scope")
    );
}

#[tokio::test]
async fn test_batch_calls_isolates_partial_provider_failure() {
    let mock_bolna = Router::new().route(
        "/call",
        post(|Json(body): Json<Value>| async move {
            let phone = body
                .get("recipient_phone_number")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            if phone == "+919900000302" {
                (
                    StatusCode::BAD_GATEWAY,
                    Json(json!({ "detail": "upstream voice carrier timeout" })),
                )
            } else {
                (
                    StatusCode::OK,
                    Json(json!({ "execution_id": "bolna-live-exec-1", "status": "queued" })),
                )
            }
        }),
    );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, mock_bolna).await;
    });

    let dir = TempDir::new().unwrap();
    let mut cfg = make_config(&dir, RunMode::Local);
    cfg.bolna_base_url = format!("http://{addr}");
    cfg.bolna_api_key = Some("test-bolna-key".into());
    cfg.bolna_agent_id = Some("agent-test-1".into());

    let (app, state) = build_app(cfg).await.unwrap();
    let (session, csrf) = login_as(&app, "em.platform@technova.example", "mgr-eng").await;

    let emp_ok = insert_employee(
        &state.pool,
        "Live Success",
        "Engineer · Platform",
        "+919900000301",
        1,
        None,
        "00:00",
        "23:59",
    )
    .await;
    let emp_err = insert_employee(
        &state.pool,
        "Live Failure",
        "Engineer · Platform",
        "+919900000302",
        1,
        None,
        "00:00",
        "23:59",
    )
    .await;

    let (status, res) = authed_post(
        &app,
        "/api/calls/batch/initiate",
        &session,
        &csrf,
        json!({ "employee_ids": [emp_ok, emp_err] }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(res["is_simulated"], false);
    assert_eq!(res["mode"], "live");

    let initiated = res["initiated"].as_array().unwrap();
    assert_eq!(initiated.len(), 1);
    assert_eq!(initiated[0]["employee_id"], emp_ok);
    assert_eq!(initiated[0]["source"], "live");
    assert_eq!(initiated[0]["is_simulated"], false);

    let failed = res["failed"].as_array().unwrap();
    assert_eq!(failed.len(), 1);
    assert_eq!(failed[0]["employee_id"], emp_err);
    assert!(failed[0]["error"]
        .as_str()
        .unwrap()
        .contains("upstream voice carrier timeout"));
}
