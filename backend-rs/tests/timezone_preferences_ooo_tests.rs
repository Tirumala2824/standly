use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use chrono::DateTime;
use http_body_util::BodyExt;
use serde_json::{json, Value};
use standly_api::build_app;
use standly_api::config::{Config, RunMode};
use tempfile::TempDir;
use tower::ServiceExt;

fn test_config(dir: &TempDir, mode: RunMode, demo_now_rfc3339: Option<&str>) -> Config {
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
        demo_now: demo_now_rfc3339.map(|s| DateTime::parse_from_rfc3339(s).unwrap()),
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
    (
        session.expect("standly_session cookie"),
        csrf.expect("standly_csrf cookie"),
    )
}

async fn authed_request(
    app: &axum::Router,
    method: Method,
    uri: &str,
    session: &str,
    csrf: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder()
        .method(method)
        .uri(uri)
        .header(
            header::COOKIE,
            format!("standly_session={session}; standly_csrf={csrf}"),
        )
        .header("x-csrf-token", csrf);
    let req = if let Some(b) = body {
        builder = builder.header(header::CONTENT_TYPE, "application/json");
        builder.body(Body::from(b.to_string())).unwrap()
    } else {
        builder.body(Body::empty()).unwrap()
    };
    let res = app.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let json = body_json(res).await;
    (status, json)
}

