use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::extract::{Path, State};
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

#[derive(Clone)]
struct MockAiState {
    calls: Arc<Mutex<Vec<(String, Value)>>>,
    divya_id: i64,
    rahul_id: i64,
    aditya_id: i64,
}

async fn mock_execute_skill(
    State(st): State<MockAiState>,
    Path(skill_name): Path<String>,
    Json(body): Json<Value>,
) -> Json<Value> {
    st.calls
        .lock()
        .unwrap()
        .push((skill_name.clone(), body.clone()));
    let input = body.get("input").cloned().unwrap_or_else(|| json!({}));

    let output = match skill_name.as_str() {
        "dependency-detection" => {
            // Deliberately include:
            // 1. An intra-Backend edge (Rahul Sharma -> Aditya Verma)
            // 2. A cross-team edge (Rahul Sharma -> Divya Rao)
            // 3. A cross-team edge (Divya Rao -> Rahul Sharma)
            // 4. An extra out-of-scope node (999999)
            // This verifies BOTH input-side filtering (checked via `st.calls`)
            // AND output-side defense-in-depth filtering in `standly-api`.
            json!({
                "insights": [
                    {
                        "kind": "one_way_dependency",
                        "subject_key": "oneway:be:be",
                        "status": "uncertain",
                        "severity": "low",
                        "employees": ["Rahul Sharma", "Aditya Verma"],
                        "employee_ids": [st.rahul_id, st.aditya_id],
                        "title": "Possible dependency: Rahul Sharma on Aditya Verma",
                        "body": "Rahul Sharma is waiting on Aditya Verma for schema migration.",
                        "evidence": [{
                            "update_id": 101,
                            "employee": "Rahul Sharma",
                            "update_date": "2026-12-18",
                            "quote": "Waiting on Aditya Verma for schema migration"
                        }],
                        "recommended_action": "Confirm with Rahul Sharma."
                    },
                    {
                        "kind": "circular_dependency",
                        "subject_key": "circular:be:fe",
                        "status": "potential",
                        "severity": "high",
                        "employees": ["Rahul Sharma", "Divya Rao"],
                        "employee_ids": [st.rahul_id, st.divya_id],
                        "title": "Potential dependency conflict: Rahul Sharma and Divya Rao",
                        "body": "Rahul Sharma and Divya Rao are waiting on each other.",
                        "evidence": [
                            {
                                "update_id": 101,
                                "employee": "Rahul Sharma",
                                "update_date": "2026-12-18",
                                "quote": "Waiting on Divya Rao for UI contract"
                            },
                            {
                                "update_id": 102,
                                "employee": "Divya Rao",
                                "update_date": "2026-12-18",
                                "quote": "Waiting on Rahul Sharma for API contract"
                            }
                        ],
                        "recommended_action": "Coordinate a sync."
                    },
                    {
                        "kind": "one_way_dependency",
                        "subject_key": "oneway:divya:leaked_ev",
                        "status": "uncertain",
                        "severity": "low",
                        "employees": ["Divya Rao"],
                        "employee_ids": [st.divya_id],
                        "title": "Leaked evidence test",
                        "body": "Contains out-of-scope evidence.",
                        "evidence": [{
                            "update_id": 103,
                            "employee": "Rahul Sharma",
                            "update_date": "2026-12-18",
                            "quote": "Secret backend quote"
                        }],
                        "recommended_action": "Should be filtered out for self scope."
                    }
                ],
                "graph": {
                    "as_of": "2026-12-18",
                    "nodes": [
                        { "id": st.rahul_id, "name": "Rahul Sharma" },
                        { "id": st.aditya_id, "name": "Aditya Verma" },
                        { "id": st.divya_id, "name": "Divya Rao" },
                        { "id": 999999, "name": "Unscoped Ghost" }
                    ],
                    "edges": [
                        {
                            "from_id": st.rahul_id,
                            "to_id": st.aditya_id,
                            "from": "Rahul Sharma",
                            "to": "Aditya Verma",
                            "subject": "schema migration",
                            "mutual": false,
                            "evidence": [{
                                "update_id": 101,
                                "employee": "Rahul Sharma",
                                "update_date": "2026-12-18",
                                "quote": "Waiting on Aditya Verma for schema migration"
                            }]
                        },
                        {
                            "from_id": st.rahul_id,
                            "to_id": st.divya_id,
                            "from": "Rahul Sharma",
                            "to": "Divya Rao",
                            "subject": "UI contract",
                            "mutual": true,
                            "evidence": [{
                                "update_id": 101,
                                "employee": "Rahul Sharma",
                                "update_date": "2026-12-18",
                                "quote": "Waiting on Divya Rao for UI contract"
                            }]
                        },
                        {
                            "from_id": st.divya_id,
                            "to_id": st.rahul_id,
                            "from": "Divya Rao",
                            "to": "Rahul Sharma",
                            "subject": "API contract",
                            "mutual": true,
                            "evidence": [{
                                "update_id": 102,
                                "employee": "Divya Rao",
                                "update_date": "2026-12-18",
                                "quote": "Waiting on Rahul Sharma for API contract"
                            }]
                        }
                    ]
                }
            })
        }
        "blocker-clustering" => {
            json!({
                "clusters": [
                    {
                        "employee": "Divya Rao",
                        "employee_id": st.divya_id,
                        "first_update_id": 102,
                        "blocker": "Staging CSS build flaky",
                        "days_reported": 2,
                        "first_seen": "2026-12-17",
                        "last_seen": "2026-12-18",
                        "severity": "medium",
                        "unresolved": true,
                        "quotes": [{
                            "update_id": 102,
                            "quote": "Staging CSS build flaky"
                        }]
                    },
                    {
                        "employee": "Rahul Sharma",
                        "employee_id": st.rahul_id,
                        "first_update_id": 101,
                        "blocker": "Redis failover timeouts",
                        "days_reported": 2,
                        "first_seen": "2026-12-17",
                        "last_seen": "2026-12-18",
                        "severity": "high",
                        "unresolved": true,
                        "quotes": [{
                            "update_id": 101,
                            "quote": "Redis failover timeouts"
                        }]
                    }
                ]
            })
        }
        "ask-standly" => {
            let insights = input.get("insights").cloned().unwrap_or_else(|| json!([]));
            json!({
                "question": input.get("question").and_then(|v| v.as_str()).unwrap_or(""),
                "lead": format!("{} insight(s) in scope", insights.as_array().map(|a| a.len()).unwrap_or(0)),
                "spoken": "Scoped answer.",
                "items": [],
                "sources": [],
                "grounded": true,
                "intent": "insights",
                "handled_by": "mock-ai"
            })
        }
        _ => json!({}),
    };

    Json(json!({
        "skill_id": skill_name,
        "version": "1.0.0",
        "ok": true,
        "output": output,
        "duration_ms": 1.0,
        "warnings": []
    }))
}

