use axum::{
    body::Body,
    extract::Path,
    http::{header, HeaderMap, Method, Request, StatusCode},
    routing::{get, post},
    Json, Router,
};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use standly_api::ai_client::INTERNAL_TOKEN_HEADER;
use standly_api::build_app;
use standly_api::config::{Config, RunMode};
use tempfile::TempDir;
use tokio::net::TcpListener;
use tower::ServiceExt;

fn test_config(dir: &TempDir, mode: RunMode, ai_url: String) -> Config {
    Config {
        mode,
        bind_addr: "127.0.0.1:0".into(),
        db_path: dir.path().join("test.db"),
        seeds_dir: std::path::PathBuf::from("../seeds"),
        ai_service_url: ai_url,
        internal_token: "test-int".into(),
        session_secret: "a".repeat(64),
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
    }
}

async fn body_bytes(res: axum::response::Response) -> Vec<u8> {
    res.into_body().collect().await.unwrap().to_bytes().to_vec()
}

async fn body_json(res: axum::response::Response) -> Value {
    let bytes = body_bytes(res).await;
    serde_json::from_slice(&bytes)
        .unwrap_or_else(|_| json!({ "raw": String::from_utf8_lossy(&bytes) }))
}

async fn login_as(app: &Router, email: &str, passcode: &str) -> (String, String) {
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
    (session.expect("session cookie"), csrf.expect("csrf cookie"))
}

fn authed_get(uri: &str, session: &str) -> Request<Body> {
    Request::builder()
        .method(Method::GET)
        .uri(uri)
        .header(header::COOKIE, format!("standly_session={session}"))
        .body(Body::empty())
        .unwrap()
}

fn authed_json(method: Method, uri: &str, session: &str, csrf: &str, body: Value) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .header(
            header::COOKIE,
            format!("standly_session={session}; standly_csrf={csrf}"),
        )
        .header("x-csrf-token", csrf)
        .body(Body::from(body.to_string()))
        .unwrap()
}

