use axum::{
    body::Body,
    extract::State,
    http::{header, HeaderMap, Method, Request, StatusCode},
    response::{IntoResponse, Response},
    routing::post,
    Json, Router,
};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use standly_api::build_app;
use standly_api::config::{Config, RunMode};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc, Mutex,
};
use std::time::Duration;
use tempfile::TempDir;
use tokio::net::TcpListener;
use tower::ServiceExt;

fn test_config(dir: &TempDir, ai_url: String, allowlist: Vec<String>) -> Config {
    Config {
        mode: RunMode::Local,
        bind_addr: "127.0.0.1:0".into(),
        db_path: dir.path().join("mcp_test.db"),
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
        mcp_stdio_allowlist: allowlist,
        mcp_default_timeout_ms: 5_000,
        mcp_max_timeout_ms: 30_000,
        mcp_stdio_max_memory_mb: 256,
        mcp_require_approval_writes: true,
        request_timeout_secs: 25,
        max_body_bytes: 256 * 1024,
        max_large_body_bytes: 2 * 1024 * 1024,
        ai_connect_timeout_ms: 2_000,
        ai_request_timeout_ms: 10_000,
        ai_max_retries: 0,
        ai_cb_failure_threshold: 3,
        ai_cb_open_secs: 30,
    }
}

async fn body_json(res: Response) -> Value {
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
    panic!("standly_session cookie missing");
}

#[derive(Clone, Default)]
struct MockMcpState {
    tool_calls: Arc<AtomicUsize>,
    cancelled_ids: Arc<Mutex<Vec<String>>>,
    last_auth: Arc<Mutex<Option<String>>>,
}

async fn mock_mcp_handler(
    State(st): State<MockMcpState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    if let Some(auth) = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
    {
        *st.last_auth.lock().unwrap() = Some(auth.to_string());
    }
    let method = body.get("method").and_then(|v| v.as_str()).unwrap_or("");
    let id = body.get("id").cloned().unwrap_or(Value::Null);

    match method {
        "initialize" => (
            StatusCode::OK,
            [("mcp-session-id", "mock-sess-1")],
            Json(json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "protocolVersion": "2025-03-26",
                    "capabilities": { "tools": {}, "resources": {}, "prompts": {} },
                    "serverInfo": { "name": "mock-http-mcp", "version": "1.0.0" }
                }
            })),
        )
            .into_response(),
        "notifications/initialized" => StatusCode::ACCEPTED.into_response(),
        "notifications/cancelled" => {
            if let Some(req_id) = body
                .get("params")
                .and_then(|p| p.get("requestId"))
                .and_then(|v| v.as_str())
            {
                st.cancelled_ids.lock().unwrap().push(req_id.to_string());
            }
            StatusCode::ACCEPTED.into_response()
        }
        "tools/list" => Json(json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {
                "tools": [
                    {
                        "name": "lookup_ticket",
                        "description": "Read a ticket by ID",
                        "inputSchema": {
                            "type": "object",
                            "required": ["ticket_id"],
                            "properties": {
                                "ticket_id": { "type": "string", "minLength": 2 }
                            },
                            "additionalProperties": false
                        },
                        "annotations": { "readOnlyHint": true, "destructiveHint": false }
                    },
                    {
                        "name": "create_ticket",
                        "description": "Create an external issue ticket",
                        "inputSchema": {
                            "type": "object",
                            "required": ["title"],
                            "properties": {
                                "title": { "type": "string", "minLength": 3 }
                            }
                        },
                        "annotations": { "readOnlyHint": false, "destructiveHint": true }
                    },
                    {
                        "name": "slow_lookup",
                        "description": "Slow read tool for cancellation test",
                        "inputSchema": {
                            "type": "object",
                            "properties": {
                                "delay_ms": { "type": "integer" }
                            }
                        },
                        "annotations": { "readOnlyHint": true }
                    }
                ]
            }
        }))
        .into_response(),
        "resources/list" => Json(json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {
                "resources": [
                    { "uri": "ticket://all", "name": "All Tickets", "mimeType": "application/json" }
                ]
            }
        }))
        .into_response(),
        "prompts/list" => Json(json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {
                "prompts": [
                    { "name": "triage", "description": "Triage blockers", "arguments": [] }
                ]
            }
        }))
        .into_response(),
        "tools/call" => {
            st.tool_calls.fetch_add(1, Ordering::SeqCst);
            let name = body
                .get("params")
                .and_then(|p| p.get("name"))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let args = body
                .get("params")
                .and_then(|p| p.get("arguments"))
                .cloned()
                .unwrap_or_else(|| json!({}));

            if name == "slow_lookup" {
                let delay = args
                    .get("delay_ms")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(2000);
                tokio::time::sleep(Duration::from_millis(delay)).await;
            }
            Json(json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "content": [{ "type": "text", "text": format!("ok:{name}") }],
                    "structuredContent": { "tool": name, "args": args },
                    "isError": false
                }
            }))
            .into_response()
        }
        _ => Json(json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": { "code": -32601, "message": "method not found" }
        }))
        .into_response(),
    }
}

