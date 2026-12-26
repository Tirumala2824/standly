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
use standly_api::seed::{redact_json_value, redact_pii};
use tempfile::TempDir;
use tokio::net::TcpListener;
use tower::ServiceExt;

#[derive(Clone, Default)]
struct MockAiRecorder {
    calls: Arc<Mutex<Vec<(String, Value)>>>,
}

async fn mock_extract_standup(
    State(rec): State<MockAiRecorder>,
    Json(body): Json<Value>,
) -> Json<Value> {
    rec.calls
        .lock()
        .unwrap()
        .push(("extract-standup".to_string(), body));
    Json(json!({
        "update": {
            "employee_name": "Rahul Mehta",
            "yesterday_update": "Finished the login rate-limit middleware.",
            "previous_commitment_status": "completed",
            "today_plan": "Writing the API documentation for Priya.",
            "blockers": ["Waiting on Priya for the auth payload format."],
            "dependencies": ["Priya Nair: auth payload format"],
            "uncertain_dependencies": [],
            "expected_date": "2026-12-18",
            "notes": null
        },
        "method": "rules",
        "redacted_transcript": ""
    }))
}

async fn mock_execute_skill(
    State(rec): State<MockAiRecorder>,
    Path(skill_name): Path<String>,
    Json(body): Json<Value>,
) -> Json<Value> {
    rec.calls
        .lock()
        .unwrap()
        .push((skill_name.clone(), body.clone()));
    let input = body.get("input").cloned().unwrap_or_else(|| json!({}));
    let output = match skill_name.as_str() {
        "commitment-matching" => {
            let commits = input
                .get("open_commitments")
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default();
            let first_id = commits
                .first()
                .and_then(|c| c.get("id"))
                .and_then(|v| v.as_i64());
            let changed = match first_id {
                Some(cid) => vec![json!({
                    "commitment_id": cid,
                    "new_status": "reported_done",
                    "reported_done": true,
                    "blocker": null,
                    "cue": "completed",
                    "clause": "Finished the login rate-limit middleware."
                })],
                None => vec![],
            };
            json!({
                "changed": changed,
                "notes": []
            })
        }
        "eta-broker" => {
            let beneficiary = input
                .get("roster")
                .and_then(|v| v.as_object())
                .and_then(|m| {
                    m.iter()
                        .find(|(_, name)| name.as_str() == Some("Priya Nair"))
                        .and_then(|(id_s, _)| id_s.parse::<i64>().ok())
                });
            let owner_id = input.get("employee_id").and_then(|v| v.as_i64());
            let promises = match beneficiary {
                Some(bid) => vec![json!({
                    "owner_id": owner_id,
                    "beneficiary_id": bid,
                    "subject": "backend API documentation",
                    "due_date": "2026-12-18",
                    "due_time": "15:00",
                    "quote": "I will share the backend API documentation with Priya by 3 pm.",
                    "proposed_relay": {
                        "kind": "relay_eta",
                        "description": "Relay ETA to Priya Nair",
                        "target_employee_id": bid,
                        "message": "Rahul Mehta expects to share the backend API documentation with you by 15:00."
                    }
                })],
                None => vec![],
            };
            json!({ "promises": promises })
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

async fn spawn_mock_ai_service() -> (String, MockAiRecorder) {
    let rec = MockAiRecorder::default();
    let app = Router::new()
        .route("/internal/intelligence/extract", post(mock_extract_standup))
        .route(
            "/internal/skills/:skill_name/execute",
            post(mock_execute_skill),
        )
        .with_state(rec.clone());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    (format!("http://{addr}"), rec)
}

fn demo_config(dir: &TempDir, mode: RunMode, ai_url: String) -> Config {
    Config {
        mode,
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

#[test]
fn test_redact_pii_cross_language_parity_with_ai_service() {
    let cases = vec![
        "Contact rahul.mehta@technova.example or call +91-9876543210 today.",
        "Email ALICE+ops@sub.example.co.in and backup (415) 555-0199.",
        "Order ID1234567890 and ref abc+91-9876543210 stay intact.",
        "Suffix 1234567890abc and foo_9876543210 and 9876543210_bar stay intact.",
        "Backtrack 1234567890-1234567890abc should redact the prefix only.",
        "Call 9876543210 or 9876543211 before 15:00.",
        "Short numbers 12345 and 2026 stay intact, date 2026-12-18 matches phone regex.",
        "Leading plus +1 800 555 0100 and dot 020.7946.0958 redacted.",
        "Plain standup text with no PII at all.",
    ];

    // Verify expected Rust redaction semantics directly
    assert_eq!(
        redact_pii("Contact rahul.mehta@technova.example or call +91-9876543210 today."),
        "Contact [email] or call [phone] today."
    );
    assert_eq!(
        redact_pii("Order ID1234567890 and ref abc+91-9876543210 stay intact."),
        "Order ID1234567890 and ref abc+[phone] stay intact."
    );
    assert_eq!(
        redact_pii("Backtrack 1234567890-1234567890abc should redact the prefix only."),
        "Backtrack [phone]-1234567890abc should redact the prefix only."
    );

    // Cross-language check against ai-service/app/services/privacy.py
    let py_bin = if std::path::Path::new("../ai-service/.venv/bin/python").exists() {
        "../ai-service/.venv/bin/python"
    } else {
        "python3"
    };
    let script = r#"
import json, sys
sys.path[:0] = ["../ai-service", "../packages/standly-core"]
from app.services.privacy import redact
cases = json.loads(sys.stdin.read())
print(json.dumps([redact(c) for c in cases]))
"#;
    let mut child = std::process::Command::new(py_bin)
        .arg("-c")
        .arg(script)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("spawn python for cross-language PII parity test");

    {
        use std::io::Write;
        let stdin = child.stdin.as_mut().unwrap();
        stdin
            .write_all(serde_json::to_string(&cases).unwrap().as_bytes())
            .unwrap();
    }
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "python privacy check failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let py_results: Vec<String> = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(py_results.len(), cases.len());
    for (input, py_out) in cases.iter().zip(py_results.iter()) {
        let rs_out = redact_pii(input);
        assert_eq!(
            &rs_out, py_out,
            "Rust and Python redact_pii diverged on input: {input:?}"
        );
    }
}

#[tokio::test]
async fn test_demo_simulate_call_pipeline_skills_and_pii_redaction() {
    let (ai_url, rec) = spawn_mock_ai_service().await;
    let dir = TempDir::new().unwrap();
    let (app, state) = build_app(demo_config(&dir, RunMode::Demo, ai_url))
        .await
        .unwrap();

    let mgr_token = login_bearer(&app, "em.platform@technova.example", "mgr-eng").await;
    let eng_token = login_bearer(&app, "divya.rao@technova.example", "team-fe").await;

    // 1. RBAC: team role cannot simulate calls (missing calls:initiate)
    let forbid_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/demo/simulate-call")
                .header(header::AUTHORIZATION, format!("Bearer {eng_token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "employee_id": 1,
                        "transcript": ["assistant: Hi.", "user: Working on docs."]
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(forbid_res.status(), StatusCode::FORBIDDEN);

    // 2. Consent guard: Farah Khan has consent = 0 -> 409 Conflict
    let farah_id: i64 = sqlx::query_scalar("SELECT id FROM employees WHERE name = 'Farah Khan'")
        .fetch_one(&state.pool)
        .await
        .unwrap();
    let consent_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/demo/simulate-call")
                .header(header::AUTHORIZATION, format!("Bearer {mgr_token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "employee_id": farah_id,
                        "transcript": ["assistant: Hi.", "user: Working on docs."]
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(consent_res.status(), StatusCode::CONFLICT);
    let consent_body = body_json(consent_res).await;
    assert!(consent_body["detail"]
        .as_str()
        .unwrap_or("")
        .contains("consent"));

    // 3. Simulate call for Rahul Mehta with PII embedded in transcript
    let rahul_id: i64 = sqlx::query_scalar("SELECT id FROM employees WHERE name = 'Rahul Mehta'")
        .fetch_one(&state.pool)
        .await
        .unwrap();
    let raw_lines = vec![
        "assistant: Morning Rahul, how did yesterday go?",
        "user: Finished the login rate-limit middleware. Reach me at rahul.mehta@technova.example or +91-9876543210. I will share the backend API documentation with Priya by 3 pm.",
    ];

    let sim_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/demo/simulate-call")
                .header(header::AUTHORIZATION, format!("Bearer {mgr_token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "employee_id": rahul_id,
                        "transcript": raw_lines
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(sim_res.status(), StatusCode::CREATED);
    let sim = body_json(sim_res).await;

    // Verify SimulationResult contract
    let call_id = sim["call_id"].as_i64().expect("call_id");
    assert!(sim["execution_id"]
        .as_str()
        .map(|s| !s.is_empty())
        .unwrap_or(false));
    assert_eq!(sim["source"], "simulated");
    assert_eq!(sim["context_sent"]["employee_name"], "Rahul Mehta");
    assert!(!sim["context_sent"]["previous_commitments"].is_null());
    assert!(sim["update"]["id"].is_i64());

    // Verify 4-step trace including duplicate redelivery
    let trace = sim["trace"].as_array().expect("trace array");
    assert_eq!(trace.len(), 4);
    assert_eq!(trace[0]["step"], "initiate");
    assert_eq!(trace[1]["step"], "webhook");
    assert_eq!(trace[1]["status"], "call-disconnected");
    assert_eq!(trace[2]["step"], "webhook");
    assert_eq!(trace[2]["status"], "completed");
    assert_eq!(trace[2]["result"], "processed");
    assert_eq!(trace[3]["step"], "webhook");
    assert_eq!(trace[3]["status"], "completed (redelivery)");
    assert_eq!(trace[3]["result"], "duplicate");

    // Verify PII was redacted BEFORE DB storage
    let stored_transcript: String = sqlx::query_scalar("SELECT transcript FROM calls WHERE id = ?")
        .bind(call_id)
        .fetch_one(&state.pool)
        .await
        .unwrap();
    assert!(stored_transcript.contains("[email]"));
    assert!(stored_transcript.contains("[phone]"));
    assert!(!stored_transcript.contains("rahul.mehta@technova.example"));
    assert!(!stored_transcript.contains("+91-9876543210"));

    // Verify PII was redacted BEFORE calling ai-service AND extraction + skills were invoked
    let recorded = rec.calls.lock().unwrap().clone();
    let skill_names: Vec<&str> = recorded.iter().map(|(s, _)| s.as_str()).collect();
    assert!(skill_names.contains(&"extract-standup"));
    assert!(skill_names.contains(&"commitment-matching"));
    assert!(skill_names.contains(&"eta-broker"));

    let (_, extraction_payload) = recorded
        .iter()
        .find(|(s, _)| s == "extract-standup")
        .unwrap();
    let sent_transcript = extraction_payload["transcript"].as_str().unwrap();
    assert!(sent_transcript.contains("[email]"));
    assert!(sent_transcript.contains("[phone]"));
    assert!(!sent_transcript.contains("rahul.mehta@technova.example"));
    assert!(!sent_transcript.contains("+91-9876543210"));

    // Verify commitment-matching persisted commitment_events and eta-broker persisted promises & relay_eta action
    let event_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM commitment_events WHERE source_update_id = ?")
            .bind(sim["update"]["id"].as_i64().unwrap())
            .fetch_one(&state.pool)
            .await
            .unwrap();
    assert!(
        event_count >= 1,
        "commitment-matching should persist events"
    );

    let promise_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM promises WHERE owner_id = ? AND subject = 'backend API documentation'",
    )
    .bind(rahul_id)
    .fetch_one(&state.pool)
    .await
    .unwrap();
    assert_eq!(promise_count, 1, "eta-broker should persist promise");

    let relay_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM actions WHERE kind = 'relay_eta' AND state = 'proposed'",
    )
    .fetch_one(&state.pool)
    .await
    .unwrap();
    assert!(
        relay_count >= 1,
        "eta-broker should propose relay_eta action"
    );
}

#[tokio::test]
async fn test_demo_simulate_call_disabled_outside_demo_mode() {
    let dir = TempDir::new().unwrap();
    let (app, _state) = build_app(demo_config(
        &dir,
        RunMode::Local,
        "http://127.0.0.1:19999".into(),
    ))
    .await
    .unwrap();

    let mgr_token = login_bearer(&app, "em.platform@technova.example", "mgr-eng").await;
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/demo/simulate-call")
                .header(header::AUTHORIZATION, format!("Bearer {mgr_token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "employee_id": 1,
                        "transcript": ["assistant: Hi.", "user: Working on docs."]
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn test_completed_webhook_runs_commitment_matching_and_eta_broker() {
    let (ai_url, rec) = spawn_mock_ai_service().await;
    let dir = TempDir::new().unwrap();
    let (app, state) = build_app(demo_config(&dir, RunMode::Local, ai_url))
        .await
        .unwrap();

    let rahul_id: i64 = sqlx::query(
        "INSERT INTO employees (team_id, name, phone, consent, role)
         VALUES (1, 'Rahul Mehta', '+91-90000-0001', 1, 'Backend Engineer')",
    )
    .execute(&state.pool)
    .await
    .unwrap()
    .last_insert_rowid();
    let _priya_id: i64 = sqlx::query(
        "INSERT INTO employees (team_id, name, phone, consent, role)
         VALUES (1, 'Priya Nair', '+91-90000-0002', 1, 'Frontend Engineer')",
    )
    .execute(&state.pool)
    .await
    .unwrap()
    .last_insert_rowid();
    let prev_update_id: i64 = sqlx::query(
        "INSERT INTO updates (employee_id, update_date, today_plan, blockers, dependencies, uncertain_dependencies)
         VALUES (?, '2026-12-17', 'Write the login rate-limit middleware.', '[]', '[]', '[]')",
    )
    .bind(rahul_id)
    .execute(&state.pool)
    .await
    .unwrap()
    .last_insert_rowid();
    let commit_id: i64 = sqlx::query(
        "INSERT INTO commitments (employee_id, source_update_id, description, expected_date, status, reported_done, verified)
         VALUES (?, ?, 'Write the login rate-limit middleware.', '2026-12-18', 'in_progress', 0, 0)",
    )
    .bind(rahul_id)
    .bind(prev_update_id)
    .execute(&state.pool)
    .await
    .unwrap()
    .last_insert_rowid();

    let exec_id = "exec-webhook-skills-1";
    sqlx::query(
        "INSERT INTO calls (employee_id, execution_id, status, source) VALUES (?, ?, 'dry_run', 'bolna')",
    )
    .bind(rahul_id)
    .bind(exec_id)
    .execute(&state.pool)
    .await
    .unwrap();

    let payload = json!({
        "execution_id": exec_id,
        "status": "completed",
        "conversation_duration": 72,
        "transcript": "assistant: Hi Rahul.\nuser: Finished the login rate-limit middleware. Will share backend API documentation with Priya by 3 pm."
    });

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/webhooks/bolna")
                .header(header::CONTENT_TYPE, "application/json")
                .header("x-standly-webhook-secret", "wh-check-123")
                .body(Body::from(payload.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let body = body_json(res).await;
    assert_eq!(body["result"], "processed");

    // Commitment was updated to reported_done (not verified)
    let (status, reported_done, verified): (String, i64, i64) =
        sqlx::query_as("SELECT status, reported_done, verified FROM commitments WHERE id = ?")
            .bind(commit_id)
            .fetch_one(&state.pool)
            .await
            .unwrap();
    assert_eq!(status, "reported_done");
    assert_eq!(reported_done, 1);
    assert_eq!(verified, 0);

    // Promise and relay_eta action persisted
    let promise_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM promises WHERE owner_id = ? AND subject = 'backend API documentation'",
    )
    .bind(rahul_id)
    .fetch_one(&state.pool)
    .await
    .unwrap();
    assert_eq!(promise_count, 1);

    let action_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM actions WHERE kind = 'relay_eta' AND state = 'proposed'",
    )
    .fetch_one(&state.pool)
    .await
    .unwrap();
    assert_eq!(action_count, 1);

    // Skills invoked
    let recorded = rec.calls.lock().unwrap().clone();
    let skill_names: Vec<&str> = recorded.iter().map(|(s, _)| s.as_str()).collect();
    assert!(skill_names.contains(&"extract-standup"));
    assert!(skill_names.contains(&"commitment-matching"));
    assert!(skill_names.contains(&"eta-broker"));

    // Redelivery is deduplicated
    let dup = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/webhooks/bolna")
                .header(header::CONTENT_TYPE, "application/json")
                .header("x-standly-webhook-secret", "wh-check-123")
                .body(Body::from(payload.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(dup.status(), StatusCode::OK);
    assert_eq!(body_json(dup).await["result"], "duplicate");
}

#[test]
fn test_redact_json_value_preserves_canonical_keys_and_redacts_nested_leaves() {
    let input = json!({
        "standup": {
            "employee_name": "Rahul Mehta",
            "previous_commitment_status": "completed",
            "expected_date": "2026-12-18",
            "yesterday_update": "Finished API work, contact test-marker@example.com",
            "today_plan": {
                "objective": "Call +1-555-010-9999 about ticket 1234567890"
            },
            "blockers": ["Waiting on test-marker@example.com", null, 42, true],
            "dependencies": ["Reach +1-555-010-9999"],
            "uncertain_dependencies": ["Ref 1234567890"],
            "notes": null
        }
    });

    let redacted = redact_json_value(&input);
    let standup = &redacted["standup"];
    assert_eq!(standup["employee_name"], "Rahul Mehta");
    assert_eq!(standup["previous_commitment_status"], "completed");
    assert_eq!(standup["expected_date"], "2026-12-18");
    assert_eq!(
        standup["yesterday_update"],
        "Finished API work, contact [email]"
    );
    assert_eq!(
        standup["today_plan"]["objective"],
        "Call [phone] about ticket [phone]"
    );
    assert_eq!(standup["blockers"][0], "Waiting on [email]");
    assert!(standup["blockers"][1].is_null());
    assert_eq!(standup["blockers"][2], 42);
    assert_eq!(standup["blockers"][3], true);
    assert_eq!(standup["dependencies"][0], "Reach [phone]");
    assert_eq!(standup["uncertain_dependencies"][0], "Ref [phone]");
    assert!(standup["notes"].is_null());
    assert!(redact_json_value(&Value::Null).is_null());
}

async fn mock_extract_standup_unredacted_output(
    State(rec): State<MockAiRecorder>,
    Json(body): Json<Value>,
) -> Json<Value> {
    rec.calls
        .lock()
        .unwrap()
        .push(("extract-standup".to_string(), body));
    // Intentionally return unredacted markers to verify backend-rs post-extraction redaction
    Json(json!({
        "update": {
            "employee_name": "Rahul Mehta",
            "yesterday_update": "Finished API work, contact leaked-post@example.com",
            "previous_commitment_status": "completed",
            "today_plan": "Call +1-555-010-9999 about ticket 1234567890",
            "blockers": ["Waiting on test-marker@example.com"],
            "dependencies": ["Priya Nair: email dep-marker@example.com"],
            "uncertain_dependencies": ["Call +1-555-011-2222"],
            "expected_date": "2026-12-18",
            "notes": null
        },
        "method": "bolna",
        "redacted_transcript": "user: Finished API work. Email [email] for details."
    }))
}

#[tokio::test]
async fn test_bolna_webhook_and_update_corrections_redact_pii() {
    let rec = MockAiRecorder::default();
    let mock_ai = Router::new()
        .route(
            "/internal/intelligence/extract",
            post(mock_extract_standup_unredacted_output),
        )
        .route(
            "/internal/skills/:skill_name/execute",
            post(mock_execute_skill),
        )
        .with_state(rec.clone());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, mock_ai).await;
    });
    let ai_url = format!("http://{addr}");

    let dir = TempDir::new().unwrap();
    let (app, state) = build_app(demo_config(&dir, RunMode::Demo, ai_url))
        .await
        .unwrap();

    let mgr_token = login_bearer(&app, "em.platform@technova.example", "mgr-eng").await;
    let rahul_id: i64 = sqlx::query_scalar("SELECT id FROM employees WHERE name = 'Rahul Mehta'")
        .fetch_one(&state.pool)
        .await
        .unwrap();

    let exec_id = "exec-pii-redaction-1";
    let call_id: i64 = sqlx::query(
        "INSERT INTO calls (employee_id, execution_id, status, source, call_date)
         VALUES (?, ?, 'dry_run', 'bolna', '2026-12-18')",
    )
    .bind(rahul_id)
    .bind(exec_id)
    .execute(&state.pool)
    .await
    .unwrap()
    .last_insert_rowid();

    let webhook_payload = json!({
        "event_id": format!("evt-{exec_id}"),
        "data": {
            "execution_id": exec_id,
            "status": "completed",
            "transcript": "user: Finished API work. Email transcript-marker@example.com for details.",
            "extracted_data": {
                "standup": {
                    "yesterday_update": "Finished API work, contact test-marker@example.com",
                    "today_plan": "Call +1-555-010-9999 about ticket 1234567890",
                    "previous_commitment_status": "completed",
                    "expected_date": "2026-12-18",
                    "blockers": ["Waiting on test-marker@example.com"],
                    "dependencies": [],
                    "uncertain_dependencies": []
                }
            }
        }
    });

    let wh_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/webhooks/bolna")
                .header(header::CONTENT_TYPE, "application/json")
                .header("x-standly-webhook-secret", "wh-check-123")
                .body(Body::from(webhook_payload.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(wh_res.status(), StatusCode::OK);
    assert_eq!(body_json(wh_res).await["result"], "processed");

    // 1. Verify extracted_data sent to ai-service was already redacted while canonical keys remained intact
    let recorded = rec.calls.lock().unwrap().clone();
    let (_, extract_req) = recorded
        .iter()
        .find(|(s, _)| s == "extract-standup")
        .expect("extract-standup call recorded");
    let sent_standup = &extract_req["extracted_data"]["standup"];
    assert_eq!(sent_standup["previous_commitment_status"], "completed");
    assert_eq!(sent_standup["expected_date"], "2026-12-18");
    let sent_str = extract_req.to_string();
    for marker in [
        "transcript-marker@example.com",
        "test-marker@example.com",
        "+1-555-010-9999",
        "1234567890",
    ] {
        assert!(
            !sent_str.contains(marker),
            "ai-service extract request leaked PII marker {marker}: {sent_str}"
        );
    }

    // 2. Verify GET /api/calls/{call_id} detail["update"] has all post-extraction fields redacted
    let call_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri(format!("/api/calls/{call_id}"))
                .header(header::AUTHORIZATION, format!("Bearer {mgr_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(call_res.status(), StatusCode::OK);
    let detail = body_json(call_res).await;
    let update_str = detail["update"].to_string();
    for marker in [
        "test-marker@example.com",
        "leaked-post@example.com",
        "dep-marker@example.com",
        "+1-555-010-9999",
        "+1-555-011-2222",
        "1234567890",
    ] {
        assert!(
            !update_str.contains(marker),
            "persisted update leaked PII marker {marker}: {update_str}"
        );
    }
    assert_eq!(detail["update"]["previous_commitment_status"], "completed");

    // 3. Verify PATCH /api/updates/{update_id} redacts all correction fields in both updates and corrections
    let update_id = detail["update"]["id"].as_i64().expect("update id");
    let patch_payload = json!({
        "yesterday_update": "Synced with prev-corr@example.com",
        "today_plan": "Follow up with corr-marker@example.com at +1-555-019-8888",
        "blockers": ["Waiting on blocker-corr@example.com ticket 9876543210"],
        "dependencies": ["Priya Nair: call +1-555-018-7777"],
        "uncertain_dependencies": ["Maybe ping unc-corr@example.com"],
        "previous_commitment_status": "in_progress",
        "note": "Corrected by lead-note@example.com"
    });
    let patch_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::PATCH)
                .uri(format!("/api/updates/{update_id}"))
                .header(header::AUTHORIZATION, format!("Bearer {mgr_token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(patch_payload.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(patch_res.status(), StatusCode::OK);
    let patched = body_json(patch_res).await;
    assert_eq!(patched["previous_commitment_status"], "in_progress");
    let patched_str = patched.to_string();
    for marker in [
        "prev-corr@example.com",
        "corr-marker@example.com",
        "+1-555-019-8888",
        "blocker-corr@example.com",
        "9876543210",
        "+1-555-018-7777",
        "unc-corr@example.com",
    ] {
        assert!(
            !patched_str.contains(marker),
            "PATCH /api/updates response leaked PII marker {marker}: {patched_str}"
        );
    }

    // Verify corrections audit history also contains no raw PII
    let corr_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri(format!("/api/updates/{update_id}/corrections"))
                .header(header::AUTHORIZATION, format!("Bearer {mgr_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(corr_res.status(), StatusCode::OK);
    let corr_str = body_json(corr_res).await.to_string();
    for marker in [
        "prev-corr@example.com",
        "corr-marker@example.com",
        "+1-555-019-8888",
        "blocker-corr@example.com",
        "9876543210",
        "+1-555-018-7777",
        "unc-corr@example.com",
    ] {
        assert!(
            !corr_str.contains(marker),
            "corrections history leaked PII marker {marker}: {corr_str}"
        );
    }
}