async fn spawn_mock_ai_server() -> String {
    let router = Router::new()
        .route("/health", get(|| async { (StatusCode::OK, Json(json!({"status": "ok"}))) }))
        .route(
            "/internal/skills",
            get(|headers: HeaderMap| async move {
                if headers.get(INTERNAL_TOKEN_HEADER).and_then(|v| v.to_str().ok())
                    != Some("test-int")
                {
                    return (StatusCode::UNAUTHORIZED, Json(json!({"detail": "unauthorized"})));
                }
                (
                    StatusCode::OK,
                    Json(json!([
                        {
                            "id": "standup-extraction",
                            "name": "Standup Extraction",
                            "version": "1.0.0",
                            "description": "Extract structured standup fields",
                            "category": "standup",
                            "input_schema": {},
                            "output_schema": {},
                            "config_schema": {},
                            "enabled": true
                        },
                        {
                            "id": "ask-standly",
                            "name": "Ask Standly",
                            "version": "1.0.0",
                            "description": "Answer standup questions",
                            "category": "standup",
                            "input_schema": {},
                            "output_schema": {},
                            "config_schema": {},
                            "enabled": true
                        }
                    ])),
                )
            }),
        )
        .route(
            "/internal/skills/:id",
            get(|Path(id): Path<String>| async move {
                if id == "unknown-skill" {
                    return (
                        StatusCode::NOT_FOUND,
                        Json(json!({"detail": "skill 'unknown-skill' not found"})),
                    );
                }
                (
                    StatusCode::OK,
                    Json(json!({
                        "id": id,
                        "name": "Mock Skill",
                        "version": "1.0.0",
                        "description": "Mock skill description",
                        "category": "standup",
                        "input_schema": {},
                        "output_schema": {},
                        "config_schema": {},
                        "enabled": true
                    })),
                )
            }),
        )
        .route(
            "/internal/skills/:id/execute",
            post(|Path(id): Path<String>, Json(body): Json<Value>| async move {
                match id.as_str() {
                    "dependency-detection" => (
                        StatusCode::OK,
                        Json(json!({
                            "skill_id": "dependency-detection",
                            "version": "1.0.0",
                            "ok": true,
                            "duration_ms": 1.0,
                            "warnings": [],
                            "output": {
                                "insights": [{
                                    "kind": "circular_dependency",
                                    "subject_key": "circ:1:2",
                                    "status": "confirmed",
                                    "severity": "high",
                                    "employees": ["Rahul Sharma", "Priya Nair"],
                                    "employee_ids": [1, 2],
                                    "title": "Circular dependency between Rahul Sharma and Priya Nair",
                                    "body": "Both engineers are waiting on each other.",
                                    "evidence": [{ "update_id": 1, "employee": "Rahul Sharma", "quote": "waiting on Priya" }],
                                    "recommended_action": "Align Rahul and Priya on API contract."
                                }],
                                "graph": {
                                    "as_of": body["input"]["as_of"],
                                    "nodes": [
                                        { "id": 1, "name": "Rahul Sharma", "team": "Backend" },
                                        { "id": 2, "name": "Priya Nair", "team": "Frontend" }
                                    ],
                                    "edges": [
                                        {
                                            "from_id": 1,
                                            "to_id": 2,
                                            "from": "Rahul Sharma",
                                            "to": "Priya Nair",
                                            "subject": "API schema",
                                            "mutual": true,
                                            "evidence": []
                                        }
                                    ],
                                    "promises": []
                                }
                            }
                        })),
                    ),
                    "blocker-clustering" => (
                        StatusCode::OK,
                        Json(json!({
                            "skill_id": "blocker-clustering",
                            "version": "1.0.0",
                            "ok": true,
                            "duration_ms": 1.0,
                            "warnings": [],
                            "output": {
                                "clusters": [{
                                    "unresolved": true,
                                    "employee": "Rahul Sharma",
                                    "employee_id": 1,
                                    "first_update_id": 1,
                                    "blocker": "staging credentials pending",
                                    "days_reported": 3,
                                    "first_seen": "2026-04-12",
                                    "last_seen": "2026-04-15",
                                    "severity": "high",
                                    "quotes": [{ "update_id": 1, "quote": "still waiting on staging credentials" }]
                                }]
                            }
                        })),
                    ),
                    "daily-brief-synthesis" => (
                        StatusCode::OK,
                        Json(json!({
                            "skill_id": "daily-brief-synthesis",
                            "version": "1.0.0",
                            "ok": true,
                            "duration_ms": 1.0,
                            "warnings": [],
                            "output": {
                                "markdown": "# Mock AI Daily Brief\n\n- Circular dependency flagged.\n"
                            }
                        })),
                    ),
                    "ask-standly" => (
                        StatusCode::OK,
                        Json(json!({
                            "skill_id": "ask-standly",
                            "version": "1.0.0",
                            "ok": true,
                            "duration_ms": 1.0,
                            "warnings": [],
                            "output": {
                                "question": body["input"]["question"],
                                "lead": "1 recurring blocker found",
                                "spoken": "Rahul Sharma has a recurring blocker on staging credentials.",
                                "items": ["staging credentials pending"],
                                "sources": [{
                                    "update_id": 1,
                                    "employee": "Rahul Sharma",
                                    "date": "2026-04-15",
                                    "quote": "still waiting on staging credentials"
                                }],
                                "matchedInsightId": null,
                                "handledBy": "ai-service",
                                "intent": "blockers",
                                "date": body["input"]["date"],
                                "grounded": true
                            }
                        })),
                    ),
                    "standup-extraction" => (
                        StatusCode::OK,
                        Json(json!({
                            "skill_id": "standup-extraction",
                            "version": "1.0.0",
                            "ok": true,
                            "duration_ms": 1.0,
                            "warnings": [],
                            "output": { "method": "rules", "update": { "today_plan": "Ship tests" } }
                        })),
                    ),
                    _ => (
                        StatusCode::NOT_FOUND,
                        Json(json!({ "detail": format!("skill '{id}' not found") })),
                    ),
                }
            }),
        )
        .route(
            "/internal/intelligence/extract",
            post(|Json(body): Json<Value>| async move {
                (
                    StatusCode::OK,
                    Json(json!({
                        "method": "mock-ai",
                        "redacted_transcript": body["transcript"].as_str().unwrap_or(""),
                        "update": {
                            "employee_name": body["employee_name"].as_str().unwrap_or("Unknown"),
                            "yesterday_update": "Completed OAuth callback refactor",
                            "previous_commitment_status": "completed",
                            "today_plan": "Wire integration tests",
                            "blockers": ["waiting for QA env"],
                            "dependencies": [],
                            "uncertain_dependencies": []
                        }
                    })),
                )
            }),
        );

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });
    format!("http://{addr}")
}