async fn spawn_mock_http_mcp() -> (String, MockMcpState) {
    let st = MockMcpState::default();
    let router = Router::new()
        .route("/mcp", post(mock_mcp_handler))
        .with_state(st.clone());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, router).await;
    });
    (format!("http://{addr}/mcp"), st)
}

#[tokio::test]
async fn test_streamable_http_mcp_lifecycle_schema_rbac_approval_and_cancel() {
    let (mock_url, mock_state) = spawn_mock_http_mcp().await;
    let dir = TempDir::new().unwrap();
    let (app, state) = build_app(test_config(&dir, "http://127.0.0.1:19999".into(), vec![]))
        .await
        .unwrap();

    let cto_bearer = login_bearer(&app, "cto@technova.example", "exec-cto").await;
    let team_bearer = login_bearer(&app, "divya.rao@technova.example", "team-fe").await;

    // 1. Register Streamable HTTP MCP server with encrypted secret
    let raw_secret = format!("mcp-{}", "z".repeat(12));
    let create_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/mcp/servers")
                .header(header::AUTHORIZATION, format!("Bearer {cto_bearer}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "name": "External Ticketing MCP",
                        "transport": "streamable_http",
                        "url": mock_url,
                        "secrets": { "bearer_token": raw_secret },
                        "timeout_ms": 5000,
                        "default_permission": "skills:run",
                        "require_approval_for_writes": true
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(create_res.status(), StatusCode::CREATED);
    let created = body_json(create_res).await;
    let server_id = created["server"]["id"].as_str().unwrap().to_string();
    // Secret must be masked in response
    assert_ne!(
        created["server"]["secrets"]["bearer_token"]
            .as_str()
            .unwrap(),
        raw_secret
    );

    // 2. Test connection (initialize + tools/list + resources/list + prompts/list)
    let test_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri(format!("/api/mcp/servers/{server_id}/test"))
                .header(header::AUTHORIZATION, format!("Bearer {cto_bearer}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(test_res.status(), StatusCode::OK);
    let test_body = body_json(test_res).await;
    assert_eq!(test_body["result"]["ok"], true);
    assert_eq!(test_body["result"]["tools_discovered"], 3);
    assert_eq!(
        test_body["server"]["resources"].as_array().unwrap().len(),
        1
    );
    assert_eq!(test_body["server"]["prompts"].as_array().unwrap().len(), 1);
    assert_eq!(
        mock_state.last_auth.lock().unwrap().as_deref(),
        Some(format!("Bearer {raw_secret}").as_str())
    );

    // 3. Schema validation rejects malformed arguments BEFORE reaching upstream
    let calls_before = mock_state.tool_calls.load(Ordering::SeqCst);
    let bad_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri(format!(
                    "/api/mcp/servers/{server_id}/tools/lookup_ticket/call"
                ))
                .header(header::AUTHORIZATION, format!("Bearer {cto_bearer}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "arguments": { "ticket_id": 123, "unexpected": true } }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(bad_res.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        mock_state.tool_calls.load(Ordering::SeqCst),
        calls_before,
        "upstream must not be called when schema validation fails"
    );

    // 4. Authorization: team role lacks `skills:run` -> HTTP 403
    let unauth_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri(format!(
                    "/api/mcp/servers/{server_id}/tools/lookup_ticket/call"
                ))
                .header(header::AUTHORIZATION, format!("Bearer {team_bearer}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "arguments": { "ticket_id": "ENG-42" } }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(unauth_res.status(), StatusCode::FORBIDDEN);

    // 5. Valid read-only tool call succeeds
    let ok_call = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri(format!(
                    "/api/mcp/servers/{server_id}/tools/lookup_ticket/call"
                ))
                .header(header::AUTHORIZATION, format!("Bearer {cto_bearer}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "arguments": { "ticket_id": "ENG-42" } }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(ok_call.status(), StatusCode::OK);
    let ok_body = body_json(ok_call).await;
    assert_eq!(ok_body["status"], "completed");
    assert_eq!(
        ok_body["result"]["structuredContent"]["tool"],
        "lookup_ticket"
    );

    // 6. Mutating tool requires human approval -> HTTP 202 pending_approval
    let mut_call = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri(format!(
                    "/api/mcp/servers/{server_id}/tools/create_ticket/call"
                ))
                .header(header::AUTHORIZATION, format!("Bearer {cto_bearer}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "arguments": { "title": "Fix deploy pipeline" } }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(mut_call.status(), StatusCode::ACCEPTED);
    let pending = body_json(mut_call).await;
    assert_eq!(pending["status"], "pending_approval");
    let action_id = pending["approval_action_id"].as_i64().unwrap();

    // Approve action via existing /api/actions/:id/decision
    let approve_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri(format!("/api/actions/{action_id}/decision"))
                .header(header::AUTHORIZATION, format!("Bearer {cto_bearer}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "decision": "approved", "note": "Verified" }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(approve_res.status(), StatusCode::OK);

    // Re-run mutating tool with approved action_id -> HTTP 200
    let approved_call = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri(format!(
                    "/api/mcp/servers/{server_id}/tools/create_ticket/call"
                ))
                .header(header::AUTHORIZATION, format!("Bearer {cto_bearer}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "arguments": { "title": "Fix deploy pipeline" },
                        "approval_action_id": action_id
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(approved_call.status(), StatusCode::OK);

    // 7. Request cancellation propagates `notifications/cancelled` to upstream HTTP server
    let inv_id = "inv-http-cancel-1";
    let app_for_call = app.clone();
    let cto_for_call = cto_bearer.clone();
    let sid_for_call = server_id.clone();
    let slow_task = tokio::spawn(async move {
        app_for_call
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(format!(
                        "/api/mcp/servers/{sid_for_call}/tools/slow_lookup/call"
                    ))
                    .header(header::AUTHORIZATION, format!("Bearer {cto_for_call}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "invocation_id": inv_id,
                            "arguments": { "delay_ms": 4000 }
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap()
    });

    tokio::time::sleep(Duration::from_millis(120)).await;
    let cancel_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri(format!("/api/mcp/invocations/{inv_id}/cancel"))
                .header(header::AUTHORIZATION, format!("Bearer {cto_bearer}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(cancel_res.status(), StatusCode::OK);
    let slow_res = slow_task.await.unwrap();
    assert_eq!(slow_res.status(), StatusCode::CONFLICT);

    // Verify upstream received notifications/cancelled with matching requestId
    tokio::time::sleep(Duration::from_millis(50)).await;
    let cancelled = mock_state.cancelled_ids.lock().unwrap().clone();
    assert!(
        cancelled.iter().any(|id| id == inv_id),
        "expected upstream to receive notifications/cancelled for {inv_id}, got {cancelled:?}"
    );

    // 8. Verify audit_log entries exist and never contain plaintext secrets
    let audit_rows: Vec<(String, Option<String>)> =
        sqlx::query_as("SELECT action, detail FROM audit_log")
            .fetch_all(&state.pool)
            .await
            .unwrap();
    let actions: Vec<&str> = audit_rows.iter().map(|(a, _)| a.as_str()).collect();
    assert!(actions.contains(&"mcp_server_created"));
    assert!(actions.contains(&"mcp_server_tested"));
    assert!(actions.contains(&"mcp_tool_invoked"));
    assert!(actions.contains(&"mcp_tool_approval_queued"));
    assert!(actions.contains(&"mcp_tool_cancelled"));
    for (_, detail) in &audit_rows {
        if let Some(d) = detail {
            assert!(
                !d.contains(&raw_secret),
                "audit_log must never contain secrets"
            );
        }
    }
}

#[tokio::test]
async fn test_stdio_mcp_allowlist_initialize_call_and_cancel() {
    let dir = TempDir::new().unwrap();
    let cancel_marker = dir.path().join("stdio_cancelled.txt");
    let script_path = dir.path().join("mock_stdio_mcp.py");

    let script = format!(
        r#"import json, sys, time, os

CANCEL_FILE = {cancel_file:?}

def send(obj):
    sys.stdout.write(json.dumps(obj) + "\n")
    sys.stdout.flush()

for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    msg = json.loads(line)
    method = msg.get("method")
    req_id = msg.get("id")
    if method == "initialize":
        send({{
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {{
                "protocolVersion": "2025-03-26",
                "capabilities": {{"tools": {{}}}},
                "serverInfo": {{"name": "mock-stdio-mcp", "version": "1.0.0"}}
            }}
        }})
    elif method == "notifications/initialized":
        pass
    elif method == "notifications/cancelled":
        with open(CANCEL_FILE, "w") as f:
            f.write(str(msg.get("params", {{}}).get("requestId", "")))
        sys.exit(0)
    elif method == "tools/list":
        send({{
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {{
                "tools": [
                    {{
                        "name": "echo_env",
                        "description": "Echo input and check env secret",
                        "inputSchema": {{
                            "type": "object",
                            "required": ["msg"],
                            "properties": {{"msg": {{"type": "string"}}}}
                        }},
                        "annotations": {{"readOnlyHint": True}}
                    }},
                    {{
                        "name": "hang_until_cancel",
                        "description": "Waits until cancelled",
                        "inputSchema": {{"type": "object", "properties": {{}}}},
                        "annotations": {{"readOnlyHint": True}}
                    }}
                ]
            }}
        }})
    elif method == "tools/call":
        params = msg.get("params", {{}})
        name = params.get("name")
        if name == "hang_until_cancel":
            # Read next line (notifications/cancelled)
            continue
        args = params.get("arguments", {{}})
        send({{
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {{
                "content": [{{"type": "text", "text": args.get("msg", "")}}],
                "structuredContent": {{
                    "msg": args.get("msg", ""),
                    "has_secret": bool(os.environ.get("MCP_TEST_KEY"))
                }},
                "isError": False
            }}
        }})
"#,
        cancel_file = cancel_marker.to_string_lossy()
    );
    std::fs::write(&script_path, script).unwrap();

    let (app, _state) = build_app(test_config(
        &dir,
        "http://127.0.0.1:19999".into(),
        vec!["python3".into()],
    ))
    .await
    .unwrap();

    let cto_bearer = login_bearer(&app, "cto@technova.example", "exec-cto").await;

    // 1. Non-allowlisted executable must be rejected with 422
    let denied = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/mcp/servers")
                .header(header::AUTHORIZATION, format!("Bearer {cto_bearer}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "name": "Disallowed Shell",
                        "transport": "stdio",
                        "command": "/bin/sh",
                        "args": ["-c", "echo hi"]
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(denied.status(), StatusCode::UNPROCESSABLE_ENTITY);

    // 2. Allowlisted python3 stdio MCP server succeeds
    let created = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/mcp/servers")
                .header(header::AUTHORIZATION, format!("Bearer {cto_bearer}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "name": "Local Python Stdio MCP",
                        "transport": "stdio",
                        "command": "python3",
                        "args": [script_path.to_string_lossy()],
                        "secrets": { "MCP_TEST_KEY": "ok-val" },
                        "timeout_ms": 5000
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(created.status(), StatusCode::CREATED);
    let server_id = body_json(created).await["server"]["id"]
        .as_str()
        .unwrap()
        .to_string();

    // 3. Test & discover over stdio
    let test_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri(format!("/api/mcp/servers/{server_id}/test"))
                .header(header::AUTHORIZATION, format!("Bearer {cto_bearer}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(test_res.status(), StatusCode::OK);
    let tb = body_json(test_res).await;
    assert_eq!(tb["result"]["ok"], true);
    assert_eq!(tb["result"]["tools_discovered"], 2);

    // 4. tools/call over stdio with injected secret
    let call_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri(format!("/api/mcp/servers/{server_id}/tools/echo_env/call"))
                .header(header::AUTHORIZATION, format!("Bearer {cto_bearer}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "arguments": { "msg": "hello-stdio" } }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(call_res.status(), StatusCode::OK);
    let cb = body_json(call_res).await;
    assert_eq!(cb["result"]["structuredContent"]["msg"], "hello-stdio");
    assert_eq!(cb["result"]["structuredContent"]["has_secret"], true);

    // 5. Cancellation over stdio writes `notifications/cancelled` and terminates child
    let inv_id = "inv-stdio-cancel-1";
    let app_for_call = app.clone();
    let cto_for_call = cto_bearer.clone();
    let sid_for_call = server_id.clone();
    let hang_task = tokio::spawn(async move {
        app_for_call
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(format!(
                        "/api/mcp/servers/{sid_for_call}/tools/hang_until_cancel/call"
                    ))
                    .header(header::AUTHORIZATION, format!("Bearer {cto_for_call}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({ "invocation_id": inv_id, "arguments": {} }).to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap()
    });

    tokio::time::sleep(Duration::from_millis(150)).await;
    let cancel_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri(format!("/api/mcp/invocations/{inv_id}/cancel"))
                .header(header::AUTHORIZATION, format!("Bearer {cto_bearer}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(cancel_res.status(), StatusCode::OK);

    let hang_res = hang_task.await.unwrap();
    assert_eq!(hang_res.status(), StatusCode::CONFLICT);

    let recorded = std::fs::read_to_string(&cancel_marker).unwrap_or_default();
    assert_eq!(recorded, inv_id);
}

#[tokio::test]
async fn test_external_mcp_endpoint_proxies_ai_skills_with_rbac() {
    // Local mock of ai-service `/internal/mcp` validating X-Standly-Internal-Token
    let mock_ai = Router::new().route(
        "/internal/mcp",
        post(|headers: HeaderMap, Json(body): Json<Value>| async move {
            let tok = headers
                .get("x-standly-internal-token")
                .and_then(|v| v.to_str().ok());
            if tok != Some("test-int") {
                return StatusCode::UNAUTHORIZED.into_response();
            }
            let method = body.get("method").and_then(|v| v.as_str()).unwrap_or("");
            let id = body.get("id").cloned().unwrap_or(Value::Null);
            match method {
                "initialize" => (
                    StatusCode::OK,
                    [("mcp-session-id", "ai-sess-1")],
                    Json(json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {
                            "protocolVersion": "2025-03-26",
                            "capabilities": { "tools": {} },
                            "serverInfo": { "name": "standly-ai-skills", "version": "1.0.0" }
                        }
                    })),
                )
                    .into_response(),
                "tools/list" => Json(json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": {
                        "tools": [{
                            "name": "standup-extraction",
                            "description": "Extract structured standup update",
                            "inputSchema": { "type": "object", "required": ["transcript", "employee_name"] }
                        }]
                    }
                }))
                .into_response(),
                "tools/call" => Json(json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": {
                        "content": [{ "type": "text", "text": "{\"ok\":true}" }],
                        "structuredContent": { "method": "rules", "ok": true },
                        "isError": false
                    }
                }))
                .into_response(),
                _ => StatusCode::ACCEPTED.into_response(),
            }
        }),
    );

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, mock_ai).await;
    });

    let dir = TempDir::new().unwrap();
    let (app, _state) = build_app(test_config(&dir, format!("http://{addr}"), vec![]))
        .await
        .unwrap();

    let cto_bearer = login_bearer(&app, "cto@technova.example", "exec-cto").await;
    let team_bearer = login_bearer(&app, "divya.rao@technova.example", "team-fe").await;

    // 1. Unauthenticated request rejected with 401
    let unauth = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/mcp")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(unauth.status(), StatusCode::UNAUTHORIZED);

    // 2. Authenticated external client discovers Standly skills
    let list_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/mcp")
                .header(header::AUTHORIZATION, format!("Bearer {cto_bearer}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {}})
                        .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(list_res.status(), StatusCode::OK);
    let lb = body_json(list_res).await;
    assert_eq!(lb["result"]["tools"][0]["name"], "standup-extraction");

    // 3. Caller without `skills:run` receives 403 on tools/call
    let forbidden = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/mcp")
                .header(header::AUTHORIZATION, format!("Bearer {team_bearer}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "jsonrpc": "2.0",
                        "id": 3,
                        "method": "tools/call",
                        "params": {
                            "name": "standup-extraction",
                            "arguments": { "transcript": "Done", "employee_name": "Divya" }
                        }
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(forbidden.status(), StatusCode::FORBIDDEN);

    // 4. Caller with `skills:run` executes built-in skill through /api/mcp
    let ok_exec = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/mcp")
                .header(header::AUTHORIZATION, format!("Bearer {cto_bearer}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "jsonrpc": "2.0",
                        "id": 4,
                        "method": "tools/call",
                        "params": {
                            "name": "standup-extraction",
                            "arguments": { "transcript": "Done", "employee_name": "Divya" }
                        }
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(ok_exec.status(), StatusCode::OK);
    let eb = body_json(ok_exec).await;
    assert_eq!(eb["result"]["structuredContent"]["ok"], true);
}