async fn spawn_mock_ai(divya_id: i64, rahul_id: i64, aditya_id: i64) -> (String, MockAiState) {
    let st = MockAiState {
        calls: Arc::new(Mutex::new(Vec::new())),
        divya_id,
        rahul_id,
        aditya_id,
    };
    let app = Router::new()
        .route(
            "/internal/skills/:skill_name/execute",
            post(mock_execute_skill),
        )
        .with_state(st.clone());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    (format!("http://{addr}"), st)
}

fn demo_config(dir: &TempDir, ai_url: String) -> Config {
    Config {
        mode: RunMode::Demo,
        bind_addr: "127.0.0.1:0".into(),
        db_path: dir.path().join("demo.db"),
        seeds_dir: std::path::PathBuf::from("../seeds"),
        ai_service_url: ai_url,
        internal_token: "test-int".into(),
        session_secret: "a".repeat(64),
        connector_encryption_key: "c".repeat(64),
        bolna_webhook_secret: Some("wh-check-123".into()),
        bolna_webhook_allowed_ips: vec![],
        bolna_api_key: None,
        bolna_base_url: "https://api.bolna.ai".into(),
        bolna_agent_id: None,
        bolna_from_number: None,
        calling_window: "09:00-11:30".into(),
        demo_now: chrono::DateTime::parse_from_rfc3339("2026-12-18T10:30:00+05:30").ok(),
        transcript_retention_days: 30,
        cors_origins: vec!["http://localhost:3010".into()],
        proxy_hops: 0,
        session_ttl_seconds: 3600,
        login_rate_limit_per_min: 100,
        webhook_rate_limit_per_min: 100,
        mcp_stdio_allowlist: vec![],
        mcp_default_timeout_ms: 15000,
        mcp_max_timeout_ms: 60000,
        mcp_stdio_max_memory_mb: 256,
        mcp_require_approval_writes: true,
    }
}

