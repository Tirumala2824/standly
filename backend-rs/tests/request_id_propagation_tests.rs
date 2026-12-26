use axum::{
    body::Body,
    extract::State,
    http::{header, HeaderMap, Method, Request, StatusCode},
    routing::get,
    Json, Router,
};
use serde_json::{json, Value};
use standly_api::build_app;
use standly_api::config::{Config, RunMode};
use standly_api::middleware::{observability_and_security_headers, REQUEST_ID_HEADER};
use std::io;
use std::sync::{Arc, Mutex};
use tempfile::TempDir;
use tokio::net::TcpListener;
use tower::ServiceExt;
use tracing_subscriber::{layer::SubscriberExt, EnvFilter};

type HeaderRecord = (String, Option<String>);

#[derive(Clone, Default)]
struct CapturedHeaders {
    records: Arc<Mutex<Vec<HeaderRecord>>>,
}

impl CapturedHeaders {
    fn record(&self, path: &str, headers: &HeaderMap) {
        let rid = headers
            .get(REQUEST_ID_HEADER)
            .and_then(|v| v.to_str().ok())
            .map(|s| s.to_string());
        self.records.lock().unwrap().push((path.to_string(), rid));
    }

    fn take(&self) -> Vec<(String, Option<String>)> {
        std::mem::take(&mut *self.records.lock().unwrap())
    }
}

async fn spawn_mock_ai_service() -> (String, CapturedHeaders) {
    let captured = CapturedHeaders::default();
    let app = Router::new()
        .route(
            "/health",
            get(
                |State(cap): State<CapturedHeaders>, headers: HeaderMap| async move {
                    cap.record("/health", &headers);
                    Json(json!({ "status": "ok" }))
                },
            ),
        )
        .route(
            "/internal/skills",
            get(
                |State(cap): State<CapturedHeaders>, headers: HeaderMap| async move {
                    cap.record("/internal/skills", &headers);
                    Json(json!([]))
                },
            ),
        )
        .route(
            "/internal/plugins",
            get(
                |State(cap): State<CapturedHeaders>, headers: HeaderMap| async move {
                    cap.record("/internal/plugins", &headers);
                    Json(json!({ "plugins": [] }))
                },
            ),
        )
        .with_state(captured.clone());

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    (format!("http://{addr}"), captured)
}

fn test_config(dir: &TempDir, ai_service_url: String) -> Config {
    Config {
        mode: RunMode::Demo,
        bind_addr: "127.0.0.1:0".into(),
        db_path: dir.path().join("test.db"),
        seeds_dir: std::path::PathBuf::from("../seeds"),
        ai_service_url,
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

async fn login_cookie(app: &Router) -> String {
    let req = Request::builder()
        .method(Method::POST)
        .uri("/api/auth/login")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({ "email": "cto@technova.example", "passcode": "exec-cto" }).to_string(),
        ))
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    for val in res.headers().get_all(header::SET_COOKIE) {
        let s = val.to_str().unwrap_or("");
        if let Some(rest) = s.strip_prefix("standly_session=") {
            return rest.split(';').next().unwrap().to_string();
        }
    }
    panic!("standly_session cookie missing");
}

#[tokio::test]
async fn propagates_request_id_to_ai_service_across_all_client_methods() {
    let (ai_url, captured) = spawn_mock_ai_service().await;
    let dir = TempDir::new().unwrap();
    let (app, _state) = build_app(test_config(&dir, ai_url)).await.unwrap();
    let session = login_cookie(&app).await;

    // 1. /api/skills (uses list_skills_with_context)
    let skills_rid = "req-e2e-skills-123";
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri("/api/skills")
                .header(header::COOKIE, format!("standly_session={session}"))
                .header(REQUEST_ID_HEADER, skills_rid)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(
        res.headers()
            .get(REQUEST_ID_HEADER)
            .and_then(|v| v.to_str().ok()),
        Some(skills_rid)
    );
    assert_eq!(
        captured.take(),
        vec![("/internal/skills".to_string(), Some(skills_rid.to_string()))]
    );

    // 2. /api/plugins (uses get_internal via task-local request ID propagation)
    let plugins_rid = "req-e2e-plugins-456";
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri("/api/plugins")
                .header(header::COOKIE, format!("standly_session={session}"))
                .header(REQUEST_ID_HEADER, plugins_rid)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(
        res.headers()
            .get(REQUEST_ID_HEADER)
            .and_then(|v| v.to_str().ok()),
        Some(plugins_rid)
    );
    assert_eq!(
        captured.take(),
        vec![(
            "/internal/plugins".to_string(),
            Some(plugins_rid.to_string())
        )]
    );

    // 3. /api/ready (uses health_check via task-local request ID propagation)
    let ready_rid = "req-e2e-ready-789";
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri("/api/ready")
                .header(REQUEST_ID_HEADER, ready_rid)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(
        captured.take(),
        vec![("/health".to_string(), Some(ready_rid.to_string()))]
    );
}

#[derive(Clone, Default)]
struct BufWriter(Arc<Mutex<Vec<u8>>>);

impl io::Write for BufWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[tokio::test]
async fn attaches_request_id_to_tracing_span_for_nested_handler_logs() {
    let logs = BufWriter::default();
    let logs_reader = logs.clone();
    let subscriber = tracing_subscriber::registry()
        .with(EnvFilter::new("info"))
        .with(
            tracing_subscriber::fmt::layer()
                .with_ansi(false)
                .with_writer(move || logs.clone()),
        );
    let _guard = tracing::subscriber::set_default(subscriber);

    let router = Router::new()
        .route(
            "/nested",
            get(|| async {
                tracing::info!("nested_handler_event");
                Json(Value::from("ok"))
            }),
        )
        .layer(axum::middleware::from_fn(
            observability_and_security_headers,
        ));

    let rid = "req-span-trace-999";
    let res = router
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri("/nested")
                .header(REQUEST_ID_HEADER, rid)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    let output = String::from_utf8(logs_reader.0.lock().unwrap().clone()).unwrap();
    let nested_line = output
        .lines()
        .find(|line| line.contains("nested_handler_event"))
        .expect("expected nested_handler_event log line");
    assert!(
        nested_line.contains(rid),
        "expected nested handler log to carry request_id {rid} from tracing::Span, got: {nested_line}"
    );
}
