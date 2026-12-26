use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{header, Method, Request, StatusCode};
use axum::routing::post;
use axum::{Json, Router};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use standly_api::build_app;
use standly_api::config::{Config, RunMode};
use standly_api::state::AppState;
use std::io::Write;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tempfile::TempDir;
use tower::ServiceExt;

/// Global serialized test lock because `sqlx::query` log capture uses a process-global subscriber.
static SQL_CAPTURE_LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();
static SQL_LOGS: OnceLock<Mutex<Vec<String>>> = OnceLock::new();

fn sql_logs() -> &'static Mutex<Vec<String>> {
    SQL_LOGS.get_or_init(|| Mutex::new(Vec::new()))
}

struct CaptureWriter;

impl Write for CaptureWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let s = String::from_utf8_lossy(buf).to_string();
        if let Ok(mut logs) = sql_logs().lock() {
            logs.push(s);
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn init_sql_capture() {
    static INIT: OnceLock<()> = OnceLock::new();
    INIT.get_or_init(|| {
        let _ = tracing_subscriber::fmt()
            .with_max_level(tracing::Level::DEBUG)
            .with_ansi(false)
            .with_writer(|| CaptureWriter)
            .try_init();
    });
}

fn clear_sql_logs() {
    if let Ok(mut logs) = sql_logs().lock() {
        logs.clear();
    }
}

fn count_sql_matches(needle: &str) -> usize {
    let logs = sql_logs().lock().unwrap();
    logs.iter()
        .filter(|line| line.contains("sqlx::query") && line.contains(needle))
        .count()
}

struct MockAiState {
    delay: Duration,
    in_flight_insights: AtomicUsize,
    max_in_flight_insights: AtomicUsize,
    fail_dependency: AtomicBool,
    fail_blocker: AtomicBool,
    recorded_inputs: Mutex<Vec<(String, Value)>>,
}

impl MockAiState {
    fn new(delay: Duration) -> Arc<Self> {
        Arc::new(Self {
            delay,
            in_flight_insights: AtomicUsize::new(0),
            max_in_flight_insights: AtomicUsize::new(0),
            fail_dependency: AtomicBool::new(false),
            fail_blocker: AtomicBool::new(false),
            recorded_inputs: Mutex::new(Vec::new()),
        })
    }

    fn reset_counters(&self) {
        self.in_flight_insights.store(0, Ordering::SeqCst);
        self.max_in_flight_insights.store(0, Ordering::SeqCst);
        self.recorded_inputs.lock().unwrap().clear();
    }
}

async fn mock_execute_skill(
    State(st): State<Arc<MockAiState>>,
    Path(skill_id): Path<String>,
    Json(body): Json<Value>,
) -> (StatusCode, Json<Value>) {
    st.recorded_inputs
        .lock()
        .unwrap()
        .push((skill_id.clone(), body.clone()));

    let is_insight_skill = matches!(
        skill_id.as_str(),
        "dependency-detection" | "blocker-clustering"
    );
    if is_insight_skill {
        let cur = st.in_flight_insights.fetch_add(1, Ordering::SeqCst) + 1;
        st.max_in_flight_insights.fetch_max(cur, Ordering::SeqCst);
    }

    tokio::time::sleep(st.delay).await;

    if is_insight_skill {
        st.in_flight_insights.fetch_sub(1, Ordering::SeqCst);
    }

    match skill_id.as_str() {
        "dependency-detection" => {
            if st.fail_dependency.load(Ordering::SeqCst) {
                return (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(json!({ "detail": "simulated dependency-detection failure" })),
                );
            }
            (
                StatusCode::OK,
                Json(json!({
                    "skill_id": "dependency-detection",
                    "version": "1.0.0",
                    "ok": true,
                    "duration_ms": st.delay.as_secs_f64() * 1000.0,
                    "output": {
                        "insights": [
                            {
                                "kind": "circular_dependency",
                                "status": "confirmed",
                                "severity": "high",
                                "title": "Circular dependency between Rahul Sharma and Kiran Patel",
                                "body": "Rahul and Kiran are waiting on each other for the payments API schema.",
                                "employees": ["Rahul Sharma", "Kiran Patel"],
                                "employee_ids": [1, 2],
                                "evidence": [
                                    {
                                        "update_id": 1,
                                        "employee": "Rahul Sharma",
                                        "update_date": "2026-12-18",
                                        "quote": "Waiting on Kiran for payments API schema"
                                    }
                                ],
                                "recommended_action": "Hold a 15-minute sync.",
                                "subject_key": "circ:1:2"
                            },
                            {
                                "kind": "one_way_dependency",
                                "status": "uncertain",
                                "severity": "low",
                                "title": "Frontend waiting on design tokens",
                                "body": "Divya Rao mentioned waiting on Sneha Iyer.",
                                "employees": ["Divya Rao", "Sneha Iyer"],
                                "employee_ids": [3, 4],
                                "evidence": [
                                    {
                                        "update_id": 3,
                                        "employee": "Divya Rao",
                                        "update_date": "2026-12-18",
                                        "quote": "Waiting on Sneha for tokens"
                                    }
                                ],
                                "recommended_action": "Confirm handoff.",
                                "subject_key": "oneway:3:4"
                            }
                        ]
                    }
                })),
            )
        }
        "blocker-clustering" => {
            if st.fail_blocker.load(Ordering::SeqCst) {
                return (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(json!({ "detail": "simulated blocker-clustering failure" })),
                );
            }
            (
                StatusCode::OK,
                Json(json!({
                    "skill_id": "blocker-clustering",
                    "version": "1.0.0",
                    "ok": true,
                    "duration_ms": st.delay.as_secs_f64() * 1000.0,
                    "output": {
                        "clusters": [
                            {
                                "unresolved": true,
                                "employee": "Rahul Sharma",
                                "employee_id": 1,
                                "first_update_id": 1,
                                "blocker": "staging Redis credentials",
                                "days_reported": 3,
                                "first_seen": "2026-12-16",
                                "last_seen": "2026-12-18",
                                "severity": "medium",
                                "quotes": [
                                    {
                                        "update_id": 1,
                                        "quote": "Still blocked on staging Redis credentials"
                                    }
                                ]
                            }
                        ]
                    }
                })),
            )
        }
        "daily-brief-synthesis" => (
            StatusCode::OK,
            Json(json!({
                "skill_id": "daily-brief-synthesis",
                "version": "1.0.0",
                "ok": true,
                "duration_ms": st.delay.as_secs_f64() * 1000.0,
                "output": {
                    "markdown": "# Standly daily brief · 2026-12-18\n\nAll scoped insights included.\n"
                }
            })),
        ),
        "ask-standly" => {
            let question = body["input"]["question"]
                .as_str()
                .unwrap_or("status")
                .to_string();
            let date = body["input"]["date"]
                .as_str()
                .unwrap_or("2026-12-18")
                .to_string();
            let commit_count = body["input"]["commitments"]
                .as_array()
                .map(|a| a.len())
                .unwrap_or(0);
            let insight_count = body["input"]["insights"]
                .as_array()
                .map(|a| a.len())
                .unwrap_or(0);
            let update_count = body["input"]["updates"]
                .as_array()
                .map(|a| a.len())
                .unwrap_or(0);
            (
                StatusCode::OK,
                Json(json!({
                    "skill_id": "ask-standly",
                    "version": "1.0.0",
                    "ok": true,
                    "duration_ms": st.delay.as_secs_f64() * 1000.0,
                    "output": {
                        "question": question,
                        "lead": format!("commits={commit_count},insights={insight_count},updates={update_count}"),
                        "spoken": "Team status summary ready.",
                        "items": [],
                        "sources": [],
                        "matchedInsightId": null,
                        "grounded": true,
                        "intent": "status",
                        "handledBy": "mock-ai",
                        "date": date
                    }
                })),
            )
        }
        _ => (
            StatusCode::NOT_FOUND,
            Json(json!({ "detail": format!("unknown skill {skill_id}") })),
        ),
    }
}

async fn start_mock_ai_server(delay: Duration) -> (String, Arc<MockAiState>) {
    let state = MockAiState::new(delay);
    let app = Router::new()
        .route(
            "/internal/skills/:skill_id/execute",
            post(mock_execute_skill),
        )
        .with_state(state.clone());

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    (format!("http://{addr}"), state)
}

fn test_config(dir: &TempDir, ai_service_url: String) -> Config {
    Config {
        mode: RunMode::Local,
        bind_addr: "127.0.0.1:0".into(),
        db_path: dir.path().join("test.db"),
        seeds_dir: std::path::PathBuf::from("../seeds"),
        ai_service_url,
        internal_token: "test-int".into(),
        session_secret: "a".repeat(64),
        connector_encryption_key: "c".repeat(64),
        bolna_webhook_secret: Some("wh-check".into()),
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

async fn login_as(app: &Router, email: &str, passcode: &str) -> String {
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
                return tok.to_string();
            }
        }
    }
    panic!("missing standly_session cookie");
}