#[tokio::test]
async fn test_skills_routes_with_mock_ai_and_offline_fallback() {
    let ai_url = spawn_mock_ai_server().await;
    let dir = TempDir::new().unwrap();
    let (app, _state) = build_app(test_config(&dir, RunMode::Demo, ai_url))
        .await
        .unwrap();
    let (session, csrf) = login_as(&app, "cto@technova.example", "exec-cto").await;

    // /api/ready should be 200 when mock AI server is reachable
    let ready = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/ready")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(ready.status(), StatusCode::OK);
    let ready_body = body_json(ready).await;
    assert_eq!(ready_body["checks"]["ai_service"], "ok");

    // List skills
    let res = app
        .clone()
        .oneshot(authed_get("/api/skills", &session))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let list = body_json(res).await;
    assert_eq!(list["skills"].as_array().unwrap().len(), 2);

    // Describe existing and missing skill
    let res = app
        .clone()
        .oneshot(authed_get("/api/skills/ask-standly", &session))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(body_json(res).await["id"], "ask-standly");

    let res = app
        .clone()
        .oneshot(authed_get("/api/skills/unknown-skill", &session))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::NOT_FOUND);

    // Run skill
    let res = app
        .clone()
        .oneshot(authed_json(
            Method::POST,
            "/api/skills/standup-extraction/run",
            &session,
            &csrf,
            json!({ "input": { "transcript": "Shipped tests" } }),
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(body_json(res).await["ok"], true);

    // Offline AI service returns 502 Bad Gateway on /api/skills
    let offline_dir = TempDir::new().unwrap();
    let (offline_app, _) = build_app(test_config(
        &offline_dir,
        RunMode::Demo,
        "http://127.0.0.1:1".into(),
    ))
    .await
    .unwrap();
    let (off_sess, _) = login_as(&offline_app, "cto@technova.example", "exec-cto").await;
    let res = offline_app
        .clone()
        .oneshot(authed_get("/api/skills", &off_sess))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::BAD_GATEWAY);
}