async fn body_json(res: axum::response::Response) -> Value {
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&bytes)
        .unwrap_or_else(|_| json!({ "raw": String::from_utf8_lossy(&bytes) }))
}

async fn login_bearer(app: &Router, email: &str, passcode: &str) -> String {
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
    panic!("standly_session cookie missing for {email}");
}

#[tokio::test]
async fn test_input_and_output_rbac_scoping_across_graph_insights_reports_and_voice() {
    let dir = TempDir::new().unwrap();
    // Bootstrap once to discover seeded employee IDs, then spin up mock AI with those IDs
    let (bootstrap_app, bootstrap_state) =
        build_app(demo_config(&dir, "http://127.0.0.1:19999".into()))
            .await
            .unwrap();
    drop(bootstrap_app);

    let divya_id: i64 = sqlx::query_scalar("SELECT id FROM employees WHERE name = 'Divya Rao'")
        .fetch_one(&bootstrap_state.pool)
        .await
        .unwrap();
    let rahul_id: i64 = sqlx::query_scalar("SELECT id FROM employees WHERE name = 'Rahul Sharma'")
        .fetch_one(&bootstrap_state.pool)
        .await
        .unwrap();
    let aditya_id: i64 = sqlx::query_scalar("SELECT id FROM employees WHERE name = 'Aditya Verma'")
        .fetch_one(&bootstrap_state.pool)
        .await
        .unwrap();
    let backend_ids: HashSet<i64> =
        sqlx::query_scalar("SELECT id FROM employees WHERE role LIKE '%Backend Development%'")
            .fetch_all(&bootstrap_state.pool)
            .await
            .unwrap()
            .into_iter()
            .collect();
    let backend_names: HashSet<String> = sqlx::query_scalar(
        "SELECT LOWER(name) FROM employees WHERE role LIKE '%Backend Development%'",
    )
    .fetch_all(&bootstrap_state.pool)
    .await
    .unwrap()
    .into_iter()
    .collect();
    drop(bootstrap_state);

    let (ai_url, ai_state) = spawn_mock_ai(divya_id, rahul_id, aditya_id).await;
    let (app, _state) = build_app(demo_config(&dir, ai_url)).await.unwrap();

    let divya_token = login_bearer(&app, "divya.rao@technova.example", "team-fe").await;
    let rahul_token = login_bearer(&app, "rahul.sharma@technova.example", "lead-be").await;
    let mgr_token = login_bearer(&app, "em.platform@technova.example", "mgr-eng").await;

    // ------------------------------------------------------------------
    // 1. self-scoped `team` user (Divya Rao)
    // ------------------------------------------------------------------
    ai_state.calls.lock().unwrap().clear();
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/dependencies/graph?as_of=2026-12-18")
                .header(header::AUTHORIZATION, format!("Bearer {divya_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let divya_graph = body_json(res).await;
    assert_eq!(divya_graph["nodes"].as_array().unwrap().len(), 0);
    assert_eq!(divya_graph["edges"].as_array().unwrap().len(), 0);

    // Input-side assertion: only Divya's updates and name were sent to ai-service
    {
        let calls = ai_state.calls.lock().unwrap();
        let (_, payload) = calls
            .iter()
            .find(|(skill, _)| skill == "dependency-detection")
            .expect("dependency-detection should be called");
        let updates = payload["input"]["updates"].as_array().unwrap();
        assert!(!updates.is_empty());
        for u in updates {
            assert_eq!(u["employee_id"].as_i64().unwrap(), divya_id);
        }
        let names = payload["input"]["names"].as_object().unwrap();
        assert_eq!(names.len(), 1);
        assert_eq!(names.get(&divya_id.to_string()).unwrap(), "Divya Rao");
    }

    ai_state.calls.lock().unwrap().clear();
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/insights?as_of=2026-12-18")
                .header(header::AUTHORIZATION, format!("Bearer {divya_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let divya_insights = body_json(res).await;
    let divya_list = divya_insights.as_array().unwrap();
    assert!(
        divya_list
            .iter()
            .any(|i| i["kind"] == "recurring_blocker" && i["employees"] == json!(["Divya Rao"])),
        "Divya should still see her own recurring blocker"
    );
    for ins in divya_list {
        for emp in ins["employees"].as_array().unwrap() {
            assert_eq!(emp.as_str().unwrap().to_lowercase(), "divya rao");
        }
        if let Some(ids) = ins["employee_ids"].as_array() {
            for id in ids {
                assert_eq!(id.as_i64().unwrap(), divya_id);
            }
        }
        for ev in ins["evidence"].as_array().unwrap() {
            assert_eq!(ev["employee"].as_str().unwrap().to_lowercase(), "divya rao");
        }
    }

    // ------------------------------------------------------------------
    // 2. team-scoped `team_lead` user (Rahul Sharma, Backend Development)
    // ------------------------------------------------------------------
    ai_state.calls.lock().unwrap().clear();
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/dependencies/graph?as_of=2026-12-18")
                .header(header::AUTHORIZATION, format!("Bearer {rahul_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let rahul_graph = body_json(res).await;
    let rahul_edges = rahul_graph["edges"].as_array().unwrap();
    let rahul_nodes = rahul_graph["nodes"].as_array().unwrap();
    assert_eq!(rahul_edges.len(), 1, "only intra-team edge should remain");
    assert_eq!(rahul_edges[0]["from_id"].as_i64().unwrap(), rahul_id);
    assert_eq!(rahul_edges[0]["to_id"].as_i64().unwrap(), aditya_id);
    for node in rahul_nodes {
        assert!(backend_ids.contains(&node["id"].as_i64().unwrap()));
    }
    {
        let calls = ai_state.calls.lock().unwrap();
        let (_, payload) = calls
            .iter()
            .find(|(skill, _)| skill == "dependency-detection")
            .unwrap();
        for u in payload["input"]["updates"].as_array().unwrap() {
            assert!(backend_ids.contains(&u["employee_id"].as_i64().unwrap()));
        }
        for (id_s, _) in payload["input"]["names"].as_object().unwrap() {
            let id: i64 = id_s.parse().unwrap();
            assert!(backend_ids.contains(&id));
        }
    }

    // Team lead insights & detail
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/insights?as_of=2026-12-18")
                .header(header::AUTHORIZATION, format!("Bearer {rahul_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let rahul_insights = body_json(res).await;
    let rahul_list = rahul_insights.as_array().unwrap();
    assert!(
        rahul_list
            .iter()
            .any(|i| i["subject_key"] == "oneway:be:be"),
        "intra-team dependency insight should be visible to team lead"
    );
    assert!(
        !rahul_list
            .iter()
            .any(|i| i["subject_key"] == "circular:be:fe"),
        "cross-team insight must not leak to team lead"
    );
    for ins in rahul_list {
        for emp in ins["employees"].as_array().unwrap() {
            assert!(backend_names.contains(&emp.as_str().unwrap().to_lowercase()));
        }
        for ev in ins["evidence"].as_array().unwrap() {
            assert!(backend_names.contains(&ev["employee"].as_str().unwrap().to_lowercase()));
        }
    }

    // Team lead daily report
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/reports/daily?date=2026-12-18")
                .header(header::AUTHORIZATION, format!("Bearer {rahul_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let rahul_report = body_json(res).await;
    for ins in rahul_report["insights"].as_array().unwrap() {
        for emp in ins["employees"].as_array().unwrap() {
            assert!(backend_names.contains(&emp.as_str().unwrap().to_lowercase()));
        }
        for ev in ins["evidence"].as_array().unwrap() {
            assert!(backend_names.contains(&ev["employee"].as_str().unwrap().to_lowercase()));
        }
    }

    // Team lead voice query: verify ask-standly receives only in-scope insights & updates
    ai_state.calls.lock().unwrap().clear();
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/voice/query")
                .header(header::AUTHORIZATION, format!("Bearer {rahul_token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "question": "Any blockers?", "date": "2026-12-18" }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    {
        let calls = ai_state.calls.lock().unwrap();
        let (_, ask_payload) = calls
            .iter()
            .find(|(skill, _)| skill == "ask-standly")
            .expect("ask-standly should be called");
        for ins in ask_payload["input"]["insights"].as_array().unwrap() {
            for emp in ins["employees"].as_array().unwrap() {
                assert!(backend_names.contains(&emp.as_str().unwrap().to_lowercase()));
            }
            for ev in ins["evidence"].as_array().unwrap() {
                assert!(backend_names.contains(&ev["employee"].as_str().unwrap().to_lowercase()));
            }
        }
        for u in ask_payload["input"]["updates"].as_array().unwrap() {
            assert!(backend_ids.contains(&u["employee_id"].as_i64().unwrap()));
        }
    }

    // ------------------------------------------------------------------
    // 3. all-scoped `manager` retains cross-team graph & insights,
    //    AND `?team=Backend Development` does not leak Frontend insights
    // ------------------------------------------------------------------
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/dependencies/graph?as_of=2026-12-18")
                .header(header::AUTHORIZATION, format!("Bearer {mgr_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let mgr_graph = body_json(res).await;
    assert_eq!(
        mgr_graph["edges"].as_array().unwrap().len(),
        3,
        "manager should see all 3 intra-team and cross-team edges"
    );
    assert!(
        !mgr_graph["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|n| n["id"] == 999999),
        "unknown/out-of-scope node must still be filtered"
    );

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/insights?as_of=2026-12-18")
                .header(header::AUTHORIZATION, format!("Bearer {mgr_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let mgr_insights = body_json(res).await;
    let cross_team_id = mgr_insights
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["subject_key"] == "circular:be:fe")
        .expect("manager should see cross-team circular dependency")["id"]
        .as_str()
        .unwrap()
        .to_string();

    // Team lead calling GET /api/insights/:id for cross-team insight must get 404
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/insights/{cross_team_id}?as_of=2026-12-18"))
                .header(header::AUTHORIZATION, format!("Bearer {rahul_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::NOT_FOUND);

    // Manager calling GET /api/reports/daily?date=2026-12-18&team=Backend%20Development
    // must NOT see Frontend Development insights (Divya Rao or circular:be:fe)
    ai_state.calls.lock().unwrap().clear();
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/reports/daily?date=2026-12-18&team=Backend%20Development")
                .header(header::AUTHORIZATION, format!("Bearer {mgr_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let be_report = body_json(res).await;
    for ins in be_report["insights"].as_array().unwrap() {
        for emp in ins["employees"].as_array().unwrap() {
            assert!(
                backend_names.contains(&emp.as_str().unwrap().to_lowercase()),
                "?team=Backend Development leaked insight for {}",
                emp
            );
        }
        for ev in ins["evidence"].as_array().unwrap() {
            assert!(backend_names.contains(&ev["employee"].as_str().unwrap().to_lowercase()));
        }
    }
}

#[tokio::test]
async fn test_missing_insights_read_permission_returns_403() {
    let dir = TempDir::new().unwrap();
    let (app, state) = build_app(demo_config(&dir, "http://127.0.0.1:19999".into()))
        .await
        .unwrap();

    // Create a custom role without `insights:read` and an account assigned to it
    sqlx::query(
        "INSERT INTO roles (id, label, role_group, tier, inherits, scope, visible_role_ids, tone, permissions)
         VALUES ('no_insights', 'No Insights', 'custom', 10, '[]', 'self', '[\"team\"]', '#888888', '[\"dashboard:view\"]')",
    )
    .execute(&state.pool)
    .await
    .unwrap();

    let hash = standly_api::auth::password::hash_passcode("no-ins-pass").unwrap();
    sqlx::query(
        "INSERT INTO auth_accounts (id, name, email, title, team, role_id, passcode_hash, active, source)
         VALUES ('acc-no-ins', 'Divya Rao', 'noinsights@technova.example', 'Observer', 'Frontend Development', 'no_insights', ?, 1, 'custom')",
    )
    .bind(&hash)
    .execute(&state.pool)
    .await
    .unwrap();

    let tok = login_bearer(&app, "noinsights@technova.example", "no-ins-pass").await;

    for uri in [
        "/api/insights?as_of=2026-12-18",
        "/api/insights/ins-deadbeef0000?as_of=2026-12-18",
        "/api/dependencies/graph?as_of=2026-12-18",
    ] {
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(uri)
                    .header(header::AUTHORIZATION, format!("Bearer {tok}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            res.status(),
            StatusCode::FORBIDDEN,
            "{uri} must return 403 when insights:read is missing"
        );
    }
}