async fn seed_team_data(state: &AppState) -> (i64, i64, i64) {
    let be_lead: i64 = sqlx::query(
        "INSERT INTO employees (team_id, name, phone, consent, role)
         VALUES (1, 'Rahul Sharma', '+91-91000-0001', 1, 'Tech Lead · Backend Development')",
    )
    .execute(&state.pool)
    .await
    .unwrap()
    .last_insert_rowid();

    let be_dev: i64 = sqlx::query(
        "INSERT INTO employees (team_id, name, phone, consent, role)
         VALUES (1, 'Kiran Patel', '+91-91000-0002', 1, 'Backend Engineer · Backend Development')",
    )
    .execute(&state.pool)
    .await
    .unwrap()
    .last_insert_rowid();

    let fe_dev: i64 = sqlx::query(
        "INSERT INTO employees (team_id, name, phone, consent, role)
         VALUES (1, 'Divya Rao', '+91-91000-0003', 1, 'Frontend Developer · Frontend Development')",
    )
    .execute(&state.pool)
    .await
    .unwrap()
    .last_insert_rowid();

    let u1: i64 = sqlx::query(
        "INSERT INTO updates (employee_id, update_date, yesterday_update, today_plan, blockers, dependencies)
         VALUES (?, '2026-12-18', 'Worked on schema', 'Finish payments API', '[\"staging Redis credentials\"]', '[\"Kiran Patel\"]')",
    )
    .bind(be_lead)
    .execute(&state.pool)
    .await
    .unwrap()
    .last_insert_rowid();

    sqlx::query(
        "INSERT INTO updates (employee_id, update_date, yesterday_update, today_plan, blockers, dependencies)
         VALUES (?, '2026-12-18', 'API handler', 'Wire tests', '[]', '[\"Rahul Sharma\"]')",
    )
    .bind(be_dev)
    .execute(&state.pool)
    .await
    .unwrap();

    sqlx::query(
        "INSERT INTO updates (employee_id, update_date, yesterday_update, today_plan, blockers, dependencies)
         VALUES (?, '2026-12-18', 'UI work', 'Design tokens', '[]', '[\"Sneha Iyer\"]')",
    )
    .bind(fe_dev)
    .execute(&state.pool)
    .await
    .unwrap();

    // Delayed commitment for Backend lead (expected 2026-12-15 < as_of 2026-12-18)
    sqlx::query(
        "INSERT INTO commitments (employee_id, description, expected_date, status, reported_done, verified, source_update_id)
         VALUES (?, 'Ship payments webhook', '2026-12-15', 'open', 0, 0, ?)",
    )
    .bind(be_lead)
    .bind(u1)
    .execute(&state.pool)
    .await
    .unwrap();

    (be_lead, be_dev, fe_dev)
}

