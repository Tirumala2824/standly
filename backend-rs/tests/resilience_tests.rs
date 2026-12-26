use axum::{
    body::Body,
    http::{header, Method, Request, StatusCode},
    routing::get,
    Json, Router,
};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use standly_api::ai_client::{AiClientConfig, AiServiceClient};
use standly_api::build_app;
use standly_api::config::{Config, RunMode};
use standly_domain::{AppError, SkillExecuteRequest};
use std::collections::HashMap;
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};
use std::time::{Duration, Instant};
use tempfile::TempDir;
use tokio::net::TcpListener;
use tower::ServiceExt;

fn resilience_config(dir: &TempDir, ai_url: String) -> Config {
    Config {
        mode: RunMode::Local,
        bind_addr: "127.0.0.1:0".into(),
        db_path: dir.path().join("resilience.db"),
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
        mcp_default_timeout_ms: 5_000,
        mcp_max_timeout_ms: 30_000,
        mcp_stdio_max_memory_mb: 256,
        mcp_require_approval_writes: true,
        request_timeout_secs: 1,
        max_body_bytes: 512,
        max_large_body_bytes: 2048,
        ai_connect_timeout_ms: 500,
        ai_request_timeout_ms: 500,
        ai_max_retries: 1,
        ai_cb_failure_threshold: 2,
        ai_cb_open_secs: 30,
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
    panic!("missing standly_session cookie");
}

#[tokio::test]
async fn per_route_body_limits_enforce_413_with_json_envelope() {
    let dir = TempDir::new().unwrap();
    let cfg = resilience_config(&dir, "http://127.0.0.1:19999".into());
    let (app, _state) = build_app(cfg).await.unwrap();

    // Standard route (/api/auth/login) has 512-byte cap
    let oversized_login = json!({
        "email": "cto@standly.demo",
        "passcode": "x".repeat(800),
    })
    .to_string();
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/auth/login")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(oversized_login))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::PAYLOAD_TOO_LARGE);
    let body = body_json(res).await;
    assert_eq!(body["code"], "payload_too_large");
    assert_eq!(body["detail"], "Request body too large");

    // Large payload route (/api/webhooks/bolna) allows > 512 bytes (up to 2048)
    let medium_webhook = json!({ "pad": "y".repeat(900) }).to_string();
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/webhooks/bolna")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(medium_webhook))
                .unwrap(),
        )
        .await
        .unwrap();
    // Fails auth (401), NOT 413 — proving it passed the larger body limit
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);

    // Large payload route rejects > 2048 bytes with 413
    let huge_webhook = json!({ "pad": "y".repeat(2500) }).to_string();
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/webhooks/bolna")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(huge_webhook))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::PAYLOAD_TOO_LARGE);
    let body = body_json(res).await;
    assert_eq!(body["code"], "payload_too_large");
}