#[tokio::test]
async fn test_local_day_rollover_for_america_new_york_and_reversible_skip() {
    let dir = TempDir::new().unwrap();
    // 2026-12-27T01:00:00Z = 2026-12-26 20:00 America/New_York (EST) and 2026-12-27 06:30 Asia/Kolkata (IST)
    let (app, state) = build_app(test_config(
        &dir,
        RunMode::Demo,
        Some("2026-12-27T01:00:00Z"),
    ))
    .await
    .unwrap();

    let (cto_sess, cto_csrf) = login_as(&app, "cto@technova.example", "exec-cto").await;
    let (rahul_sess, rahul_csrf) = login_as(&app, "rahul.sharma@technova.example", "lead-be").await;

    // 1. Update Rahul's preferences to America/New_York, window 08:00-22:00, language es
    let (status, pref_body) = authed_request(
        &app,
        Method::PATCH,
        "/api/me/preferences",
        &rahul_sess,
        &rahul_csrf,
        Some(json!({
            "calling_window_start": "08:00",
            "calling_window_end": "22:00",
            "timezone": "America/New_York",
            "language": "es"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "preferences update: {pref_body}");
    assert_eq!(pref_body["timezone"], "America/New_York");
    assert_eq!(pref_body["language"], "es");
    assert_eq!(pref_body["calling_window_start"], "08:00");
    assert_eq!(pref_body["calling_window_end"], "22:00");
    let rahul_id = pref_body["id"].as_i64().unwrap();

    // Verify audit_log recorded preferences_updated
    let pref_audit_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM audit_log WHERE action = 'preferences_updated'")
            .fetch_one(&state.pool)
            .await
            .unwrap();
    assert_eq!(pref_audit_count, 1);

    // 2. Skip today via /api/me/skip-today -> must record 2026-12-26 (New York), NOT 2026-12-27 (IST)
    let (status, skip_body) = authed_request(
        &app,
        Method::POST,
        "/api/me/skip-today",
        &rahul_sess,
        &rahul_csrf,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "skip-today: {skip_body}");
    assert_eq!(skip_body["skip_date"], "2026-12-26");

    // GET /api/me reflects skipping_today = true
    let (status, me_body) =
        authed_request(&app, Method::GET, "/api/me", &rahul_sess, &rahul_csrf, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(me_body["employee"]["skipping_today"], true);
    assert_eq!(me_body["employee"]["skip_date"], "2026-12-26");

    // Manual call initiation blocked with 409
    let (status, call_err) = authed_request(
        &app,
        Method::POST,
        "/api/calls/initiate",
        &cto_sess,
        &cto_csrf,
        Some(json!({ "employee_id": rahul_id })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "expected 409: {call_err}");

    // 3. Undo skip via DELETE /api/me/skip-today -> restores eligibility immediately
    let (status, unskip_body) = authed_request(
        &app,
        Method::DELETE,
        "/api/me/skip-today",
        &rahul_sess,
        &rahul_csrf,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "unskip: {unskip_body}");
    assert_eq!(unskip_body["skipping_today"], false);
    assert!(unskip_body["skip_date"].is_null());

    let unskip_audit_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM audit_log WHERE action = 'skip_today_undone'")
            .fetch_one(&state.pool)
            .await
            .unwrap();
    assert_eq!(unskip_audit_count, 1);

    // Manual call initiation now succeeds and records New York call_date = 2026-12-26
    let (status, call_ok) = authed_request(
        &app,
        Method::POST,
        "/api/calls/initiate",
        &cto_sess,
        &cto_csrf,
        Some(json!({ "employee_id": rahul_id })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "call initiate: {call_ok}");
    let call_id = call_ok["call_id"].as_i64().unwrap();
    let call_date: String = sqlx::query_scalar("SELECT call_date FROM calls WHERE id = ?")
        .bind(call_id)
        .fetch_one(&state.pool)
        .await
        .unwrap();
    assert_eq!(call_date, "2026-12-26");

    // 4. Text check-in via POST /api/me/check-in records update_date = 2026-12-26
    let (status, checkin_body) = authed_request(
        &app,
        Method::POST,
        "/api/me/check-in",
        &rahul_sess,
        &rahul_csrf,
        Some(json!({
            "yesterday_update": "Finished timezone migration",
            "today_plan": "Deploy distributed standup rollout",
            "blockers": []
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "check-in: {checkin_body}");
    assert_eq!(checkin_body["update_date"], "2026-12-26");

    // 5. Lead skip via POST /api/employees/:id/skip-today records 2026-12-26
    let (status, emp_skip) = authed_request(
        &app,
        Method::POST,
        &format!("/api/employees/{rahul_id}/skip-today"),
        &cto_sess,
        &cto_csrf,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "emp skip: {emp_skip}");
    assert_eq!(emp_skip["skip_date"], "2026-12-26");
    assert_eq!(emp_skip["skipping_today"], true);
}

#[tokio::test]
async fn test_iana_timezone_validation_on_employees_and_preferences() {
    let dir = TempDir::new().unwrap();
    let (app, _state) = build_app(test_config(&dir, RunMode::Demo, None))
        .await
        .unwrap();

    let (cto_sess, cto_csrf) = login_as(&app, "cto@technova.example", "exec-cto").await;
    let (rahul_sess, rahul_csrf) = login_as(&app, "rahul.sharma@technova.example", "lead-be").await;

    // Invalid timezone on POST /api/employees -> 422
    let (status, err_body) = authed_request(
        &app,
        Method::POST,
        "/api/employees",
        &cto_sess,
        &cto_csrf,
        Some(json!({
            "name": "Alice London",
            "phone": "+447700900123",
            "role": "Backend Engineer",
            "consent": true,
            "calling_window_start": "09:00",
            "calling_window_end": "17:00",
            "timezone": "Mars/Olympus",
            "language": "en"
        })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "expected 422: {err_body}"
    );

    // Valid timezone and language on POST /api/employees -> 201
    let (status, created) = authed_request(
        &app,
        Method::POST,
        "/api/employees",
        &cto_sess,
        &cto_csrf,
        Some(json!({
            "name": "Alice London",
            "phone": "+447700900123",
            "role": "Backend Engineer",
            "consent": true,
            "calling_window_start": "09:00",
            "calling_window_end": "17:00",
            "timezone": "Europe/London",
            "language": "fr"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "create employee: {created}");
    assert_eq!(created["timezone"], "Europe/London");
    assert_eq!(created["language"], "fr");
    let alice_id = created["id"].as_i64().unwrap();

    // Invalid timezone on PATCH /api/employees/:id -> 422
    let (status, patch_err) = authed_request(
        &app,
        Method::PATCH,
        &format!("/api/employees/{alice_id}"),
        &cto_sess,
        &cto_csrf,
        Some(json!({ "timezone": "Not/A_Timezone" })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "expected 422 on patch: {patch_err}"
    );

    // Invalid timezone on PATCH /api/me/preferences -> 422
    let (status, pref_err) = authed_request(
        &app,
        Method::PATCH,
        "/api/me/preferences",
        &rahul_sess,
        &rahul_csrf,
        Some(json!({ "timezone": "Fake/Zone" })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "expected 422 on me preferences: {pref_err}"
    );
}

#[tokio::test]
async fn test_ooo_range_blocks_calls_marks_report_skipped_and_clears_cleanly() {
    let dir = TempDir::new().unwrap();
    // 2026-12-29T06:00:00Z = 2026-12-29 11:30 Asia/Kolkata (inside default 10:00-18:00 window)
    let (app, state) = build_app(test_config(
        &dir,
        RunMode::Demo,
        Some("2026-12-29T06:00:00Z"),
    ))
    .await
    .unwrap();

    let (cto_sess, cto_csrf) = login_as(&app, "cto@technova.example", "exec-cto").await;
    let (rahul_sess, rahul_csrf) = login_as(&app, "rahul.sharma@technova.example", "lead-be").await;

    let (_, me_before) =
        authed_request(&app, Method::GET, "/api/me", &rahul_sess, &rahul_csrf, None).await;
    let rahul_id = me_before["employee"]["id"].as_i64().unwrap();

    // End date before start date -> 422
    let (status, bad_range) = authed_request(
        &app,
        Method::PUT,
        "/api/me/ooo",
        &rahul_sess,
        &rahul_csrf,
        Some(json!({
            "ooo_start_date": "2027-01-02",
            "ooo_end_date": "2026-12-28"
        })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "expected 422 for reversed range: {bad_range}"
    );

    // Malformed date -> 422
    let (status, bad_date) = authed_request(
        &app,
        Method::PUT,
        "/api/me/ooo",
        &rahul_sess,
        &rahul_csrf,
        Some(json!({
            "ooo_start_date": "2026-13-45",
            "ooo_end_date": "2027-01-02"
        })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "expected 422 for malformed date: {bad_date}"
    );

    // Valid inclusive range 2026-12-28..2027-01-02 -> 200 and out_of_office_today = true
    let (status, ooo_set) = authed_request(
        &app,
        Method::PUT,
        "/api/me/ooo",
        &rahul_sess,
        &rahul_csrf,
        Some(json!({
            "ooo_start_date": "2026-12-28",
            "ooo_end_date": "2027-01-02"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "set ooo: {ooo_set}");
    assert_eq!(ooo_set["ooo_start_date"], "2026-12-28");
    assert_eq!(ooo_set["ooo_end_date"], "2027-01-02");
    assert_eq!(ooo_set["out_of_office_today"], true);

    // Manual call initiation blocked with 409
    let (status, call_err) = authed_request(
        &app,
        Method::POST,
        "/api/calls/initiate",
        &cto_sess,
        &cto_csrf,
        Some(json!({ "employee_id": rahul_id })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "expected 409 OOO: {call_err}");
    assert!(
        call_err["detail"]
            .as_str()
            .unwrap_or("")
            .contains("out of office"),
        "expected out of office message: {call_err}"
    );

    // Daily report on 2026-12-29 marks Rahul as skipped
    let (status, report_in_ooo) = authed_request(
        &app,
        Method::GET,
        "/api/reports/daily?date=2026-12-29",
        &cto_sess,
        &cto_csrf,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let skipped_ids: Vec<i64> = report_in_ooo["skipped"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|e| e["employee_id"].as_i64())
        .collect();
    assert!(
        skipped_ids.contains(&rahul_id),
        "expected Rahul in skipped during OOO range: {report_in_ooo}"
    );

    // Daily report on 2027-01-03 (day after end date) does NOT mark Rahul as skipped
    let (status, report_after_ooo) = authed_request(
        &app,
        Method::GET,
        "/api/reports/daily?date=2027-01-03",
        &cto_sess,
        &cto_csrf,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let skipped_after_ids: Vec<i64> = report_after_ooo["skipped"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|e| e["employee_id"].as_i64())
        .collect();
    assert!(
        !skipped_after_ids.contains(&rahul_id),
        "expected Rahul NOT in skipped after OOO range"
    );

    // Clear OOO via DELETE /api/me/ooo -> restores eligibility immediately
    let (status, ooo_cleared) = authed_request(
        &app,
        Method::DELETE,
        "/api/me/ooo",
        &rahul_sess,
        &rahul_csrf,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "clear ooo: {ooo_cleared}");
    assert!(ooo_cleared["ooo_start_date"].is_null());
    assert!(ooo_cleared["ooo_end_date"].is_null());
    assert_eq!(ooo_cleared["out_of_office_today"], false);

    // Audit log recorded both ooo_set and ooo_cleared
    let ooo_audit_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM audit_log WHERE action IN ('ooo_set', 'ooo_cleared')",
    )
    .fetch_one(&state.pool)
    .await
    .unwrap();
    assert_eq!(ooo_audit_count, 2);

    // Manual call initiation succeeds immediately
    let (status, call_ok) = authed_request(
        &app,
        Method::POST,
        "/api/calls/initiate",
        &cto_sess,
        &cto_csrf,
        Some(json!({ "employee_id": rahul_id })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::CREATED,
        "expected 201 after clearing OOO: {call_ok}"
    );
}