#[tokio::test]
async fn test_insights_concurrent_ai_execution_rbac_and_fallbacks() {
    init_sql_capture();
    let _guard = SQL_CAPTURE_LOCK
        .get_or_init(|| tokio::sync::Mutex::new(()))
        .lock()
        .await;

    let delay = Duration::from_millis(250);
    let (mock_url, mock_state) = start_mock_ai_server(delay).await;
    let dir = TempDir::new().unwrap();
    let (app, state) = build_app(test_config(&dir, mock_url)).await.unwrap();
    seed_team_data(&state).await;

    let lead_token = login_as(&app, "rahul.sharma@technova.example", "lead-be").await;

    // 1. GET /api/insights overlaps dependency-detection and blocker-clustering
    mock_state.reset_counters();
    let start = Instant::now();
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/insights?as_of=2026-12-18")
                .header(header::AUTHORIZATION, format!("Bearer {lead_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let elapsed = start.elapsed();

    assert_eq!(res.status(), StatusCode::OK);
    assert!(
        mock_state.max_in_flight_insights.load(Ordering::SeqCst) >= 2,
        "dependency-detection and blocker-clustering must run concurrently"
    );
    assert!(
        elapsed < Duration::from_millis(450),
        "expected concurrent insights (~250ms) instead of sequential (>=500ms); elapsed={elapsed:?}"
    );

    let insights = body_json(res).await;
    let arr = insights.as_array().expect("insights array");
    // Backend lead sees circular_dependency (Rahul+Kiran), delayed_commitment (Rahul), recurring_blocker (Rahul),
    // and must NOT see Divya/Sneha's out-of-scope one_way_dependency.
    assert_eq!(arr.len(), 3, "RBAC should filter out frontend-only insight");
    assert_eq!(arr[0]["kind"], "circular_dependency");
    assert_eq!(arr[1]["kind"], "delayed_commitment");
    assert_eq!(arr[2]["kind"], "recurring_blocker");

    let first_id = arr[0]["id"].as_str().unwrap().to_string();

    // 2. GET /api/insights/:insight_id runs AI skills concurrently and enforces RBAC
    mock_state.reset_counters();
    let detail_start = Instant::now();
    let detail_res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/insights/{first_id}?as_of=2026-12-18"))
                .header(header::AUTHORIZATION, format!("Bearer {lead_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let detail_elapsed = detail_start.elapsed();
    assert_eq!(detail_res.status(), StatusCode::OK);
    assert!(mock_state.max_in_flight_insights.load(Ordering::SeqCst) >= 2);
    assert!(detail_elapsed < Duration::from_millis(450));
    let detail_body = body_json(detail_res).await;
    assert_eq!(detail_body["id"], first_id);

    // 3. POST /api/insights/:insight_id/review runs AI skills concurrently and returns 201
    mock_state.reset_counters();
    let review_start = Instant::now();
    let review_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri(format!("/api/insights/{first_id}/review"))
                .header(header::AUTHORIZATION, format!("Bearer {lead_token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "as_of": "2026-12-18",
                        "decision": "accepted",
                        "note": "Will sync today"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    let review_elapsed = review_start.elapsed();
    assert_eq!(review_res.status(), StatusCode::CREATED);
    assert!(mock_state.max_in_flight_insights.load(Ordering::SeqCst) >= 2);
    assert!(review_elapsed < Duration::from_millis(450));

    // 4. Partial AI failure: dependency-detection fails, blocker-clustering & delayed commitments still return
    mock_state.fail_dependency.store(true, Ordering::SeqCst);
    let partial_res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/insights?as_of=2026-12-18")
                .header(header::AUTHORIZATION, format!("Bearer {lead_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(partial_res.status(), StatusCode::OK);
    let partial_body = body_json(partial_res).await;
    let partial_kinds: Vec<&str> = partial_body
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["kind"].as_str().unwrap())
        .collect();
    assert_eq!(
        partial_kinds,
        vec!["delayed_commitment", "recurring_blocker"]
    );

    // 5. Total AI failure: both AI skills fail, delayed commitments still return
    mock_state.fail_blocker.store(true, Ordering::SeqCst);
    let fallback_res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/insights?as_of=2026-12-18")
                .header(header::AUTHORIZATION, format!("Bearer {lead_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(fallback_res.status(), StatusCode::OK);
    let fallback_body = body_json(fallback_res).await;
    let fallback_kinds: Vec<&str> = fallback_body
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["kind"].as_str().unwrap())
        .collect();
    assert_eq!(fallback_kinds, vec!["delayed_commitment"]);
}

#[tokio::test]
async fn test_daily_report_and_markdown_single_load_and_concurrent_ai() {
    init_sql_capture();
    let _guard = SQL_CAPTURE_LOCK
        .get_or_init(|| tokio::sync::Mutex::new(()))
        .lock()
        .await;

    let delay = Duration::from_millis(250);
    let (mock_url, mock_state) = start_mock_ai_server(delay).await;
    let dir = TempDir::new().unwrap();
    let (app, state) = build_app(test_config(&dir, mock_url)).await.unwrap();
    seed_team_data(&state).await;

    let lead_token = login_as(&app, "rahul.sharma@technova.example", "lead-be").await;

    // 1. GET /api/reports/daily: single updates query, single commitments query, concurrent AI calls
    mock_state.reset_counters();
    clear_sql_logs();
    let start = Instant::now();
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/reports/daily?date=2026-12-18")
                .header(header::AUTHORIZATION, format!("Bearer {lead_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let elapsed = start.elapsed();

    assert_eq!(res.status(), StatusCode::OK);
    assert!(
        mock_state.max_in_flight_insights.load(Ordering::SeqCst) >= 2,
        "daily report must run insight AI skills concurrently"
    );
    assert!(
        elapsed < Duration::from_millis(450),
        "expected concurrent daily report (~250ms); elapsed={elapsed:?}"
    );
    assert_eq!(
        count_sql_matches("FROM updates"),
        1,
        "GET /api/reports/daily must query updates exactly once"
    );
    assert_eq!(
        count_sql_matches("FROM commitments"),
        1,
        "GET /api/reports/daily must query commitments exactly once"
    );

    // Verify all 3 employee updates (including out-of-scope Frontend dev) were sent to dependency-detection
    {
        let inputs = mock_state.recorded_inputs.lock().unwrap();
        let dep_call = inputs
            .iter()
            .find(|(skill, _)| skill == "dependency-detection")
            .expect("dependency-detection call recorded");
        let sent_updates = dep_call.1["input"]["updates"].as_array().unwrap();
        assert_eq!(
            sent_updates.len(),
            3,
            "all employee updates must be sent to AI before RBAC filtering"
        );
    }

    let report = body_json(res).await;
    assert_eq!(report["date"], "2026-12-18");
    assert_eq!(report["summary"]["insight_count"], 3);
    assert_eq!(report["summary"]["commitments_incomplete"], 1);
    assert_eq!(report["summary"]["updates_today"], 2);
    assert_eq!(report["insights"].as_array().unwrap().len(), 3);

    // 2. GET /api/reports/daily.md: single updates query, single commitments query, concurrent AI calls
    mock_state.reset_counters();
    clear_sql_logs();
    let md_start = Instant::now();
    let md_res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/reports/daily.md?date=2026-12-18")
                .header(header::AUTHORIZATION, format!("Bearer {lead_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let md_elapsed = md_start.elapsed();

    assert_eq!(md_res.status(), StatusCode::OK);
    assert!(mock_state.max_in_flight_insights.load(Ordering::SeqCst) >= 2);
    // 1 concurrent insight round-trip (250ms) + 1 daily-brief-synthesis (250ms) = ~500ms (< 700ms vs sequential >= 750ms)
    assert!(
        md_elapsed < Duration::from_millis(700),
        "expected overlapped daily.md (~500ms) instead of 3 sequential calls (>=750ms); elapsed={md_elapsed:?}"
    );
    assert_eq!(
        count_sql_matches("FROM updates"),
        1,
        "GET /api/reports/daily.md must query updates exactly once"
    );
    assert_eq!(
        count_sql_matches("FROM commitments"),
        1,
        "GET /api/reports/daily.md must query commitments exactly once"
    );
}

#[tokio::test]
async fn test_voice_query_reuses_commitments_and_runs_insight_ai_concurrently() {
    init_sql_capture();
    let _guard = SQL_CAPTURE_LOCK
        .get_or_init(|| tokio::sync::Mutex::new(()))
        .lock()
        .await;

    let delay = Duration::from_millis(250);
    let (mock_url, mock_state) = start_mock_ai_server(delay).await;
    let dir = TempDir::new().unwrap();
    let (app, state) = build_app(test_config(&dir, mock_url)).await.unwrap();
    seed_team_data(&state).await;

    let lead_token = login_as(&app, "rahul.sharma@technova.example", "lead-be").await;

    mock_state.reset_counters();
    clear_sql_logs();
    let start = Instant::now();
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/voice/query")
                .header(header::AUTHORIZATION, format!("Bearer {lead_token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "question": "Who is blocked today?",
                        "date": "2026-12-18"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    let elapsed = start.elapsed();

    assert_eq!(res.status(), StatusCode::OK);
    assert!(
        mock_state.max_in_flight_insights.load(Ordering::SeqCst) >= 2,
        "voice_query must run dependency-detection and blocker-clustering concurrently"
    );
    // 1 concurrent insight round-trip (250ms) + 1 ask-standly (250ms) = ~500ms (< 700ms vs sequential >= 750ms)
    assert!(
        elapsed < Duration::from_millis(700),
        "expected concurrent voice_query (~500ms) instead of 3 sequential calls (>=750ms); elapsed={elapsed:?}"
    );
    assert_eq!(
        count_sql_matches("FROM commitments"),
        1,
        "POST /api/voice/query must query commitments exactly once"
    );

    let reply = body_json(res).await;
    assert_eq!(reply["handledBy"], "mock-ai");
    assert_eq!(reply["lead"], "commits=1,insights=3,updates=2");
}