#[tokio::test]
async fn catch_panic_and_timeout_layers_return_clean_json_errors() {
    use axum::middleware as axum_mw;
    use standly_api::error::ErrorEnvelope;
    use standly_api::middleware::observability_and_security_headers;
    use std::any::Any;
    use tower_http::{catch_panic::CatchPanicLayer, timeout::TimeoutLayer};

    fn test_panic_handler(_err: Box<dyn Any + Send + 'static>) -> axum::response::Response {
        axum::response::IntoResponse::into_response((
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorEnvelope {
                detail: "Internal server error".into(),
                code: "internal_error".into(),
            }),
        ))
    }

    let app = Router::new()
        .route(
            "/panic",
            get(|| async {
                panic!("secret internal stack info: db_pass=hunter2");
                #[allow(unreachable_code)]
                StatusCode::OK
            }),
        )
        .route(
            "/slow",
            get(|| async {
                tokio::time::sleep(Duration::from_millis(300)).await;
                StatusCode::OK
            }),
        )
        .layer(TimeoutLayer::new(Duration::from_millis(60)))
        .layer(CatchPanicLayer::custom(test_panic_handler))
        .layer(axum_mw::from_fn(observability_and_security_headers));

    // Panicking route returns 500 JSON without leaking panic payload
    let panic_res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/panic")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(panic_res.status(), StatusCode::INTERNAL_SERVER_ERROR);
    let panic_body = body_json(panic_res).await;
    assert_eq!(panic_body["code"], "internal_error");
    assert_eq!(panic_body["detail"], "Internal server error");
    assert!(!panic_body.to_string().contains("hunter2"));

    // Slow route returns 408 JSON within timeout
    let started = Instant::now();
    let slow_res = app
        .oneshot(Request::builder().uri("/slow").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(slow_res.status(), StatusCode::REQUEST_TIMEOUT);
    assert!(started.elapsed() < Duration::from_millis(250));
    let slow_body = body_json(slow_res).await;
    assert_eq!(slow_body["code"], "request_timeout");
    assert_eq!(slow_body["detail"], "Request timed out");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn concurrent_logins_offload_hashing_while_health_stays_responsive() {
    let dir = TempDir::new().unwrap();
    let mut cfg = resilience_config(&dir, "http://127.0.0.1:19999".into());
    cfg.request_timeout_secs = 25;
    cfg.max_body_bytes = 256 * 1024;
    let (app, _state) = build_app(cfg).await.unwrap();

    let mut login_handles = Vec::new();
    for _ in 0..4 {
        let app_clone = app.clone();
        login_handles.push(tokio::spawn(async move {
            let res = app_clone
                .oneshot(
                    Request::builder()
                        .method(Method::POST)
                        .uri("/api/auth/login")
                        .header(header::CONTENT_TYPE, "application/json")
                        .body(Body::from(
                            json!({ "email": "cto@technova.example", "passcode": "exec-cto" })
                                .to_string(),
                        ))
                        .unwrap(),
                )
                .await
                .unwrap();
            res.status()
        }));
    }

    // Issue concurrent /health checks while logins are executing Argon2id on blocking threads
    let mut health_handles = Vec::new();
    for _ in 0..4 {
        let app_clone = app.clone();
        health_handles.push(tokio::spawn(async move {
            let res = app_clone
                .oneshot(
                    Request::builder()
                        .uri("/api/health")
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            res.status()
        }));
    }

    for h in health_handles {
        assert_eq!(h.await.unwrap(), StatusCode::OK);
    }
    for h in login_handles {
        assert_eq!(h.await.unwrap(), StatusCode::OK);
    }
}

#[tokio::test]
async fn ai_client_retries_safe_gets_does_not_retry_posts_and_trips_circuit_breaker() {
    let get_hits = Arc::new(AtomicUsize::new(0));
    let post_hits = Arc::new(AtomicUsize::new(0));
    let get_hits_clone = get_hits.clone();
    let post_hits_clone = post_hits.clone();

    let mock_ai = Router::new()
        .route(
            "/internal/skills",
            get(move || {
                let hits = get_hits_clone.fetch_add(1, Ordering::SeqCst);
                async move {
                    if hits == 0 {
                        (
                            StatusCode::SERVICE_UNAVAILABLE,
                            Json(json!({ "detail": "transient" })),
                        )
                    } else {
                        (StatusCode::OK, Json(json!([])))
                    }
                }
            }),
        )
        .route(
            "/internal/skills/dependency-detection/execute",
            axum::routing::post(move || {
                post_hits_clone.fetch_add(1, Ordering::SeqCst);
                async {
                    (
                        StatusCode::INTERNAL_SERVER_ERROR,
                        Json(json!({ "detail": "internal crash" })),
                    )
                }
            }),
        );

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, mock_ai).await.unwrap();
    });

    let client = AiServiceClient::with_config(
        format!("http://{addr}"),
        "test-int".into(),
        AiClientConfig {
            connect_timeout: Duration::from_millis(500),
            request_timeout: Duration::from_millis(500),
            max_retries: 2,
            cb_failure_threshold: 2,
            cb_open_duration: Duration::from_millis(200),
        },
    );

    // 1. Safe GET retries once on 503 and succeeds on 2nd attempt
    let skills = client.list_skills().await.unwrap();
    assert!(skills.is_empty());
    assert_eq!(get_hits.load(Ordering::SeqCst), 2);
    assert!(!client.is_circuit_open());

    // 2. Non-idempotent POST does NOT retry (1 hit per call) and trips circuit breaker after 2 failures
    let req = SkillExecuteRequest {
        input: HashMap::new(),
        config: None,
        context: None,
    };
    let err1 = client
        .execute_skill("dependency-detection", &req)
        .await
        .unwrap_err();
    assert!(matches!(err1, AppError::BadGateway(_)));
    assert_eq!(post_hits.load(Ordering::SeqCst), 1);
    assert!(!client.is_circuit_open());

    let err2 = client
        .execute_skill("dependency-detection", &req)
        .await
        .unwrap_err();
    assert!(matches!(err2, AppError::BadGateway(_)));
    assert_eq!(post_hits.load(Ordering::SeqCst), 2);
    assert!(client.is_circuit_open());

    // 3. Subsequent call fast-fails immediately with ServiceUnavailable without hitting upstream
    let err3 = client
        .execute_skill("dependency-detection", &req)
        .await
        .unwrap_err();
    assert!(matches!(err3, AppError::ServiceUnavailable(_)));
    assert_eq!(post_hits.load(Ordering::SeqCst), 2);

    // 4. After cooldown, half-open probe succeeds and closes circuit breaker
    tokio::time::sleep(Duration::from_millis(220)).await;
    let skills_after = client.list_skills().await.unwrap();
    assert!(skills_after.is_empty());
    assert!(!client.is_circuit_open());
}

#[tokio::test]
async fn ai_gateway_sanitizes_transport_errors_and_fast_fails_503_when_circuit_open() {
    let dir = TempDir::new().unwrap();
    // Bind and immediately drop a port so connections are refused reliably without hanging
    let tmp_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let dead_addr = tmp_listener.local_addr().unwrap();
    drop(tmp_listener);

    let dead_url = format!("http://{dead_addr}");
    let mut cfg = resilience_config(&dir, dead_url.clone());
    cfg.request_timeout_secs = 25;
    cfg.max_body_bytes = 256 * 1024;
    cfg.ai_max_retries = 0;
    cfg.ai_cb_failure_threshold = 2;
    let (app, state) = build_app(cfg).await.unwrap();
    let token = login_bearer(&app, "cto@technova.example", "exec-cto").await;

    // First 2 failures return sanitized 502 without leaking internal URL or reqwest error text
    for _ in 0..2 {
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/skills/dependency-detection")
                    .header(header::AUTHORIZATION, format!("Bearer {token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::BAD_GATEWAY);
        let body = body_json(res).await;
        let body_str = body.to_string();
        assert!(!body_str.contains(&dead_url));
        assert!(!body_str.contains(&dead_addr.to_string()));
        assert!(!body_str.contains("reqwest"));
        assert_eq!(body["detail"], "AI service unreachable");
    }

    assert!(state.ai.is_circuit_open());

    // 3rd call fast-fails with HTTP 503 Service Unavailable
    let started = Instant::now();
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/skills/dependency-detection")
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert!(started.elapsed() < Duration::from_millis(100));
    let body = body_json(res).await;
    assert_eq!(body["code"], "service_unavailable");
    assert!(!body.to_string().contains(&dead_url));
}