#[tokio::test]
async fn test_data_routes_success_with_mock_ai_and_degraded_fallback() {
    let ai_url = spawn_mock_ai_server().await;
    let dir = TempDir::new().unwrap();
    let (app, _state) = build_app(test_config(&dir, RunMode::Demo, ai_url))
        .await
        .unwrap();
    let (session, csrf) = login_as(&app, "cto@technova.example", "exec-cto").await;

    // Updates & corrections
    let res = app
        .clone()
        .oneshot(authed_get("/api/updates", &session))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let updates = body_json(res).await;
    let first_update_id = updates.as_array().unwrap()[0]["id"].as_i64().unwrap();

    let res = app
        .clone()
        .oneshot(authed_json(
            Method::PATCH,
            &format!("/api/updates/{first_update_id}"),
            &session,
            &csrf,
            json!({ "today_plan": "Updated plan from test" }),
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    let res = app
        .clone()
        .oneshot(authed_get(
            &format!("/api/updates/{first_update_id}/corrections"),
            &session,
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert!(!body_json(res).await.as_array().unwrap().is_empty());

    // Commitments + events + status + verify
    let res = app
        .clone()
        .oneshot(authed_get("/api/commitments", &session))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let commits = body_json(res).await;
    if let Some(first_c) = commits.as_array().and_then(|a| a.first()) {
        let cid = first_c["id"].as_i64().unwrap();
        let ev = app
            .clone()
            .oneshot(authed_get(
                &format!("/api/commitments/{cid}/events"),
                &session,
            ))
            .await
            .unwrap();
        assert_eq!(ev.status(), StatusCode::OK);

        let st = app
            .clone()
            .oneshot(authed_json(
                Method::POST,
                &format!("/api/commitments/{cid}/status"),
                &session,
                &csrf,
                json!({ "status": "reported_done", "note": "integration test" }),
            ))
            .await
            .unwrap();
        assert_eq!(st.status(), StatusCode::OK);

        let ver = app
            .clone()
            .oneshot(authed_json(
                Method::POST,
                &format!("/api/commitments/{cid}/verify"),
                &session,
                &csrf,
                json!({}),
            ))
            .await
            .unwrap();
        assert_eq!(ver.status(), StatusCode::OK);
        assert_eq!(body_json(ver).await["verified"], true);
    }

    // Insights (mock AI populates circular_dependency + recurring_blocker)
    let res = app
        .clone()
        .oneshot(authed_get("/api/insights", &session))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let insights = body_json(res).await;
    let ins_arr = insights.as_array().unwrap();
    assert!(ins_arr.iter().any(|i| i["kind"] == "circular_dependency"));
    assert!(ins_arr.iter().any(|i| i["kind"] == "recurring_blocker"));

    // Dependency graph (mock AI returns edges)
    let res = app
        .clone()
        .oneshot(authed_get("/api/dependencies/graph", &session))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let graph = body_json(res).await;
    assert_eq!(graph["edges"].as_array().unwrap().len(), 1);

    // Daily report & daily.md (mock AI returns custom markdown)
    let res = app
        .clone()
        .oneshot(authed_get("/api/reports/daily", &session))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert!(body_json(res).await["summary"].is_object());

    let res = app
        .clone()
        .oneshot(authed_get("/api/reports/daily.md", &session))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let md = String::from_utf8(body_bytes(res).await).unwrap();
    assert!(md.contains("Mock AI Daily Brief"));

    // Voice status & voice query (mock AI grounded answer)
    let res = app
        .clone()
        .oneshot(authed_get("/api/voice/status", &session))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(body_json(res).await["mode"], "simulated");

    let res = app
        .clone()
        .oneshot(authed_json(
            Method::POST,
            "/api/voice/query",
            &session,
            &csrf,
            json!({ "question": "Who is blocked?" }),
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let ans = body_json(res).await;
    assert_eq!(ans["grounded"], true);
    assert_eq!(ans["handledBy"], "ai-service");

    // Actions, promises, quality, timeline
    for uri in [
        "/api/actions",
        "/api/promises",
        "/api/quality",
        "/api/timeline",
    ] {
        let res = app
            .clone()
            .oneshot(authed_get(uri, &session))
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK, "failed GET {uri}");
    }

    // Now test degraded fallback paths when AI service is offline
    let off_dir = TempDir::new().unwrap();
    let (off_app, _) = build_app(test_config(
        &off_dir,
        RunMode::Demo,
        "http://127.0.0.1:1".into(),
    ))
    .await
    .unwrap();
    let (off_sess, off_csrf) = login_as(&off_app, "cto@technova.example", "exec-cto").await;

    let res = off_app
        .clone()
        .oneshot(authed_get("/api/insights", &off_sess))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    let res = off_app
        .clone()
        .oneshot(authed_get("/api/dependencies/graph", &off_sess))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(body_json(res).await["edges"].as_array().unwrap().len(), 0);

    let res = off_app
        .clone()
        .oneshot(authed_get("/api/reports/daily.md", &off_sess))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let fallback_md = String::from_utf8(body_bytes(res).await).unwrap();
    assert!(fallback_md.contains("# Standly daily brief"));

    let res = off_app
        .clone()
        .oneshot(authed_json(
            Method::POST,
            "/api/voice/query",
            &off_sess,
            &off_csrf,
            json!({ "question": "Who is blocked?" }),
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let fallback_ans = body_json(res).await;
    assert_eq!(fallback_ans["handledBy"], "rust-fallback");
    assert_eq!(fallback_ans["grounded"], false);
}

#[tokio::test]
async fn test_calls_routes_context_initiate_history_detail_and_sync() {
    let dir = TempDir::new().unwrap();
    let (app, state) = build_app(test_config(
        &dir,
        RunMode::Demo,
        "http://127.0.0.1:1".into(),
    ))
    .await
    .unwrap();
    let (session, csrf) = login_as(&app, "cto@technova.example", "exec-cto").await;

    // Ensure employee 1 has consent and wide calling window for deterministic initiate test
    sqlx::query(
        "UPDATE employees SET consent = 1, skip_date = NULL, calling_window_start = '00:00', calling_window_end = '23:59' WHERE id = 1",
    )
    .execute(&state.pool)
    .await
    .unwrap();

    // Context preview
    let res = app
        .clone()
        .oneshot(authed_get("/api/calls/context/1", &session))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert!(body_json(res).await["user_data"]["employee_name"].is_string());

    // Initiate call
    let res = app
        .clone()
        .oneshot(authed_json(
            Method::POST,
            "/api/calls/initiate",
            &session,
            &csrf,
            json!({ "employee_id": 1 }),
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::CREATED);
    let init_body = body_json(res).await;
    let call_id = init_body["call_id"].as_i64().unwrap();
    assert_eq!(init_body["status"], "dry_run");

    // History & detail
    let res = app
        .clone()
        .oneshot(authed_get("/api/calls", &session))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert!(body_json(res)
        .await
        .as_array()
        .unwrap()
        .iter()
        .any(|c| c["id"] == call_id));

    let res = app
        .clone()
        .oneshot(authed_get(&format!("/api/calls/{call_id}"), &session))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(body_json(res).await["id"], call_id);

    // Sync
    let res = app
        .clone()
        .oneshot(authed_json(
            Method::POST,
            "/api/calls/sync",
            &session,
            &csrf,
            json!({}),
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(body_json(res).await["mode"], "simulated");

    // Withdrawn consent blocks call initiation with 409
    sqlx::query("UPDATE employees SET consent = 0 WHERE id = 1")
        .execute(&state.pool)
        .await
        .unwrap();
    let res = app
        .clone()
        .oneshot(authed_json(
            Method::POST,
            "/api/calls/initiate",
            &session,
            &csrf,
            json!({ "employee_id": 1 }),
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::CONFLICT);
}

#[tokio::test]
async fn test_demo_routes_simulate_call_success_and_fallback_and_reset() {
    let ai_url = spawn_mock_ai_server().await;
    let dir = TempDir::new().unwrap();
    let (app, state) = build_app(test_config(&dir, RunMode::Demo, ai_url))
        .await
        .unwrap();
    let (session, csrf) = login_as(&app, "cto@technova.example", "exec-cto").await;

    // Status
    let res = app
        .clone()
        .oneshot(authed_get("/api/demo/status", &session))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let status_body = body_json(res).await;
    assert_eq!(status_body["is_demo"], true);
    let scenarios = status_body["scenarios"].as_array().unwrap();
    assert!(!scenarios.is_empty());
    let first_sc_id = scenarios[0]["id"].as_str().unwrap().to_string();

    // Scenario detail
    let res = app
        .clone()
        .oneshot(authed_get(
            &format!("/api/demo/scenarios/{first_sc_id}"),
            &session,
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    // Simulate call with mock AI extraction
    let res = app
        .clone()
        .oneshot(authed_json(
            Method::POST,
            "/api/demo/simulate-call",
            &session,
            &csrf,
            json!({
                "employee_id": 1,
                "transcript": ["Yesterday I finished OAuth", "Today wiring integration tests"]
            }),
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::CREATED);
    let sim = body_json(res).await;
    let upd_id = sim["update_id"].as_i64().unwrap();
    let method: String = sqlx::query_scalar("SELECT extraction_method FROM updates WHERE id = ?")
        .bind(upd_id)
        .fetch_one(&state.pool)
        .await
        .unwrap();
    assert_eq!(method, "mock-ai");

    // Reset demo
    let res = app
        .clone()
        .oneshot(authed_json(
            Method::POST,
            "/api/demo/reset",
            &session,
            &csrf,
            json!({}),
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(body_json(res).await["reset"], true);

    // Simulate call when AI service is offline falls back cleanly to extraction_method="simulated"
    let off_dir = TempDir::new().unwrap();
    let (off_app, off_state) = build_app(test_config(
        &off_dir,
        RunMode::Demo,
        "http://127.0.0.1:1".into(),
    ))
    .await
    .unwrap();
    let (off_sess, off_csrf) = login_as(&off_app, "cto@technova.example", "exec-cto").await;
    let res = off_app
        .clone()
        .oneshot(authed_json(
            Method::POST,
            "/api/demo/simulate-call",
            &off_sess,
            &off_csrf,
            json!({
                "employee_id": 1,
                "transcript": ["Offline fallback transcript"]
            }),
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::CREATED);
    let off_upd_id = body_json(res).await["update_id"].as_i64().unwrap();
    let off_method: String =
        sqlx::query_scalar("SELECT extraction_method FROM updates WHERE id = ?")
            .bind(off_upd_id)
            .fetch_one(&off_state.pool)
            .await
            .unwrap();
    assert_eq!(off_method, "simulated");
}

#[tokio::test]
async fn test_me_self_service_routes() {
    let dir = TempDir::new().unwrap();
    let (app, state) = build_app(test_config(
        &dir,
        RunMode::Demo,
        "http://127.0.0.1:1".into(),
    ))
    .await
    .unwrap();

    // Ensure an employee record matches Rahul Sharma (who logs in as rahul.sharma@technova.example)
    let existing: Option<i64> =
        sqlx::query_scalar("SELECT id FROM employees WHERE lower(name) = lower('Rahul Sharma')")
            .fetch_optional(&state.pool)
            .await
            .unwrap();
    if existing.is_none() {
        sqlx::query(
            "INSERT INTO employees (name, phone, role, team, consent) VALUES ('Rahul Sharma', '+910000000001', 'Tech Lead', 'Backend', 1)",
        )
        .execute(&state.pool)
        .await
        .unwrap();
    }

    let (session, csrf) = login_as(&app, "rahul.sharma@technova.example", "lead-be").await;

    // GET /api/me
    let res = app
        .clone()
        .oneshot(authed_get("/api/me", &session))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let me_body = body_json(res).await;
    assert_eq!(me_body["employee"]["name"], "Rahul Sharma");

    // POST /api/me/consent
    let res = app
        .clone()
        .oneshot(authed_json(
            Method::POST,
            "/api/me/consent",
            &session,
            &csrf,
            json!({ "consent": false }),
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(body_json(res).await["consent"], false);

    // POST /api/me/skip-today
    let res = app
        .clone()
        .oneshot(authed_json(
            Method::POST,
            "/api/me/skip-today",
            &session,
            &csrf,
            json!({}),
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert!(body_json(res).await["skip_date"].is_string());

    // GET /api/me/export
    let res = app
        .clone()
        .oneshot(authed_get("/api/me/export", &session))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert!(body_json(res).await["exported_at"].is_string());

    // POST /api/me/deletion-request
    let res = app
        .clone()
        .oneshot(authed_json(
            Method::POST,
            "/api/me/deletion-request",
            &session,
            &csrf,
            json!({}),
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::ACCEPTED);
    assert_eq!(body_json(res).await["status"], "requested");
}

#[tokio::test]
async fn test_connector_corrupt_secrets_fail_explicitly_on_test_and_dispatch() {
    let dir = TempDir::new().unwrap();
    let (app, state) = build_app(test_config(
        &dir,
        RunMode::Demo,
        "http://127.0.0.1:1".into(),
    ))
    .await
    .unwrap();
    let (session, csrf) = login_as(&app, "cto@technova.example", "exec-cto").await;

    // Create a valid generic webhook connector
    let create_res = app
        .clone()
        .oneshot(authed_json(
            Method::POST,
            "/api/connectors",
            &session,
            &csrf,
            json!({
                "kind": "webhook",
                "name": "Ops Hook",
                "enabled": true,
                "config": { "url": "https://example.invalid/hook" },
                "secrets": { "signing_secret": "valid-signing-value" }
            }),
        ))
        .await
        .unwrap();
    assert_eq!(create_res.status(), StatusCode::CREATED);
    let conn_id = body_json(create_res).await["connector"]["id"]
        .as_str()
        .unwrap()
        .to_string();

    // Corrupt ciphertext in DB (simulating key rotation mismatch or corruption)
    sqlx::query(
        "UPDATE connectors SET secrets_encrypted = '!!!corrupt-ciphertext!!!' WHERE id = ?",
    )
    .bind(&conn_id)
    .execute(&state.pool)
    .await
    .unwrap();

    // Listing connectors still succeeds so operators can see and repair it
    let list_res = app
        .clone()
        .oneshot(authed_get("/api/connectors", &session))
        .await
        .unwrap();
    assert_eq!(list_res.status(), StatusCode::OK);

    // Testing the connector must fail with 422 instead of silently passing empty secrets
    let test_res = app
        .clone()
        .oneshot(authed_json(
            Method::POST,
            &format!("/api/connectors/{conn_id}/test"),
            &session,
            &csrf,
            json!({}),
        ))
        .await
        .unwrap();
    assert_eq!(test_res.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert!(body_json(test_res).await["detail"]
        .as_str()
        .unwrap()
        .contains("could not be decrypted"));

    // Dispatching the connector must also fail with 422
    let dispatch_res = app
        .clone()
        .oneshot(authed_json(
            Method::POST,
            &format!("/api/connectors/{conn_id}/dispatch"),
            &session,
            &csrf,
            json!({ "event": "daily_brief", "payload": {} }),
        ))
        .await
        .unwrap();
    assert_eq!(dispatch_res.status(), StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn test_webhook_extraction_with_mock_ai_and_offline_fallback() {
    let ai_url = spawn_mock_ai_server().await;
    let dir = TempDir::new().unwrap();
    let (app, state) = build_app(test_config(&dir, RunMode::Demo, ai_url))
        .await
        .unwrap();

    sqlx::query(
        "INSERT INTO calls (employee_id, execution_id, status, source, call_date) VALUES (1, 'exec-ai-ok', 'initiated', 'live', '2026-04-15')",
    )
    .execute(&state.pool)
    .await
    .unwrap();

    let payload = json!({
        "event_id": "evt-ai-ok",
        "execution_id": "exec-ai-ok",
        "status": "completed",
        "transcript": "Yesterday I completed OAuth refactor."
    });
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/webhooks/bolna")
                .header(header::CONTENT_TYPE, "application/json")
                .header("x-standly-webhook-secret", "wh-check-val-12345")
                .body(Body::from(payload.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(body_json(res).await["result"], "processed");

    let method: String = sqlx::query_scalar(
        "SELECT u.extraction_method FROM updates u JOIN calls c ON c.id = u.call_id WHERE c.execution_id = 'exec-ai-ok'",
    )
    .fetch_one(&state.pool)
    .await
    .unwrap();
    assert_eq!(method, "mock-ai");

    // Offline AI fallback stores extraction_method = "fallback"
    let off_dir = TempDir::new().unwrap();
    let (off_app, off_state) = build_app(test_config(
        &off_dir,
        RunMode::Demo,
        "http://127.0.0.1:1".into(),
    ))
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO calls (employee_id, execution_id, status, source, call_date) VALUES (1, 'exec-ai-off', 'initiated', 'live', '2026-04-15')",
    )
    .execute(&off_state.pool)
    .await
    .unwrap();
    let payload_off = json!({
        "event_id": "evt-ai-off",
        "execution_id": "exec-ai-off",
        "status": "completed",
        "transcript": "Offline webhook transcript."
    });
    let res = off_app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/webhooks/bolna")
                .header(header::CONTENT_TYPE, "application/json")
                .header("x-standly-webhook-secret", "wh-check-val-12345")
                .body(Body::from(payload_off.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let off_method: String = sqlx::query_scalar(
        "SELECT u.extraction_method FROM updates u JOIN calls c ON c.id = u.call_id WHERE c.execution_id = 'exec-ai-off'",
    )
    .fetch_one(&off_state.pool)
    .await
    .unwrap();
    assert_eq!(off_method, "fallback");
}
