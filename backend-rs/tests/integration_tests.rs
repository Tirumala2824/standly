use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use standly_api::auth::password::{hash_passcode, verify_passcode, VerifyOutcome};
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

fn extract_cookies(
    res: &axum::response::Response,
) -> (Option<String>, Option<String>, Vec<String>) {
    let mut session_cookie = None;
    let mut csrf_cookie = None;
    let mut raw_headers = Vec::new();
    for val in res.headers().get_all(header::SET_COOKIE) {
        let s = val.to_str().unwrap_or("").to_string();
        if let Some(rest) = s.strip_prefix("standly_session=") {
            session_cookie = rest.split(';').next().map(|v| v.to_string());
        }
        if let Some(rest) = s.strip_prefix("standly_csrf=") {
            csrf_cookie = rest.split(';').next().map(|v| v.to_string());
        }
        raw_headers.push(s);
    }
    (session_cookie, csrf_cookie, raw_headers)
}

async fn login_as(
    app: &axum::Router,
    email: &str,
    passcode: &str,
) -> (String, String, String, Vec<String>) {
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
    let (session_cookie, csrf_cookie, raw_headers) = extract_cookies(&res);
    let session = session_cookie.expect("standly_session cookie");
    let csrf = csrf_cookie.expect("standly_csrf cookie");
    (session.clone(), session, csrf, raw_headers)
}

#[tokio::test]
async fn test_health_readiness_and_security_headers() {
    let dir = TempDir::new().unwrap();
    let (app, _state) = build_app(test_config(&dir, RunMode::Local)).await.unwrap();

    let req = Request::builder()
        .uri("/api/health")
        .header("x-request-id", "req-test-42")
        .body(Body::empty())
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(res.headers().get("x-request-id").unwrap(), "req-test-42");
    assert_eq!(
        res.headers().get("x-content-type-options").unwrap(),
        "nosniff"
    );
    assert_eq!(res.headers().get("x-frame-options").unwrap(), "DENY");
    assert!(res.headers().get("referrer-policy").is_some());
    assert!(res.headers().get("content-security-policy").is_some());
    let body = body_json(res).await;
    assert_eq!(body["status"], "ok");

    let ready_res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/ready")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    // AI service is not running in unit test, so /api/ready reports 503 degraded with DB ok
    assert_eq!(ready_res.status(), StatusCode::SERVICE_UNAVAILABLE);
    let ready_body = body_json(ready_res).await;
    assert_eq!(ready_body["checks"]["database"], "ok");
    assert_eq!(ready_body["checks"]["ai_service"], "unreachable");
}

#[tokio::test]
async fn test_production_config_guard_and_no_demo_seed() {
    let dir = TempDir::new().unwrap();
    let cfg = test_config(&dir, RunMode::Production);

    assert!(cfg
        .validate_production(
            None,
            Some("valid-webhook-val"),
            Some("valid-internal-val"),
            Some(&"c".repeat(32)),
        )
        .is_err());
    assert!(cfg
        .validate_production(
            Some(&"a".repeat(32)),
            None,
            Some("valid-internal-val"),
            Some(&"c".repeat(32)),
        )
        .is_err());
    assert!(cfg
        .validate_production(
            Some(&"a".repeat(32)),
            Some("valid-webhook-val"),
            None,
            Some(&"c".repeat(32)),
        )
        .is_err());
    assert!(cfg
        .validate_production(
            Some(&"a".repeat(32)),
            Some("valid-webhook-val"),
            Some("valid-internal-val"),
            None,
        )
        .is_err());
    assert!(cfg
        .validate_production(
            Some(&"a".repeat(32)),
            Some("valid-webhook-val"),
            Some("valid-internal-val"),
            Some(&"c".repeat(32)),
        )
        .is_ok());

    let (_app, state) = build_app(cfg).await.unwrap();
    let user_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM auth_accounts")
        .fetch_one(&state.pool)
        .await
        .unwrap();
    assert_eq!(
        user_count, 0,
        "production mode must never seed demo accounts"
    );
}

#[tokio::test]
async fn test_argon2id_and_legacy_scrypt_upgrade() {
    let hashed = hash_passcode("StandlyPass99!").unwrap();
    assert!(hashed.starts_with("$argon2id$"));
    assert_eq!(
        verify_passcode("StandlyPass99!", &hashed),
        VerifyOutcome::Valid
    );
    assert_eq!(verify_passcode("wrong", &hashed), VerifyOutcome::Invalid);

    use scrypt::{scrypt, Params};
    let salt_str = "0123456789abcdef0123456789abcdef";
    let params = Params::new(14, 8, 1, 32).unwrap();
    let mut out = [0u8; 32];
    scrypt(b"legacy-pass-123", salt_str.as_bytes(), &params, &mut out).unwrap();
    let legacy_hash = format!("{salt_str}:{}", hex::encode(out));

    assert_eq!(
        verify_passcode("legacy-pass-123", &legacy_hash),
        VerifyOutcome::ValidNeedsRehash
    );

    let dir = TempDir::new().unwrap();
    let (app, state) = build_app(test_config(&dir, RunMode::Local)).await.unwrap();
    sqlx::query(
        "INSERT INTO auth_accounts (id, name, email, title, team, role_id, passcode_hash, active, source)
         VALUES ('acc-legacy', 'Legacy User', 'legacy@technova.example', 'Engineer', 'Platform', 'team', ?, 1, 'custom')",
    )
    .bind(&legacy_hash)
    .execute(&state.pool)
    .await
    .unwrap();

    let (_token, _, _, _) = login_as(&app, "legacy@technova.example", "legacy-pass-123").await;
    let upgraded_hash: String = sqlx::query_scalar(
        "SELECT passcode_hash FROM auth_accounts WHERE email = 'legacy@technova.example'",
    )
    .fetch_one(&state.pool)
    .await
    .unwrap();
    assert!(
        upgraded_hash.starts_with("$argon2id$"),
        "legacy scrypt hash should be transparently upgraded to Argon2id on login"
    );
}

#[tokio::test]
async fn test_csrf_protection_and_cookie_attributes() {
    let dir = TempDir::new().unwrap();
    let (app, _state) = build_app(test_config(&dir, RunMode::Local)).await.unwrap();

    let (_bearer, session_cookie, csrf_cookie, raw_headers) =
        login_as(&app, "cto@technova.example", "exec-cto").await;

    let session_hdr = raw_headers
        .iter()
        .find(|h| h.starts_with("standly_session="))
        .expect("session cookie header");
    assert!(
        session_hdr.contains("HttpOnly"),
        "session cookie must be HttpOnly"
    );
    assert!(
        session_hdr.contains("SameSite=Lax"),
        "session cookie must be SameSite=Lax"
    );

    // Mutating request with session cookie but WITHOUT X-CSRF-Token must fail with 403
    let req_no_csrf = Request::builder()
        .method(Method::POST)
        .uri("/api/auth/logout")
        .header(
            header::COOKIE,
            format!("standly_session={session_cookie}; standly_csrf={csrf_cookie}"),
        )
        .body(Body::empty())
        .unwrap();
    let res = app.clone().oneshot(req_no_csrf).await.unwrap();
    assert_eq!(res.status(), StatusCode::FORBIDDEN);

    // Same request WITH matching X-CSRF-Token succeeds
    let req_with_csrf = Request::builder()
        .method(Method::POST)
        .uri("/api/auth/logout")
        .header(
            header::COOKIE,
            format!("standly_session={session_cookie}; standly_csrf={csrf_cookie}"),
        )
        .header("x-csrf-token", &csrf_cookie)
        .body(Body::empty())
        .unwrap();
    let res = app.clone().oneshot(req_with_csrf).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
}

#[tokio::test]
async fn test_session_lifecycle_revocation_and_passcode_change() {
    let dir = TempDir::new().unwrap();
    let (app, _state) = build_app(test_config(&dir, RunMode::Local)).await.unwrap();

    let (token1, _, _, _) = login_as(&app, "cto@technova.example", "exec-cto").await;
    let (token2, _, _, _) = login_as(&app, "cto@technova.example", "exec-cto").await;

    // List active sessions -> should have 2
    let list_res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/auth/sessions")
                .header(header::AUTHORIZATION, format!("Bearer {token1}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(list_res.status(), StatusCode::OK);
    let list_body = body_json(list_res).await;
    let sessions = list_body["sessions"].as_array().unwrap();
    assert_eq!(sessions.len(), 2);

    let other_id = sessions
        .iter()
        .find(|s| !s["is_current"].as_bool().unwrap_or(false))
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();

    let revoke_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::DELETE)
                .uri(format!("/api/auth/sessions/{other_id}"))
                .header(header::AUTHORIZATION, format!("Bearer {token1}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(revoke_res.status(), StatusCode::OK);

    // token2 must now be unauthorized
    let me_res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/auth/me")
                .header(header::AUTHORIZATION, format!("Bearer {token2}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(me_res.status(), StatusCode::UNAUTHORIZED);

    // Change passcode via token1
    let change_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/auth/change-passcode")
                .header(header::AUTHORIZATION, format!("Bearer {token1}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "current_passcode": "exec-cto",
                        "new_passcode": "NewSecurePass2026!"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(change_res.status(), StatusCode::OK);

    let (_token3, _, _, _) = login_as(&app, "cto@technova.example", "NewSecurePass2026!").await;
}

#[tokio::test]
async fn test_login_rate_limiting() {
    let dir = TempDir::new().unwrap();
    let mut cfg = test_config(&dir, RunMode::Local);
    cfg.login_rate_limit_per_min = 3;
    let (app, _state) = build_app(cfg).await.unwrap();

    for i in 0..4 {
        let req = Request::builder()
            .method(Method::POST)
            .uri("/api/auth/login")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                json!({ "email": "cto@technova.example", "passcode": "wrong-pass" }).to_string(),
            ))
            .unwrap();
        let res = app.clone().oneshot(req).await.unwrap();
        if i < 3 {
            assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
        } else {
            assert_eq!(res.status(), StatusCode::TOO_MANY_REQUESTS);
            assert!(res.headers().get("retry-after").is_some());
        }
    }
}

#[tokio::test]
async fn test_account_management_and_rbac_enforcement() {
    let dir = TempDir::new().unwrap();
    let (app, _state) = build_app(test_config(&dir, RunMode::Local)).await.unwrap();

    let (cto_token, _, _, _) = login_as(&app, "cto@technova.example", "exec-cto").await;
    let (eng_token, _, _, _) = login_as(&app, "divya.rao@technova.example", "team-fe").await;

    // Engineer cannot create accounts -> 403
    let forbid_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/accounts")
                .header(header::AUTHORIZATION, format!("Bearer {eng_token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "name": "Nope User",
                        "email": "nope@technova.example",
                        "title": "Engineer",
                        "team": "Platform",
                        "roleId": "team",
                        "passcode": "Password123!"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(forbid_res.status(), StatusCode::FORBIDDEN);

    // CTO creates a new account
    let create_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/accounts")
                .header(header::AUTHORIZATION, format!("Bearer {cto_token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "name": "New Lead",
                        "email": "new.lead@technova.example",
                        "title": "Tech Lead",
                        "team": "Backend Development",
                        "roleId": "team_lead",
                        "passcode": "LeadPass2026!"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(create_res.status(), StatusCode::CREATED);
    let created = body_json(create_res).await;
    let acct_id = created["account"]["id"]
        .as_str()
        .or_else(|| created["id"].as_str())
        .unwrap()
        .to_string();

    // New lead logs in
    let (lead_token, _, _, _) = login_as(&app, "new.lead@technova.example", "LeadPass2026!").await;

    // CTO deactivates new_lead -> revokes active sessions
    let deact_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::DELETE)
                .uri(format!("/api/accounts/{acct_id}"))
                .header(header::AUTHORIZATION, format!("Bearer {cto_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(deact_res.status(), StatusCode::OK);

    // Deactivated user's session is immediately rejected
    let check_res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/auth/me")
                .header(header::AUTHORIZATION, format!("Bearer {lead_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(check_res.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn test_connectors_crud_secret_masking_and_mock_test() {
    let dir = TempDir::new().unwrap();
    let (app, _state) = build_app(test_config(&dir, RunMode::Local)).await.unwrap();
    let (cto_token, _, _, _) = login_as(&app, "cto@technova.example", "exec-cto").await;

    let cat_res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/connectors/catalog")
                .header(header::AUTHORIZATION, format!("Bearer {cto_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(cat_res.status(), StatusCode::OK);
    let cat_body = body_json(cat_res).await;
    let kinds: Vec<&str> = cat_body["catalog"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["kind"].as_str().unwrap())
        .collect();
    assert!(kinds.contains(&"bolna"));
    assert!(kinds.contains(&"slack"));
    assert!(kinds.contains(&"github"));
    assert!(kinds.contains(&"linear_jira"));
    assert!(kinds.contains(&"webhook"));

    let create_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/connectors")
                .header(header::AUTHORIZATION, format!("Bearer {cto_token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "kind": "slack",
                        "name": "Engineering Briefs",
                        "enabled": true,
                        "config": { "channel": "#standly-briefs" },
                        "secrets": { "webhook_url": "mock://slack-ok" }
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(create_res.status(), StatusCode::CREATED);
    let created = body_json(create_res).await;
    let conn = if created.get("connector").is_some() {
        &created["connector"]
    } else {
        &created
    };
    let conn_id = conn["id"].as_str().unwrap().to_string();

    let masked_url = conn["secrets"]["webhook_url"].as_str().unwrap();
    assert!(
        !masked_url.contains("mock://"),
        "secret must be masked: {masked_url}"
    );

    let test_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri(format!("/api/connectors/{conn_id}/test"))
                .header(header::AUTHORIZATION, format!("Bearer {cto_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(test_res.status(), StatusCode::OK);
    let test_body = body_json(test_res).await;
    assert_eq!(test_body["result"]["ok"], true);

    let del_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::DELETE)
                .uri(format!("/api/connectors/{conn_id}"))
                .header(header::AUTHORIZATION, format!("Bearer {cto_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(del_res.status(), StatusCode::OK);
}

#[tokio::test]
async fn test_bolna_webhook_auth_and_idempotency() {
    let dir = TempDir::new().unwrap();
    let (app, _state) = build_app(test_config(&dir, RunMode::Local)).await.unwrap();

    let payload = json!({
        "execution_id": "exec-test-100",
        "status": "completed",
        "transcript": "Finished the API migration yesterday. Working on tests today."
    });

    // Wrong secret -> 401
    let bad_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/webhooks/bolna")
                .header(header::CONTENT_TYPE, "application/json")
                .header("x-standly-webhook-secret", "wrong-secret")
                .body(Body::from(payload.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(bad_res.status(), StatusCode::UNAUTHORIZED);

    // Correct secret -> 200
    let ok_res = app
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
    assert_eq!(ok_res.status(), StatusCode::OK);
    let body1 = body_json(ok_res).await;
    assert_ne!(body1["result"], "duplicate");

    // Duplicate delivery -> idempotent
    let dup_res = app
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
    assert_eq!(dup_res.status(), StatusCode::OK);
    let body2 = body_json(dup_res).await;
    assert_eq!(body2["result"], "duplicate");
}

#[tokio::test]
async fn test_promise_state_enforces_rbac_scope() {
    let dir = TempDir::new().unwrap();
    let (app, state) = build_app(test_config(&dir, RunMode::Local)).await.unwrap();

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
    let fe_dev_1: i64 = sqlx::query(
        "INSERT INTO employees (team_id, name, phone, consent, role)
         VALUES (1, 'Divya Rao', '+91-91000-0003', 1, 'Frontend Developer · Frontend Development')",
    )
    .execute(&state.pool)
    .await
    .unwrap()
    .last_insert_rowid();
    let fe_dev_2: i64 = sqlx::query(
        "INSERT INTO employees (team_id, name, phone, consent, role)
         VALUES (1, 'Sneha Iyer', '+91-91000-0004', 1, 'Senior React Developer · Frontend Development')",
    )
    .execute(&state.pool)
    .await
    .unwrap()
    .last_insert_rowid();

    let fe_promise_id: i64 = sqlx::query(
        "INSERT INTO promises (owner_id, beneficiary_id, subject, due_date, due_time, quote, state, created_date)
         VALUES (?, ?, 'design tokens', '2026-12-18', '17:00', 'Will share tokens', 'open', '2026-12-18')",
    )
    .bind(fe_dev_1)
    .bind(fe_dev_2)
    .execute(&state.pool)
    .await
    .unwrap()
    .last_insert_rowid();

    let be_promise_id: i64 = sqlx::query(
        "INSERT INTO promises (owner_id, beneficiary_id, subject, due_date, due_time, quote, state, created_date)
         VALUES (?, ?, 'payments API', '2026-12-18', '16:00', 'Will share API', 'open', '2026-12-18')",
    )
    .bind(be_dev)
    .bind(be_lead)
    .execute(&state.pool)
    .await
    .unwrap()
    .last_insert_rowid();

    let cross_team_promise_id: i64 = sqlx::query(
        "INSERT INTO promises (owner_id, beneficiary_id, subject, due_date, due_time, quote, state, created_date)
         VALUES (?, ?, 'API contract', '2026-12-18', '18:00', 'Will send contract', 'open', '2026-12-18')",
    )
    .bind(fe_dev_1)
    .bind(be_dev)
    .execute(&state.pool)
    .await
    .unwrap()
    .last_insert_rowid();

    let (lead_token, _, _, _) = login_as(&app, "rahul.sharma@technova.example", "lead-be").await;
    let (mgr_token, _, _, _) = login_as(&app, "em.platform@technova.example", "mgr-eng").await;

    // Backend team_lead cannot cancel out-of-scope Frontend promise -> 404 and DB unchanged
    let out_of_scope_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri(format!("/api/promises/{fe_promise_id}/state"))
                .header(header::AUTHORIZATION, format!("Bearer {lead_token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({ "state": "cancelled" }).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(out_of_scope_res.status(), StatusCode::NOT_FOUND);
    let out_body = body_json(out_of_scope_res).await;
    assert_eq!(out_body["detail"], "promise not found");

    // Nonexistent promise ID returns identical 404 to prevent ID enumeration
    let missing_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/promises/999999/state")
                .header(header::AUTHORIZATION, format!("Bearer {lead_token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({ "state": "cancelled" }).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(missing_res.status(), StatusCode::NOT_FOUND);
    let missing_body = body_json(missing_res).await;
    assert_eq!(missing_body["detail"], "promise not found");

    let fe_state: String = sqlx::query_scalar("SELECT state FROM promises WHERE id = ?")
        .bind(fe_promise_id)
        .fetch_one(&state.pool)
        .await
        .unwrap();
    assert_eq!(fe_state, "open");

    // In-scope Backend promise succeeds with 200
    let in_scope_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri(format!("/api/promises/{be_promise_id}/state"))
                .header(header::AUTHORIZATION, format!("Bearer {lead_token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({ "state": "delivered" }).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(in_scope_res.status(), StatusCode::OK);
    let in_scope_body = body_json(in_scope_res).await;
    assert_eq!(
        in_scope_body,
        json!({ "id": be_promise_id, "state": "delivered" })
    );

    // Cross-team promise (beneficiary in Backend) succeeds with 200
    let cross_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri(format!("/api/promises/{cross_team_promise_id}/state"))
                .header(header::AUTHORIZATION, format!("Bearer {lead_token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({ "state": "delivered" }).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(cross_res.status(), StatusCode::OK);
    let cross_body = body_json(cross_res).await;
    assert_eq!(
        cross_body,
        json!({ "id": cross_team_promise_id, "state": "delivered" })
    );

    // Org-wide manager can update Frontend promise with 200
    let mgr_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri(format!("/api/promises/{fe_promise_id}/state"))
                .header(header::AUTHORIZATION, format!("Bearer {mgr_token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({ "state": "cancelled" }).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(mgr_res.status(), StatusCode::OK);
    let mgr_body = body_json(mgr_res).await;
    assert_eq!(
        mgr_body,
        json!({ "id": fe_promise_id, "state": "cancelled" })
    );
}

#[tokio::test]
async fn test_ai_service_unreachable_fallbacks() {
    let dir = TempDir::new().unwrap();
    // Demo mode enables /api/demo/simulate-call and seeds employees while ai_service_url points to unreachable port 19999.
    let (app, state) = build_app(test_config(&dir, RunMode::Demo)).await.unwrap();
    let (cto_token, _, _, _) = login_as(&app, "cto@technova.example", "exec-cto").await;

    // 1. /api/dependencies/graph falls back to an empty graph payload
    let graph_res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/dependencies/graph?as_of=2026-12-18")
                .header(header::AUTHORIZATION, format!("Bearer {cto_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(graph_res.status(), StatusCode::OK);
    let graph_body = body_json(graph_res).await;
    assert_eq!(graph_body["as_of"], "2026-12-18");
    assert_eq!(graph_body["nodes"], json!([]));
    assert_eq!(graph_body["edges"], json!([]));
    assert_eq!(graph_body["promises"], json!([]));

    // 2. /api/reports/daily.md falls back to plain advisory Markdown
    let md_res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/reports/daily.md?date=2026-12-18")
                .header(header::AUTHORIZATION, format!("Bearer {cto_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(md_res.status(), StatusCode::OK);
    let md_bytes = md_res.into_body().collect().await.unwrap().to_bytes();
    let md_text = String::from_utf8(md_bytes.to_vec()).unwrap();
    assert!(md_text.contains("# Standly daily brief · 2026-12-18"));
    assert!(md_text.contains("Advisory only."));

    // 3. /api/voice/query falls back cleanly with rust-fallback
    let voice_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/voice/query")
                .header(header::AUTHORIZATION, format!("Bearer {cto_token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "question": "Who is blocked today?", "date": "2026-12-18" })
                        .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(voice_res.status(), StatusCode::OK);
    let voice_body = body_json(voice_res).await;
    assert_eq!(voice_body["handledBy"], "rust-fallback");
    assert_eq!(voice_body["grounded"], false);

    // 4. /api/demo/simulate-call falls back to redacted transcript extraction
    let emp_id: i64 = sqlx::query_scalar("SELECT id FROM employees LIMIT 1")
        .fetch_one(&state.pool)
        .await
        .unwrap();
    let sim_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/demo/simulate-call")
                .header(header::AUTHORIZATION, format!("Bearer {cto_token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "employee_id": emp_id,
                        "transcript": ["Yesterday I finished the auth cleanup.", "Today I will add logging."]
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(sim_res.status(), StatusCode::CREATED);
    let sim_body = body_json(sim_res).await;
    assert_eq!(sim_body["source"], "simulated");
    let sim_update_id = sim_body["update_id"].as_i64().unwrap();
    let sim_method: String =
        sqlx::query_scalar("SELECT extraction_method FROM updates WHERE id = ?")
            .bind(sim_update_id)
            .fetch_one(&state.pool)
            .await
            .unwrap();
    assert_eq!(sim_method, "simulated");

    // 5. /api/webhooks/bolna for a tracked call falls back when ai-service is unreachable
    sqlx::query(
        "INSERT INTO calls (employee_id, execution_id, status, provider_status, source, call_date, processing_status)
         VALUES (?, 'exec-fallback-1', 'in_progress', 'in_progress', 'live', '2026-12-18', 'pending')",
    )
    .bind(emp_id)
    .execute(&state.pool)
    .await
    .unwrap();

    let wh_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/webhooks/bolna")
                .header(header::CONTENT_TYPE, "application/json")
                .header("x-standly-webhook-secret", "wh-check-val-12345")
                .body(Body::from(
                    json!({
                        "execution_id": "exec-fallback-1",
                        "status": "completed",
                        "transcript": "Finished API refactor yesterday. Writing tests today."
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(wh_res.status(), StatusCode::OK);
    let wh_body = body_json(wh_res).await;
    assert_eq!(wh_body["result"], "processed");
    let method: String = sqlx::query_scalar(
        "SELECT extraction_method FROM updates u JOIN calls c ON c.id = u.call_id WHERE c.execution_id = 'exec-fallback-1'",
    )
    .fetch_one(&state.pool)
    .await
    .unwrap();
    assert_eq!(method, "fallback");
}

#[tokio::test]
async fn test_corrupt_connector_ciphertext_does_not_panic() {
    let dir = TempDir::new().unwrap();
    let (app, state) = build_app(test_config(&dir, RunMode::Local)).await.unwrap();
    let (cto_token, _, _, _) = login_as(&app, "cto@technova.example", "exec-cto").await;

    sqlx::query(
        "INSERT INTO connectors (id, kind, name, enabled, config_json, secrets_encrypted, created_at, updated_at)
         VALUES ('conn-corrupt-1', 'webhook', 'Corrupt Webhook', 1, '{\"url\":\"https://example.com\"}', 'not-valid-base64-ciphertext!!!', datetime('now'), datetime('now'))",
    )
    .execute(&state.pool)
    .await
    .unwrap();

    let list_res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/connectors")
                .header(header::AUTHORIZATION, format!("Bearer {cto_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(list_res.status(), StatusCode::OK);
    let list_body = body_json(list_res).await;
    let connectors = list_body["connectors"].as_array().unwrap();
    let corrupt = connectors
        .iter()
        .find(|c| c["id"] == "conn-corrupt-1")
        .expect("corrupt connector should still be returned");
    assert_eq!(corrupt["secrets"], json!({}));
}

#[tokio::test]
async fn test_connector_env_allowlist_and_never_reads_disallowed_vars() {
    use standly_api::connectors::crypto::{encrypt_secrets, resolve_secret_value};
    use std::collections::HashMap;

    // Set a disallowed env var in-process to verify resolve_secret_value refuses to read it.
    std::env::set_var("STANDLY_SESSION_SECRET", "do-not-expose-me");
    assert_eq!(resolve_secret_value("env:STANDLY_SESSION_SECRET"), None);
    assert_eq!(resolve_secret_value("env:STANDLY_INTERNAL_TOKEN"), None);

    let dir = TempDir::new().unwrap();
    let (app, state) = build_app(test_config(&dir, RunMode::Local)).await.unwrap();
    let (cto_token, _, _, _) = login_as(&app, "cto@technova.example", "exec-cto").await;

    // Attempting to save a connector with env:STANDLY_SESSION_SECRET -> 422
    for disallowed in ["env:STANDLY_SESSION_SECRET", "env:STANDLY_INTERNAL_TOKEN"] {
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/connectors")
                    .header(header::AUTHORIZATION, format!("Bearer {cto_token}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "kind": "webhook",
                            "name": "Bad Secret Ref",
                            "config": { "url": "mock://ok" },
                            "secrets": { "signing_secret": disallowed }
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let body = body_json(res).await;
        let detail = body["detail"].as_str().unwrap_or("");
        assert!(!detail.contains("do-not-expose-me"));
    }

    // Even if a pre-existing DB row stores env:STANDLY_SESSION_SECRET, testing it returns 422
    let mut bad_secrets = HashMap::new();
    bad_secrets.insert(
        "signing_secret".to_string(),
        "env:STANDLY_SESSION_SECRET".to_string(),
    );
    let enc = encrypt_secrets(&state.config.connector_encryption_key, &bad_secrets).unwrap();
    sqlx::query(
        "INSERT INTO connectors (id, kind, name, enabled, team_id, scopes, allowed_roles, require_approval, config_json, secrets_encrypted)
         VALUES ('conn-bad-env', 'webhook', 'Legacy Bad Env', 1, '', '[\"health_check\",\"dispatch\"]', '[]', 0, '{\"url\":\"mock://ok\"}', ?)",
    )
    .bind(enc)
    .execute(&state.pool)
    .await
    .unwrap();

    let test_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/connectors/conn-bad-env/test")
                .header(header::AUTHORIZATION, format!("Bearer {cto_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(test_res.status(), StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn test_connector_ssrf_guard_blocks_internal_and_metadata_ips() {
    use standly_api::connectors::crypto::encrypt_secrets;
    use std::collections::HashMap;

    let dir = TempDir::new().unwrap();
    let (app, state) = build_app(test_config(&dir, RunMode::Local)).await.unwrap();
    let (cto_token, _, _, _) = login_as(&app, "cto@technova.example", "exec-cto").await;

    for target in [
        "http://127.0.0.1:8000/internal",
        "http://169.254.169.254/latest/meta-data/",
        "http://10.0.0.5/admin",
        "http://192.168.1.10/hook",
        "http://172.16.0.1/hook",
    ] {
        let create_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/connectors")
                    .header(header::AUTHORIZATION, format!("Bearer {cto_token}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "kind": "webhook",
                            "name": "SSRF Target",
                            "config": { "url": target },
                            "secrets": { "signing_secret": "short-val" }
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            create_res.status(),
            StatusCode::UNPROCESSABLE_ENTITY,
            "create must reject {target}"
        );
        let body = body_json(create_res).await;
        assert!(
            body["detail"].as_str().unwrap_or("").contains("SSRF"),
            "expected SSRF error for {target}, got {body}"
        );
    }

    // Pre-existing DB row pointing to metadata IP fails on both /test and /dispatch with SSRF error
    let mut s = HashMap::new();
    s.insert("signing_secret".to_string(), "short-val".to_string());
    let enc = encrypt_secrets(&state.config.connector_encryption_key, &s).unwrap();
    sqlx::query(
        "INSERT INTO connectors (id, kind, name, enabled, team_id, scopes, allowed_roles, require_approval, config_json, secrets_encrypted)
         VALUES ('conn-ssrf-meta', 'webhook', 'Legacy Meta', 1, '', '[\"health_check\",\"dispatch\"]', '[]', 0, '{\"url\":\"http://169.254.169.254/latest/meta-data/\"}', ?)",
    )
    .bind(enc)
    .execute(&state.pool)
    .await
    .unwrap();

    let test_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/connectors/conn-ssrf-meta/test")
                .header(header::AUTHORIZATION, format!("Bearer {cto_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(test_res.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let test_body = body_json(test_res).await;
    assert!(test_body["detail"].as_str().unwrap_or("").contains("SSRF"));

    let dispatch_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/connectors/conn-ssrf-meta/dispatch")
                .header(header::AUTHORIZATION, format!("Bearer {cto_token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "event": "standup.brief", "payload": {} }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(dispatch_res.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let dispatch_body = body_json(dispatch_res).await;
    assert!(dispatch_body["detail"]
        .as_str()
        .unwrap_or("")
        .contains("SSRF"));
}

#[tokio::test]
async fn test_connector_encryption_key_separation_and_legacy_fallback() {
    use standly_api::connectors::crypto::{decrypt_secrets, encrypt_secrets};
    use std::collections::HashMap;

    let dir = TempDir::new().unwrap();
    let (app, state) = build_app(test_config(&dir, RunMode::Local)).await.unwrap();
    let (cto_token, _, _, _) = login_as(&app, "cto@technova.example", "exec-cto").await;

    // Insert a legacy row encrypted with session_secret instead of connector_encryption_key
    let mut legacy_secrets = HashMap::new();
    legacy_secrets.insert("webhook_url".to_string(), "mock://slack-legacy".to_string());
    let legacy_enc = encrypt_secrets(&state.config.session_secret, &legacy_secrets).unwrap();

    sqlx::query(
        "INSERT INTO connectors (id, kind, name, enabled, team_id, scopes, allowed_roles, require_approval, config_json, secrets_encrypted)
         VALUES ('conn-legacy-enc', 'slack', 'Legacy Slack', 1, '', '[\"health_check\",\"dispatch\"]', '[]', 0, '{}', ?)",
    )
    .bind(legacy_enc)
    .execute(&state.pool)
    .await
    .unwrap();

    // Legacy row remains readable & testable via fallback decryption
    let test_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/connectors/conn-legacy-enc/test")
                .header(header::AUTHORIZATION, format!("Bearer {cto_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(test_res.status(), StatusCode::OK);
    assert_eq!(body_json(test_res).await["result"]["ok"], true);

    // Updating the connector automatically re-encrypts secrets with connector_encryption_key
    let upd_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::PATCH)
                .uri("/api/connectors/conn-legacy-enc")
                .header(header::AUTHORIZATION, format!("Bearer {cto_token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "name": "Re-encrypted Slack" }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(upd_res.status(), StatusCode::OK);

    let re_encrypted: String =
        sqlx::query_scalar("SELECT secrets_encrypted FROM connectors WHERE id = 'conn-legacy-enc'")
            .fetch_one(&state.pool)
            .await
            .unwrap();
    let decrypted_with_new =
        decrypt_secrets(&state.config.connector_encryption_key, &re_encrypted).unwrap();
    assert_eq!(
        decrypted_with_new.get("webhook_url").map(String::as_str),
        Some("mock://slack-legacy")
    );
    assert!(decrypt_secrets(&state.config.session_secret, &re_encrypted).is_err());
}

#[tokio::test]
async fn test_connector_team_scoping_blocks_cross_team_manager() {
    let dir = TempDir::new().unwrap();
    let (app, _state) = build_app(test_config(&dir, RunMode::Local)).await.unwrap();
    let (cto_token, _, _, _) = login_as(&app, "cto@technova.example", "exec-cto").await;

    // Create two managers in Team A and Team B
    for (name, email, team, pass) in [
        (
            "Manager A",
            "mgr.a@technova.example",
            "Team A",
            "MgrAPass1!",
        ),
        (
            "Manager B",
            "mgr.b@technova.example",
            "Team B",
            "MgrBPass1!",
        ),
    ] {
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/accounts")
                    .header(header::AUTHORIZATION, format!("Bearer {cto_token}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "name": name,
                            "email": email,
                            "title": "Engineering Manager",
                            "team": team,
                            "roleId": "manager",
                            "passcode": pass
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::CREATED);
    }

    let (mgr_a_token, _, _, _) = login_as(&app, "mgr.a@technova.example", "MgrAPass1!").await;
    let (mgr_b_token, _, _, _) = login_as(&app, "mgr.b@technova.example", "MgrBPass1!").await;

    // Manager B creates a connector -> scoped to Team B
    let create_b = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/connectors")
                .header(header::AUTHORIZATION, format!("Bearer {mgr_b_token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "kind": "webhook",
                        "name": "Team B Hook",
                        "require_approval": false,
                        "config": { "url": "mock://team-b" },
                        "secrets": { "signing_secret": "short-val" }
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(create_b.status(), StatusCode::CREATED);
    let b_body = body_json(create_b).await;
    assert_eq!(b_body["connector"]["team_id"], "Team B");
    let conn_b_id = b_body["connector"]["id"].as_str().unwrap().to_string();

    // Manager A cannot list Team B's connector
    let list_a = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/connectors")
                .header(header::AUTHORIZATION, format!("Bearer {mgr_a_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(list_a.status(), StatusCode::OK);
    let list_a_body = body_json(list_a).await;
    assert!(list_a_body["connectors"].as_array().unwrap().is_empty());

    // Manager A cannot edit, test, dispatch, or delete Team B's connector -> 403
    let edit_a = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::PATCH)
                .uri(format!("/api/connectors/{conn_b_id}"))
                .header(header::AUTHORIZATION, format!("Bearer {mgr_a_token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({ "name": "Hijacked" }).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(edit_a.status(), StatusCode::FORBIDDEN);

    let test_a = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri(format!("/api/connectors/{conn_b_id}/test"))
                .header(header::AUTHORIZATION, format!("Bearer {mgr_a_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(test_a.status(), StatusCode::FORBIDDEN);

    let dispatch_a = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri(format!("/api/connectors/{conn_b_id}/dispatch"))
                .header(header::AUTHORIZATION, format!("Bearer {mgr_a_token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "event": "brief.sent", "payload": {} }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(dispatch_a.status(), StatusCode::FORBIDDEN);

    let delete_a = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::DELETE)
                .uri(format!("/api/connectors/{conn_b_id}"))
                .header(header::AUTHORIZATION, format!("Bearer {mgr_a_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(delete_a.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn test_connector_approval_gate_and_audit_logging() {
    let dir = TempDir::new().unwrap();
    let (app, state) = build_app(test_config(&dir, RunMode::Local)).await.unwrap();

    let (dir_token, _, _, _) =
        login_as(&app, "director.platform@technova.example", "exec-dir").await;
    let (mgr_token, _, _, _) = login_as(&app, "em.platform@technova.example", "mgr-eng").await;
    let (lead_token, _, _, _) = login_as(&app, "rahul.sharma@technova.example", "lead-be").await;

    // Director creates a Backend Development connector with require_approval = true
    let create_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/connectors")
                .header(header::AUTHORIZATION, format!("Bearer {dir_token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "kind": "webhook",
                        "name": "Backend Escalation Hook",
                        "team_id": "Backend Development",
                        "require_approval": true,
                        "config": { "url": "mock://backend-hook" },
                        "secrets": { "signing_secret": "short-val" }
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(create_res.status(), StatusCode::CREATED);
    let conn_id = body_json(create_res).await["connector"]["id"]
        .as_str()
        .unwrap()
        .to_string();

    // Team lead dispatches without approval -> 403 and audit_log records denial
    let unapproved_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri(format!("/api/connectors/{conn_id}/dispatch"))
                .header(header::AUTHORIZATION, format!("Bearer {lead_token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "event": "blocker.escalate", "payload": { "id": 1 } }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(unapproved_res.status(), StatusCode::FORBIDDEN);

    let denied_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM audit_log WHERE action = 'connector_dispatch_denied' AND target_id = ?",
    )
    .bind(&conn_id)
    .fetch_one(&state.pool)
    .await
    .unwrap();
    assert_eq!(denied_count, 1);

    // Team lead requests approval
    let req_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri(format!("/api/connectors/{conn_id}/approvals"))
                .header(header::AUTHORIZATION, format!("Bearer {lead_token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "event": "blocker.escalate", "payload": { "id": 1 } }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(req_res.status(), StatusCode::CREATED);
    let approval_id = body_json(req_res).await["approval"]["id"]
        .as_str()
        .unwrap()
        .to_string();

    // Manager lacks connectors:approve -> 403
    let mgr_decide = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri(format!(
                    "/api/connectors/{conn_id}/approvals/{approval_id}/decide"
                ))
                .header(header::AUTHORIZATION, format!("Bearer {mgr_token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({ "decision": "approved" }).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(mgr_decide.status(), StatusCode::FORBIDDEN);

    // Director approves -> 200
    let dir_decide = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri(format!(
                    "/api/connectors/{conn_id}/approvals/{approval_id}/decide"
                ))
                .header(header::AUTHORIZATION, format!("Bearer {dir_token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "decision": "approved", "note": "Looks good" }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(dir_decide.status(), StatusCode::OK);

    // Team lead dispatches with approved queue item -> 200 & delivered: true
    let ok_dispatch = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri(format!("/api/connectors/{conn_id}/dispatch"))
                .header(header::AUTHORIZATION, format!("Bearer {lead_token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "event": "blocker.escalate",
                        "payload": { "id": 1 },
                        "approval_id": approval_id
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(ok_dispatch.status(), StatusCode::OK);
    assert_eq!(body_json(ok_dispatch).await["result"]["delivered"], true);

    // Reusing the same approval_id is rejected -> 403
    let replay_dispatch = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri(format!("/api/connectors/{conn_id}/dispatch"))
                .header(header::AUTHORIZATION, format!("Bearer {lead_token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "event": "blocker.escalate",
                        "payload": { "id": 1 },
                        "approval_id": approval_id
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(replay_dispatch.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn test_github_and_linear_jira_dispatch_return_unsupported() {
    use standly_api::connectors::builtins::{GitHubConnector, LinearJiraConnector};
    use standly_api::connectors::Connector;
    use std::collections::HashMap;

    let gh = GitHubConnector::new();
    let gh_res = gh
        .dispatch(
            &json!({ "repo": "acme/standly" }),
            &HashMap::new(),
            "commitment.sync",
            &json!({}),
            &RunMode::Local,
        )
        .await;
    assert!(!gh_res.delivered);
    assert_eq!(gh_res.status_code, Some(501));

    let lj = LinearJiraConnector::new();
    let lj_res = lj
        .dispatch(
            &json!({ "provider": "linear", "base_url": "mock://linear" }),
            &HashMap::new(),
            "blocker.sync",
            &json!({}),
            &RunMode::Local,
        )
        .await;
    assert!(!lj_res.delivered);
    assert_eq!(lj_res.status_code, Some(501));
}

#[tokio::test]
async fn test_skill_id_validation_and_signed_actor_context_forwarding() {
    use axum::http::HeaderMap;
    use axum::routing::post;
    use axum::{Json, Router};
    use base64::{engine::general_purpose::STANDARD as B64, Engine};
    use standly_api::ai_client::{ACTOR_HEADER, ACTOR_SIGNATURE_HEADER, INTERNAL_TOKEN_HEADER};
    use std::sync::{Arc, Mutex};

    #[derive(Clone)]
    struct CapturedHeaders {
        req_id: String,
        internal: String,
        actor: String,
        sig: String,
    }

    let captured: Arc<Mutex<Option<CapturedHeaders>>> = Arc::new(Mutex::new(None));
    let cap_clone = captured.clone();

    let mock_ai = Router::new().route(
        "/internal/skills/:skill_id/execute",
        post(move |headers: HeaderMap, Json(_body): Json<Value>| {
            let cap = cap_clone.clone();
            async move {
                let req_id = headers
                    .get("x-request-id")
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("")
                    .to_string();
                let internal = headers
                    .get(INTERNAL_TOKEN_HEADER)
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("")
                    .to_string();
                let actor = headers
                    .get(ACTOR_HEADER)
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("")
                    .to_string();
                let sig = headers
                    .get(ACTOR_SIGNATURE_HEADER)
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("")
                    .to_string();
                *cap.lock().unwrap() = Some(CapturedHeaders {
                    req_id,
                    internal,
                    actor,
                    sig,
                });
                Json(json!({
                    "skill_id": "standup-extraction",
                    "version": "1.0.0",
                    "ok": true,
                    "output": {},
                    "duration_ms": 1.0
                }))
            }
        }),
    );

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, mock_ai).await.unwrap();
    });

    let dir = TempDir::new().unwrap();
    let mut cfg = test_config(&dir, RunMode::Local);
    cfg.ai_service_url = format!("http://{addr}");
    let (app, _state) = build_app(cfg).await.unwrap();
    let (lead_token, _, _, _) = login_as(&app, "rahul.sharma@technova.example", "lead-be").await;

    // Malformed skill_id path traversal -> HTTP 422 before calling ai-service
    let bad_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/skills/..%2Fintelligence%2Fextract/run")
                .header(header::AUTHORIZATION, format!("Bearer {lead_token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({ "input": {} }).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(bad_res.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert!(captured.lock().unwrap().is_none());

    // Valid skill_id forwards X-Request-Id and signed actor headers
    let ok_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/skills/standup-extraction/run")
                .header(header::AUTHORIZATION, format!("Bearer {lead_token}"))
                .header("x-request-id", "req-skill-77")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "input": { "transcript": "hi" } }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(ok_res.status(), StatusCode::OK);

    let got = captured.lock().unwrap().clone().expect("ai called");
    assert_eq!(got.req_id, "req-skill-77");
    assert_eq!(got.internal, "test-int");
    assert!(got.sig.starts_with("sha256="));
    let actor_json: Value = serde_json::from_slice(&B64.decode(got.actor).unwrap()).unwrap();
    assert_eq!(actor_json["account_id"], "org-lead-01");
    assert_eq!(actor_json["role_id"], "team_lead");
    assert_eq!(actor_json["team"], "Backend Development");
    assert!(actor_json["permissions"]
        .as_array()
        .unwrap()
        .iter()
        .any(|p| p == "skills:run"));
}

#[tokio::test]
async fn test_voice_provider_live_call_sync_and_context_population() {
    use axum::routing::{get as axum_get, post as axum_post};
    use standly_api::connectors::builtins::sign_hmac;
    use std::sync::{Arc, Mutex};

    let captured_call_payload: Arc<Mutex<Option<Value>>> = Arc::new(Mutex::new(None));
    let cap_clone = captured_call_payload.clone();

    let mock_bolna = axum::Router::new()
        .route(
            "/call",
            axum_post(move |axum::Json(payload): axum::Json<Value>| {
                let cap = cap_clone.clone();
                async move {
                    *cap.lock().unwrap() = Some(payload);
                    (
                        StatusCode::OK,
                        axum::Json(json!({ "execution_id": "exec-live-9001" })),
                    )
                }
            }),
        )
        .route(
            "/executions/:id",
            axum_get(|axum::extract::Path(id): axum::extract::Path<String>| async move {
                (
                    StatusCode::OK,
                    axum::Json(json!({
                        "execution_id": id,
                        "status": "completed",
                        "conversation_duration": 94.5,
                        "transcript": "Finished auth migration. Reach me at dev@example.com if needed."
                    })),
                )
            }),
        );

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mock_addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, mock_bolna).await.unwrap();
    });
    let mock_base_url = format!("http://{mock_addr}");

    let dir = TempDir::new().unwrap();
    let mut cfg = test_config(&dir, RunMode::Local);
    cfg.bolna_webhook_secret = None;
    let (app, state) = build_app(cfg).await.unwrap();
    let (cto_token, _, _, _) = login_as(&app, "cto@technova.example", "exec-cto").await;

    // Configure Bolna via database connector (no env vars set).
    // Seed directly into SQLite so the local loopback mock URL does not trip the API SSRF guard.
    let db_wh_sec = "db-wh-sec-1";
    let mut bolna_secrets = std::collections::HashMap::new();
    bolna_secrets.insert("api_key".to_string(), "bolna-key-1".to_string());
    bolna_secrets.insert("webhook_secret".to_string(), db_wh_sec.to_string());
    let enc_bolna = standly_api::connectors::crypto::encrypt_secrets(
        &state.config.connector_encryption_key,
        &bolna_secrets,
    )
    .unwrap();
    let cfg_bolna = json!({
        "base_url": mock_base_url,
        "agent_id": "agent-standup-1",
        "from_number": "+911234567890"
    })
    .to_string();
    sqlx::query(
        "INSERT INTO connectors (id, kind, name, enabled, team_id, scopes, allowed_roles, require_approval, config_json, secrets_encrypted)
         VALUES ('conn-bolna-sync', 'bolna', 'Primary Bolna', 1, '', '[\"health_check\",\"dispatch\"]', '[]', 0, ?, ?)",
    )
    .bind(&cfg_bolna)
    .bind(&enc_bolna)
    .execute(&state.pool)
    .await
    .unwrap();

    // GET /api/voice/status reflects DB-configured Bolna connector
    let status_res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/voice/status")
                .header(header::AUTHORIZATION, format!("Bearer {cto_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(status_res.status(), StatusCode::OK);
    let status_body = body_json(status_res).await;
    assert_eq!(status_body["provider"], "bolna");
    assert_eq!(status_body["mode"], "live");
    assert_eq!(status_body["configured"], true);
    assert_eq!(status_body["configSource"], "connector");

    // Seed two employees + coordination records (promise, actions, teammate blocker update)
    let rahul_id: i64 = sqlx::query(
        "INSERT INTO employees (team_id, name, phone, consent, calling_window_start, calling_window_end, role)
         VALUES (1, 'Rahul Mehta', '+919800000001', 1, '00:00', '23:59', 'Backend Engineer')",
    )
    .execute(&state.pool)
    .await
    .unwrap()
    .last_insert_rowid();
    let priya_id: i64 = sqlx::query(
        "INSERT INTO employees (team_id, name, phone, consent, calling_window_start, calling_window_end, role)
         VALUES (1, 'Priya Nair', '+919800000002', 1, '00:00', '23:59', 'Frontend Engineer')",
    )
    .execute(&state.pool)
    .await
    .unwrap()
    .last_insert_rowid();

    let today = state.config.today_ist();
    sqlx::query(
        "INSERT INTO promises (owner_id, beneficiary_id, subject, due_date, due_time, state, created_date)
         VALUES (?, ?, 'API schema docs', ?, '15:00', 'open', ?)",
    )
    .bind(rahul_id)
    .bind(priya_id)
    .bind(&today)
    .bind(&today)
    .execute(&state.pool)
    .await
    .unwrap();

    sqlx::query(
        "INSERT INTO actions (kind, description, target_employee_id, payload, state, created_date)
         VALUES ('follow_up_question', 'Ask about schema ETA', ?, ?, 'approved', ?)",
    )
    .bind(rahul_id)
    .bind(json!({ "question": "Can you confirm the API schema ETA?" }).to_string())
    .bind(&today)
    .execute(&state.pool)
    .await
    .unwrap();

    sqlx::query(
        "INSERT INTO actions (kind, description, target_employee_id, payload, state, created_date)
         VALUES ('relay_eta', 'Relay QA signoff', ?, ?, 'approved', ?)",
    )
    .bind(rahul_id)
    .bind(json!({ "message": "QA will verify the staging build by 4 PM." }).to_string())
    .bind(&today)
    .execute(&state.pool)
    .await
    .unwrap();

    sqlx::query(
        "INSERT INTO updates (employee_id, update_date, blockers, dependencies)
         VALUES (?, ?, ?, '[]')",
    )
    .bind(priya_id)
    .bind(&today)
    .bind(json!(["Waiting on Rahul Mehta for payment webhook docs"]).to_string())
    .execute(&state.pool)
    .await
    .unwrap();

    // Verify GET /api/calls/context/:id returns real coordination records
    let ctx_res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/calls/context/{rahul_id}"))
                .header(header::AUTHORIZATION, format!("Bearer {cto_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(ctx_res.status(), StatusCode::OK);
    let ctx_body = body_json(ctx_res).await;
    assert_eq!(ctx_body["live"], true);
    let ud = &ctx_body["user_data"];
    assert_eq!(ud["your_open_promises"].as_array().unwrap().len(), 1);
    assert_eq!(
        ud["approved_follow_up_questions"],
        json!(["Can you confirm the API schema ETA?"])
    );
    assert_eq!(
        ud["updates_for_you"],
        json!(["QA will verify the staging build by 4 PM."])
    );
    assert_eq!(ud["teammates_waiting_on_you"].as_array().unwrap().len(), 1);
    assert_eq!(ud["teammates_waiting_on_you"][0]["name"], "Priya Nair");

    // Initiate live call -> calls mock Bolna and stores live execution_id
    let init_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/calls/initiate")
                .header(header::AUTHORIZATION, format!("Bearer {cto_token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({ "employee_id": rahul_id }).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(init_res.status(), StatusCode::CREATED);
    let init_body = body_json(init_res).await;
    assert_eq!(init_body["execution_id"], "exec-live-9001");
    assert_eq!(init_body["status"], "queued");
    assert_eq!(init_body["source"], "live");
    assert_eq!(init_body["provider"], "bolna");
    let call_id = init_body["call_id"].as_i64().unwrap();

    let sent_payload = captured_call_payload
        .lock()
        .unwrap()
        .clone()
        .expect("mock Bolna should receive POST /call");
    assert_eq!(sent_payload["agent_id"], "agent-standup-1");
    assert_eq!(sent_payload["recipient_phone_number"], "+919800000001");
    assert_eq!(
        sent_payload["user_data"]["your_open_promises"]
            .as_array()
            .unwrap()
            .len(),
        1
    );

    // Sync pending live calls -> polls mock Bolna, updates row, redacts PII, extracts update
    let sync_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/calls/sync")
                .header(header::AUTHORIZATION, format!("Bearer {cto_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(sync_res.status(), StatusCode::OK);
    let sync_body = body_json(sync_res).await;
    assert_eq!(sync_body["synced"], 1);
    assert_eq!(sync_body["updated"], 1);
    assert_eq!(sync_body["mode"], "live");

    let call_row: (String, Option<String>, Option<String>, String) = sqlx::query_as(
        "SELECT status, transcript, last_synced_at, processing_status FROM calls WHERE id = ?",
    )
    .bind(call_id)
    .fetch_one(&state.pool)
    .await
    .unwrap();
    assert_eq!(call_row.0, "completed");
    let transcript = call_row.1.expect("transcript should be stored");
    assert!(
        !transcript.contains("dev@example.com"),
        "PII email must be redacted from synced transcript"
    );
    assert!(transcript.contains("[email]"));
    assert!(call_row.2.is_some(), "last_synced_at must be populated");
    assert_eq!(call_row.3, "processed");

    let update_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM updates WHERE call_id = ?")
        .bind(call_id)
        .fetch_one(&state.pool)
        .await
        .unwrap();
    assert_eq!(update_count, 1);

    // Subsequent webhook for the same completed execution deduplicates cleanly
    let wh_body = json!({
        "execution_id": "exec-live-9001",
        "status": "completed",
        "transcript": "Finished auth migration."
    })
    .to_string();
    let sig = sign_hmac(db_wh_sec, wh_body.as_bytes());
    let wh_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/webhooks/voice/bolna")
                .header(header::CONTENT_TYPE, "application/json")
                .header("x-standly-signature", format!("sha256={sig}"))
                .body(Body::from(wh_body))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(wh_res.status(), StatusCode::OK);
    let wh_json = body_json(wh_res).await;
    assert_eq!(wh_json["result"], "duplicate");

    let update_count_after: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM updates WHERE call_id = ?")
            .bind(call_id)
            .fetch_one(&state.pool)
            .await
            .unwrap();
    assert_eq!(update_count_after, 1, "must not create duplicate updates");
}

#[tokio::test]
async fn test_voice_provider_demo_and_mock_guardrails() {
    // 1. Demo mode must always use SimulatedVoiceProvider even if env credentials are present
    let dir = TempDir::new().unwrap();
    let mut demo_cfg = test_config(&dir, RunMode::Demo);
    demo_cfg.bolna_api_key = Some("env-key-1".into());
    demo_cfg.bolna_agent_id = Some("agent-1".into());
    demo_cfg.bolna_base_url = "http://127.0.0.1:1".into(); // unreachable if ever dialed
    let (demo_app, demo_state) = build_app(demo_cfg).await.unwrap();
    let (cto_token, _, _, _) = login_as(&demo_app, "cto@technova.example", "exec-cto").await;

    let emp_id: i64 = sqlx::query(
        "INSERT INTO employees (team_id, name, phone, consent, calling_window_start, calling_window_end, role)
         VALUES (1, 'Demo Dev', '+919800000010', 1, '00:00', '23:59', 'Engineer')",
    )
    .execute(&demo_state.pool)
    .await
    .unwrap()
    .last_insert_rowid();

    let init_res = demo_app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/calls/initiate")
                .header(header::AUTHORIZATION, format!("Bearer {cto_token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({ "employee_id": emp_id }).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(init_res.status(), StatusCode::CREATED);
    let init_body = body_json(init_res).await;
    assert_eq!(init_body["status"], "dry_run");
    assert_eq!(init_body["source"], "simulated");
    assert!(init_body["execution_id"]
        .as_str()
        .unwrap()
        .starts_with("dry-"));

    // 2. Local mode with mock:// connector base_url must also never place live calls
    let dir2 = TempDir::new().unwrap();
    let (local_app, local_state) = build_app(test_config(&dir2, RunMode::Local)).await.unwrap();
    let (local_cto, _, _, _) = login_as(&local_app, "cto@technova.example", "exec-cto").await;

    let create_mock = local_app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/connectors")
                .header(header::AUTHORIZATION, format!("Bearer {local_cto}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "kind": "bolna",
                        "name": "Mock Bolna",
                        "enabled": true,
                        "config": { "base_url": "mock://bolna", "agent_id": "agent-mock" },
                        "secrets": { "api_key": "mock-key-1" }
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(create_mock.status(), StatusCode::CREATED);

    let consented_id: i64 = sqlx::query(
        "INSERT INTO employees (team_id, name, phone, consent, calling_window_start, calling_window_end, role)
         VALUES (1, 'Mock Dev', '+919800000011', 1, '00:00', '23:59', 'Engineer')",
    )
    .execute(&local_state.pool)
    .await
    .unwrap()
    .last_insert_rowid();

    let no_consent_id: i64 = sqlx::query(
        "INSERT INTO employees (team_id, name, phone, consent, calling_window_start, calling_window_end, role)
         VALUES (1, 'No Consent Dev', '+919800000012', 0, '00:00', '23:59', 'Engineer')",
    )
    .execute(&local_state.pool)
    .await
    .unwrap()
    .last_insert_rowid();

    let mock_init = local_app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/calls/initiate")
                .header(header::AUTHORIZATION, format!("Bearer {local_cto}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "employee_id": consented_id }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(mock_init.status(), StatusCode::CREATED);
    let mock_body = body_json(mock_init).await;
    assert_eq!(mock_body["status"], "dry_run");
    assert_eq!(mock_body["source"], "simulated");

    // Consent guardrail still rejects unconsented employee with 409
    let blocked = local_app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/calls/initiate")
                .header(header::AUTHORIZATION, format!("Bearer {local_cto}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "employee_id": no_consent_id }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(blocked.status(), StatusCode::CONFLICT);
}

#[tokio::test]
async fn test_scoped_voice_webhooks_hmac_db_and_env_secrets() {
    use standly_api::connectors::builtins::sign_hmac;

    let dir = TempDir::new().unwrap();
    let mut cfg = test_config(&dir, RunMode::Local);
    cfg.bolna_webhook_secret = Some("env-wh-sec-1".into());
    let (app, _state) = build_app(cfg).await.unwrap();
    let (cto_token, _, _, _) = login_as(&app, "cto@technova.example", "exec-cto").await;

    let db_sec = "db-wh-sec-2";
    let create_conn = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/connectors")
                .header(header::AUTHORIZATION, format!("Bearer {cto_token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "kind": "bolna",
                        "name": "Webhook Bolna",
                        "enabled": true,
                        "config": { "agent_id": "agent-wh-1" },
                        "secrets": { "api_key": "bolna-key-2", "webhook_secret": db_sec }
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(create_conn.status(), StatusCode::CREATED);

    // 1. Scoped route /api/webhooks/voice/bolna with DB connector HMAC signature -> 200
    let body1 = json!({ "execution_id": "exec-wh-db-1", "status": "completed" }).to_string();
    let sig1 = sign_hmac(db_sec, body1.as_bytes());
    let res1 = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/webhooks/voice/bolna")
                .header(header::CONTENT_TYPE, "application/json")
                .header("x-standly-signature", format!("sha256={sig1}"))
                .body(Body::from(body1))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res1.status(), StatusCode::OK);

    // 2. Legacy route /api/webhooks/bolna with DB connector HMAC signature -> 200
    let body2 = json!({ "execution_id": "exec-wh-db-2", "status": "completed" }).to_string();
    let sig2 = sign_hmac(db_sec, body2.as_bytes());
    let res2 = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/webhooks/bolna")
                .header(header::CONTENT_TYPE, "application/json")
                .header("x-bolna-signature", sig2)
                .body(Body::from(body2))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res2.status(), StatusCode::OK);

    // 3. Scoped route /api/webhooks/voice/bolna with env BOLNA_WEBHOOK_SECRET HMAC -> 200
    let body3 = json!({ "execution_id": "exec-wh-env-1", "status": "completed" }).to_string();
    let sig3 = sign_hmac("env-wh-sec-1", body3.as_bytes());
    let res3 = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/webhooks/voice/bolna")
                .header(header::CONTENT_TYPE, "application/json")
                .header("x-standly-signature", format!("sha256={sig3}"))
                .body(Body::from(body3))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res3.status(), StatusCode::OK);

    // 4. Unknown provider returns 404
    let unknown_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/webhooks/voice/unknown")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from("{}"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(unknown_res.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn test_call_cancel_lifecycle_rbac_and_webhook_guards() {
    let dir = TempDir::new().unwrap();
    let (app, state) = build_app(test_config(&dir, RunMode::Local)).await.unwrap();

    // Seed employees matching demo accounts: Divya Rao (FE), Kiran Patel (BE), Rahul Sharma (BE Lead)
    let divya_id: i64 = sqlx::query(
        "INSERT INTO employees (team_id, name, phone, consent, role)
         VALUES (1, 'Divya Rao', '+91-91000-0101', 1, 'Frontend Developer · Frontend Development')",
    )
    .execute(&state.pool)
    .await
    .unwrap()
    .last_insert_rowid();
    let kiran_id: i64 = sqlx::query(
        "INSERT INTO employees (team_id, name, phone, consent, role)
         VALUES (1, 'Kiran Patel', '+91-91000-0102', 1, 'Backend Engineer · Backend Development')",
    )
    .execute(&state.pool)
    .await
    .unwrap()
    .last_insert_rowid();

    let (divya_token, _, _, _) = login_as(&app, "divya.rao@technova.example", "team-fe").await;
    let (be_lead_token, _, _, _) = login_as(&app, "rahul.sharma@technova.example", "lead-be").await;

    // Create calls in cancellable states: queued, ringing, in_progress, dry_run
    let mut active_call_ids = Vec::new();
    for (idx, status) in ["queued", "ringing", "in_progress", "dry_run"]
        .iter()
        .enumerate()
    {
        let cid: i64 = sqlx::query(
            "INSERT INTO calls (employee_id, execution_id, status, source, call_date)
             VALUES (?, ?, ?, 'live', '2026-12-18')",
        )
        .bind(divya_id)
        .bind(format!("exec-divya-{idx}"))
        .bind(status)
        .execute(&state.pool)
        .await
        .unwrap()
        .last_insert_rowid();
        active_call_ids.push((cid, *status));
    }

    // Create a call for Kiran (BE)
    let kiran_call_id: i64 = sqlx::query(
        "INSERT INTO calls (employee_id, execution_id, status, source, call_date)
         VALUES (?, 'exec-kiran-1', 'ringing', 'live', '2026-12-18')",
    )
    .bind(kiran_id)
    .execute(&state.pool)
    .await
    .unwrap()
    .last_insert_rowid();

    // Divya (engineer) cannot cancel Kiran's call -> 403
    let cross_eng_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri(format!("/api/calls/{kiran_call_id}/cancel"))
                .header(header::AUTHORIZATION, format!("Bearer {divya_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(cross_eng_res.status(), StatusCode::FORBIDDEN);

    // Backend lead cannot cancel out-of-scope Frontend engineer's call -> 403
    let cross_lead_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri(format!("/api/calls/{}/cancel", active_call_ids[0].0))
                .header(header::AUTHORIZATION, format!("Bearer {be_lead_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(cross_lead_res.status(), StatusCode::FORBIDDEN);

    // Backend lead CAN cancel in-scope Kiran's call -> 200
    let lead_ok = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri(format!("/api/calls/{kiran_call_id}/cancel"))
                .header(header::AUTHORIZATION, format!("Bearer {be_lead_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(lead_ok.status(), StatusCode::OK);
    let lead_body = body_json(lead_ok).await;
    assert_eq!(lead_body["status"], "cancelled");

    // Divya cancels all four of her active/dry_run calls -> 200
    for (cid, prev) in &active_call_ids {
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(format!("/api/calls/{cid}/cancel"))
                    .header(header::AUTHORIZATION, format!("Bearer {divya_token}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK, "failed to cancel {prev} call");
        let b = body_json(res).await;
        assert_eq!(b["status"], "cancelled");
        assert_eq!(b["previous_status"], *prev);
    }

    // Re-cancelling an already cancelled (terminal) call -> 409
    let conflict_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri(format!("/api/calls/{}/cancel", active_call_ids[0].0))
                .header(header::AUTHORIZATION, format!("Bearer {divya_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(conflict_res.status(), StatusCode::CONFLICT);

    // Audit log recorded call_cancelled
    let audit_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM audit_log WHERE action = 'call_cancelled' AND target_type = 'call'",
    )
    .fetch_one(&state.pool)
    .await
    .unwrap();
    assert!(audit_count >= 5);

    // Late in-progress and completed webhooks for cancelled call must be ignored
    for (raw_status, transcript) in [
        ("in-progress", None),
        (
            "completed",
            Some("user: Finished UI work yesterday. Starting tests today."),
        ),
    ] {
        let payload = json!({
            "execution_id": "exec-divya-0",
            "status": raw_status,
            "transcript": transcript,
        });
        let wh_res = app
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
        assert_eq!(wh_res.status(), StatusCode::OK);
        let wh_body = body_json(wh_res).await;
        assert_eq!(wh_body["result"], "ignored");
    }

    let final_status: String = sqlx::query_scalar("SELECT status FROM calls WHERE id = ?")
        .bind(active_call_ids[0].0)
        .fetch_one(&state.pool)
        .await
        .unwrap();
    assert_eq!(final_status, "cancelled");

    let updates_for_cancelled: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM updates WHERE call_id = ?")
            .bind(active_call_ids[0].0)
            .fetch_one(&state.pool)
            .await
            .unwrap();
    assert_eq!(updates_for_cancelled, 0);

    // Provider statuses canceled, cancelled, stopped map to cancelled
    for (idx, raw) in ["canceled", "cancelled", "stopped"].iter().enumerate() {
        let exec_id = format!("exec-prov-cancel-{idx}");
        let cid: i64 = sqlx::query(
            "INSERT INTO calls (employee_id, execution_id, status, source, call_date)
             VALUES (?, ?, 'ringing', 'live', '2026-12-18')",
        )
        .bind(divya_id)
        .bind(&exec_id)
        .execute(&state.pool)
        .await
        .unwrap()
        .last_insert_rowid();

        let wh_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/webhooks/bolna")
                    .header(header::CONTENT_TYPE, "application/json")
                    .header("x-standly-webhook-secret", "wh-check-val-12345")
                    .body(Body::from(
                        json!({ "execution_id": exec_id, "status": raw }).to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(wh_res.status(), StatusCode::OK);
        let st: String = sqlx::query_scalar("SELECT status FROM calls WHERE id = ?")
            .bind(cid)
            .fetch_one(&state.pool)
            .await
            .unwrap();
        assert_eq!(st, "cancelled", "raw status {raw} should map to cancelled");
    }
}

#[tokio::test]
async fn test_text_checkin_fallback_and_overwrite_guard() {
    let dir = TempDir::new().unwrap();
    let (app, state) = build_app(test_config(&dir, RunMode::Local)).await.unwrap();

    let divya_id: i64 = sqlx::query(
        "INSERT INTO employees (team_id, name, phone, consent, role)
         VALUES (1, 'Divya Rao', '+91-91000-0201', 1, 'Frontend Developer · Frontend Development')",
    )
    .execute(&state.pool)
    .await
    .unwrap()
    .last_insert_rowid();
    let rahul_id: i64 = sqlx::query(
        "INSERT INTO employees (team_id, name, phone, consent, role)
         VALUES (1, 'Rahul Sharma', '+91-91000-0202', 1, 'Tech Lead · Backend Development')",
    )
    .execute(&state.pool)
    .await
    .unwrap()
    .last_insert_rowid();

    let failed_call_id: i64 = sqlx::query(
        "INSERT INTO calls (employee_id, execution_id, status, source, call_date)
         VALUES (?, 'exec-divya-failed', 'failed', 'live', ?)",
    )
    .bind(divya_id)
    .bind(state.config.today_ist())
    .execute(&state.pool)
    .await
    .unwrap()
    .last_insert_rowid();

    let (divya_token, _, _, _) = login_as(&app, "divya.rao@technova.example", "team-fe").await;

    // Missing required fields -> 422
    let bad_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/me/check-in")
                .header(header::AUTHORIZATION, format!("Bearer {divya_token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "yesterday_update": "   ", "today_plan": "Ship tests" }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(bad_res.status(), StatusCode::UNPROCESSABLE_ENTITY);

    // Valid text check-in -> 201 with extraction_method = 'text_checkin'
    let ok_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/me/check-in")
                .header(header::AUTHORIZATION, format!("Bearer {divya_token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "yesterday_update": "Completed checkout UI refactor",
                        "today_plan": "Add integration tests for voice cancellation",
                        "blockers": ["Waiting on staging API credentials"],
                        "call_id": failed_call_id,
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(ok_res.status(), StatusCode::CREATED);
    let created = body_json(ok_res).await;
    assert_eq!(created["extraction_method"], "text_checkin");
    assert_eq!(created["call_id"], failed_call_id);
    assert_eq!(
        created["yesterday_update"],
        "Completed checkout UI refactor"
    );
    assert_eq!(
        created["today_plan"],
        "Add integration tests for voice cancellation"
    );

    // Visible in /api/me
    let me_res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/me")
                .header(header::AUTHORIZATION, format!("Bearer {divya_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(me_res.status(), StatusCode::OK);
    let me_body = body_json(me_res).await;
    let me_updates = me_body["updates"].as_array().unwrap();
    assert_eq!(me_updates.len(), 1);
    assert_eq!(me_updates[0]["extraction_method"], "text_checkin");

    // Visible in /api/reports/daily
    let rep_res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/reports/daily")
                .header(header::AUTHORIZATION, format!("Bearer {divya_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(rep_res.status(), StatusCode::OK);
    let rep_body = body_json(rep_res).await;
    assert_eq!(rep_body["summary"]["updates_today"], 1);

    // Audit log recorded text_checkin_submitted
    let checkin_audit: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM audit_log WHERE action = 'text_checkin_submitted'",
    )
    .fetch_one(&state.pool)
    .await
    .unwrap();
    assert_eq!(checkin_audit, 1);

    // Guardrail: cannot overwrite an existing completed voice update on the same day
    sqlx::query(
        "INSERT INTO updates (employee_id, update_date, yesterday_update, today_plan, extraction_method)
         VALUES (?, ?, 'Voice yesterday', 'Voice today', 'bolna')",
    )
    .bind(rahul_id)
    .bind(state.config.today_ist())
    .execute(&state.pool)
    .await
    .unwrap();

    let (rahul_token, _, _, _) = login_as(&app, "rahul.sharma@technova.example", "lead-be").await;
    let overwrite_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/me/check-in")
                .header(header::AUTHORIZATION, format!("Bearer {rahul_token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "yesterday_update": "Attempted overwrite",
                        "today_plan": "Should be rejected",
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(overwrite_res.status(), StatusCode::CONFLICT);
}

#[tokio::test]
async fn test_voice_providers_transcribe_and_synthesize_fallback_with_pii_redaction() {
    let dir = TempDir::new().unwrap();
    let (app, _state) = build_app(test_config(&dir, RunMode::Demo)).await.unwrap();
    let (bearer, _, _, _) = login_as(&app, "cto@technova.example", "exec-cto").await;

    // Providers endpoint returns graceful browser fallback when ai-service is offline
    let prov_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri("/api/voice/providers")
                .header(header::AUTHORIZATION, format!("Bearer {bearer}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(prov_res.status(), StatusCode::OK);
    let prov = body_json(prov_res).await;
    assert_eq!(prov["pii_redaction_enabled"], true);
    assert_eq!(prov["telephony"]["mode"], "simulated");
    let status_res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/voice/status")
                .header(header::AUTHORIZATION, format!("Bearer {bearer}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let status = body_json(status_res).await;
    for key in ["provider", "mode", "configured"] {
        assert_eq!(prov["telephony"][key], status[key]);
    }

    // Transcribe fallback redacts PII
    let tr_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/voice/transcribe")
                .header(header::AUTHORIZATION, format!("Bearer {bearer}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "fallback_text": "Ask rahul@technova.example or call +91 98765 43210"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(tr_res.status(), StatusCode::OK);
    let tr = body_json(tr_res).await;
    let transcript = tr["transcript"].as_str().unwrap_or("");
    assert!(!transcript.contains("rahul@technova.example"));
    assert!(transcript.contains("[email]"));

    // Synthesize fallback returns browser_fallback with redacted text
    let syn_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/voice/synthesize")
                .header(header::AUTHORIZATION, format!("Bearer {bearer}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "text": "Contact priya@technova.example for staging keys"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(syn_res.status(), StatusCode::OK);
    let syn = body_json(syn_res).await;
    assert_eq!(syn["fallback_required"], true);
    assert!(!syn["text"]
        .as_str()
        .unwrap_or("")
        .contains("priya@technova.example"));
}

#[tokio::test]
async fn test_plugins_and_mcp_routes_enforce_auth_and_graceful_degradation() {
    let dir = TempDir::new().unwrap();
    let (app, _state) = build_app(test_config(&dir, RunMode::Demo)).await.unwrap();

    // Unauthenticated -> 401
    let unauth = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri("/api/plugins")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(unauth.status(), StatusCode::UNAUTHORIZED);

    // Authenticated CTO -> 200 with reachable=false when ai-service is not running
    let (bearer, _, _, _) = login_as(&app, "cto@technova.example", "exec-cto").await;
    let plugins_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri("/api/plugins")
                .header(header::AUTHORIZATION, format!("Bearer {bearer}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(plugins_res.status(), StatusCode::OK);
    let plugins_json = body_json(plugins_res).await;
    assert_eq!(plugins_json["reachable"], false);

    let mcp_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri("/api/mcp/info")
                .header(header::AUTHORIZATION, format!("Bearer {bearer}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(mcp_res.status(), StatusCode::OK);
    let mcp_json = body_json(mcp_res).await;
    assert_eq!(mcp_json["name"], "standly-mcp");
}

#[test]
fn test_async_skill_metadata_and_approval_contract() {
    use standly_domain::{SkillExecuteResponse, SkillMetadata, SkillRunResult};

    let metadata: SkillMetadata = serde_json::from_value(json!({
        "id": "test-skill", "name": "Test", "version": "1", "description": "Test",
        "input_schema": {}, "output_schema": {}, "timeout_seconds": null,
        "requires_human_approval": true, "enabled": false, "state": "disabled"
    }))
    .unwrap();
    assert!(metadata.timeout_seconds.is_none());
    assert!(metadata.requires_human_approval);
    assert!(!metadata.enabled);
    assert_eq!(metadata.state, "disabled");

    let pending: SkillExecuteResponse = serde_json::from_value(json!({
        "skill_id": "test-skill", "version": "1", "ok": false, "output": {},
        "duration_ms": 0.0, "approval_required": true, "approval_proposal": {"id": "draft"}
    }))
    .unwrap();
    let result = SkillRunResult::from(pending);
    assert!(result.approval_required);
    assert_eq!(result.approval_proposal.unwrap()["id"], "draft");
}

#[tokio::test]
async fn test_rbac_create_role_enforces_privilege_boundaries_and_graph_integrity() {
    let dir = TempDir::new().unwrap();
    let (app, state) = build_app(test_config(&dir, RunMode::Local)).await.unwrap();
    let (cto_bearer, _, _, _) = login_as(&app, "cto@technova.example", "exec-cto").await;

    // C-Level creates a delegated tier-50 team-scoped role manager.
    let create_delegated = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/rbac/roles")
                .header(header::AUTHORIZATION, format!("Bearer {cto_bearer}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "id": "delegated_role_mgr",
                        "label": "Delegated Role Manager",
                        "tier": 50,
                        "scope": "team",
                        "inherits": ["team_lead"],
                        "visibleRoleIds": ["delegated_role_mgr", "team_lead", "team"],
                        "permissions": ["roles:manage"]
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(create_delegated.status(), StatusCode::CREATED);

    let delegated_hash = hash_passcode("del-mgr-pass").unwrap();
    sqlx::query(
        "INSERT INTO auth_accounts (id, name, email, title, team, role_id, passcode_hash, active, source)
         VALUES ('acc-del-mgr', 'Delegated Manager', 'del.mgr@technova.example', 'Manager', 'Backend Development', 'delegated_role_mgr', ?, 1, 'custom')",
    )
    .bind(&delegated_hash)
    .execute(&state.pool)
    .await
    .unwrap();

    let (del_bearer, _, _, _) = login_as(&app, "del.mgr@technova.example", "del-mgr-pass").await;

    // 1. Combined escalation attempt from reproduction sequence -> 403
    let escalated = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/rbac/roles")
                .header(header::AUTHORIZATION, format!("Bearer {del_bearer}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "id": "test_marker_escalated",
                        "label": "Test Marker Escalated",
                        "tier": 100,
                        "scope": "all",
                        "inherits": ["c_level"],
                        "visibleRoleIds": ["*"],
                        "permissions": ["accounts:manage", "connectors:manage"]
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(escalated.status(), StatusCode::FORBIDDEN);

    // 2. Higher tier only -> 403
    let higher_tier = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/rbac/roles")
                .header(header::AUTHORIZATION, format!("Bearer {del_bearer}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "id": "too_high_tier",
                        "label": "Too High Tier",
                        "tier": 60,
                        "scope": "team",
                        "inherits": [],
                        "visibleRoleIds": ["team"],
                        "permissions": ["dashboard:view"]
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(higher_tier.status(), StatusCode::FORBIDDEN);

    // 3. Broader scope only -> 403
    let broader_scope = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/rbac/roles")
                .header(header::AUTHORIZATION, format!("Bearer {del_bearer}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "id": "too_broad_scope",
                        "label": "Too Broad Scope",
                        "tier": 50,
                        "scope": "all",
                        "inherits": [],
                        "visibleRoleIds": ["team"],
                        "permissions": ["dashboard:view"]
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(broader_scope.status(), StatusCode::FORBIDDEN);

    // 4. Inheriting c_level -> 403
    let inherit_clevel = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/rbac/roles")
                .header(header::AUTHORIZATION, format!("Bearer {del_bearer}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "id": "inherit_exec",
                        "label": "Inherit Exec",
                        "tier": 50,
                        "scope": "team",
                        "inherits": ["c_level"],
                        "visibleRoleIds": ["team"],
                        "permissions": ["dashboard:view"]
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(inherit_clevel.status(), StatusCode::FORBIDDEN);

    // 5. Inheriting a lower-tier role that holds unheld permissions -> 403
    let auditor_role = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/rbac/roles")
                .header(header::AUTHORIZATION, format!("Bearer {cto_bearer}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "id": "low_tier_auditor",
                        "label": "Low Tier Auditor",
                        "tier": 45,
                        "scope": "team",
                        "inherits": [],
                        "visibleRoleIds": ["team"],
                        "permissions": ["audit:read"]
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(auditor_role.status(), StatusCode::CREATED);

    let inherit_unheld_perm = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/rbac/roles")
                .header(header::AUTHORIZATION, format!("Bearer {del_bearer}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "id": "sneaky_auditor",
                        "label": "Sneaky Auditor",
                        "tier": 45,
                        "scope": "team",
                        "inherits": ["low_tier_auditor"],
                        "visibleRoleIds": ["team"],
                        "permissions": ["dashboard:view"]
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(inherit_unheld_perm.status(), StatusCode::FORBIDDEN);

    // 6. Wildcard visibility without holding "*" -> 403
    let wildcard_vis = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/rbac/roles")
                .header(header::AUTHORIZATION, format!("Bearer {del_bearer}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "id": "wildcard_vis",
                        "label": "Wildcard Vis",
                        "tier": 40,
                        "scope": "team",
                        "inherits": [],
                        "visibleRoleIds": ["*"],
                        "permissions": ["dashboard:view"]
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(wildcard_vis.status(), StatusCode::FORBIDDEN);

    // 7. Visible role outside caller's effective visible roles -> 403
    let extra_vis = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/rbac/roles")
                .header(header::AUTHORIZATION, format!("Bearer {del_bearer}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "id": "extra_vis",
                        "label": "Extra Vis",
                        "tier": 40,
                        "scope": "team",
                        "inherits": [],
                        "visibleRoleIds": ["manager"],
                        "permissions": ["dashboard:view"]
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(extra_vis.status(), StatusCode::FORBIDDEN);

    // 8. Unheld permissions -> 403
    let unheld_perms = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/rbac/roles")
                .header(header::AUTHORIZATION, format!("Bearer {del_bearer}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "id": "unheld_perms",
                        "label": "Unheld Perms",
                        "tier": 40,
                        "scope": "team",
                        "inherits": [],
                        "visibleRoleIds": ["team"],
                        "permissions": ["accounts:manage"]
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(unheld_perms.status(), StatusCode::FORBIDDEN);

    // 9. Unknown permission, self-inheritance, unknown inherit, unknown visible -> 400
    for payload in [
        json!({
            "id": "bad_perm",
            "label": "Bad Perm",
            "tier": 30,
            "scope": "team",
            "permissions": ["not:a_real_perm"]
        }),
        json!({
            "id": "self_loop",
            "label": "Self Loop",
            "tier": 30,
            "scope": "team",
            "inherits": ["self_loop"],
            "permissions": ["dashboard:view"]
        }),
        json!({
            "id": "bad_inherit",
            "label": "Bad Inherit",
            "tier": 30,
            "scope": "team",
            "inherits": ["nonexistent_role"],
            "permissions": ["dashboard:view"]
        }),
        json!({
            "id": "bad_vis",
            "label": "Bad Vis",
            "tier": 30,
            "scope": "team",
            "visibleRoleIds": ["nonexistent_role"],
            "permissions": ["dashboard:view"]
        }),
    ] {
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/rbac/roles")
                    .header(header::AUTHORIZATION, format!("Bearer {del_bearer}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(payload.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::BAD_REQUEST);
    }

    // 10. Empty permissions default is validated against caller's effective permissions
    let min_role = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/rbac/roles")
                .header(header::AUTHORIZATION, format!("Bearer {cto_bearer}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "id": "minimal_role_mgr",
                        "label": "Minimal Role Manager",
                        "tier": 30,
                        "scope": "team",
                        "inherits": [],
                        "visibleRoleIds": ["minimal_role_mgr"],
                        "permissions": ["roles:manage"]
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(min_role.status(), StatusCode::CREATED);

    let min_hash = hash_passcode("min-mgr-pass").unwrap();
    sqlx::query(
        "INSERT INTO auth_accounts (id, name, email, title, team, role_id, passcode_hash, active, source)
         VALUES ('acc-min-mgr', 'Minimal Manager', 'min.mgr@technova.example', 'Manager', 'Backend Development', 'minimal_role_mgr', ?, 1, 'custom')",
    )
    .bind(&min_hash)
    .execute(&state.pool)
    .await
    .unwrap();
    let (min_bearer, _, _, _) = login_as(&app, "min.mgr@technova.example", "min-mgr-pass").await;

    let default_perm_escalation = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/rbac/roles")
                .header(header::AUTHORIZATION, format!("Bearer {min_bearer}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "id": "default_perm_attempt",
                        "label": "Default Perm Attempt",
                        "tier": 20,
                        "scope": "team",
                        "inherits": [],
                        "visibleRoleIds": [],
                        "permissions": []
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(default_perm_escalation.status(), StatusCode::FORBIDDEN);

    // 11. Valid delegated role creation with default self-referencing visibleRoleIds succeeds
    let valid_custom = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/rbac/roles")
                .header(header::AUTHORIZATION, format!("Bearer {del_bearer}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "id": "qa_sub_role",
                        "label": "QA Sub Role",
                        "tier": 40,
                        "scope": "team",
                        "inherits": ["team"],
                        "visibleRoleIds": [],
                        "permissions": ["dashboard:view", "brief:read"]
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(valid_custom.status(), StatusCode::CREATED);

    let del_valid = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::DELETE)
                .uri("/api/rbac/roles/qa_sub_role")
                .header(header::AUTHORIZATION, format!("Bearer {del_bearer}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(del_valid.status(), StatusCode::OK);
}

#[tokio::test]
async fn test_rbac_delete_role_protects_builtin_higher_tier_and_referenced_roles() {
    let dir = TempDir::new().unwrap();
    let (app, state) = build_app(test_config(&dir, RunMode::Local)).await.unwrap();
    let (cto_bearer, _, _, _) = login_as(&app, "cto@technova.example", "exec-cto").await;

    // Record baseline c_level effectivePermissions count
    let initial_roles_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri("/api/rbac/roles")
                .header(header::AUTHORIZATION, format!("Bearer {cto_bearer}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(initial_roles_res.status(), StatusCode::OK);
    let initial_roles = body_json(initial_roles_res).await;
    let initial_clevel_perms = initial_roles["roles"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == "c_level")
        .unwrap()["effectivePermissions"]
        .as_array()
        .unwrap()
        .len();
    assert!(initial_clevel_perms >= 18);

    // Remove account reference to built-in `vp` role (reproduction precondition)
    sqlx::query("DELETE FROM auth_accounts WHERE role_id = 'vp'")
        .execute(&state.pool)
        .await
        .unwrap();

    // Create delegated tier-50 role manager account
    let create_delegated = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/rbac/roles")
                .header(header::AUTHORIZATION, format!("Bearer {cto_bearer}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "id": "delegated_del_mgr",
                        "label": "Delegated Delete Manager",
                        "tier": 50,
                        "scope": "team",
                        "inherits": ["team_lead"],
                        "visibleRoleIds": ["delegated_del_mgr", "team_lead", "team"],
                        "permissions": ["roles:manage"]
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(create_delegated.status(), StatusCode::CREATED);

    let del_hash = hash_passcode("del-mgr-2").unwrap();
    sqlx::query(
        "INSERT INTO auth_accounts (id, name, email, title, team, role_id, passcode_hash, active, source)
         VALUES ('acc-del-mgr-2', 'Delegated Del Mgr', 'del.mgr2@technova.example', 'Manager', 'Backend Development', 'delegated_del_mgr', ?, 1, 'custom')",
    )
    .bind(&del_hash)
    .execute(&state.pool)
    .await
    .unwrap();
    let (del_bearer, _, _, _) = login_as(&app, "del.mgr2@technova.example", "del-mgr-2").await;

    // 1. Tier-50 caller attempting to delete built-in higher-tier `vp` -> 403
    let del_vp_by_tier50 = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::DELETE)
                .uri("/api/rbac/roles/vp")
                .header(header::AUTHORIZATION, format!("Bearer {del_bearer}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(del_vp_by_tier50.status(), StatusCode::FORBIDDEN);

    // 2. C-Level attempting to delete built-in `vp` (unreferenced by accounts) -> 409
    let del_vp_by_cto = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::DELETE)
                .uri("/api/rbac/roles/vp")
                .header(header::AUTHORIZATION, format!("Bearer {cto_bearer}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(del_vp_by_cto.status(), StatusCode::CONFLICT);

    // Verify c_level retains all effectivePermissions intact
    let after_roles_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri("/api/rbac/roles")
                .header(header::AUTHORIZATION, format!("Bearer {cto_bearer}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let after_roles = body_json(after_roles_res).await;
    let after_clevel_perms = after_roles["roles"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == "c_level")
        .unwrap()["effectivePermissions"]
        .as_array()
        .unwrap()
        .len();
    assert_eq!(after_clevel_perms, initial_clevel_perms);

    // 3. Higher-tier custom role cannot be deleted by lower-tier caller -> 403
    let create_high = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/rbac/roles")
                .header(header::AUTHORIZATION, format!("Bearer {cto_bearer}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "id": "custom_exec_advisor",
                        "label": "Custom Exec Advisor",
                        "tier": 80,
                        "scope": "all",
                        "visibleRoleIds": ["team"],
                        "permissions": ["dashboard:view"]
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(create_high.status(), StatusCode::CREATED);

    let del_high_by_tier50 = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::DELETE)
                .uri("/api/rbac/roles/custom_exec_advisor")
                .header(header::AUTHORIZATION, format!("Bearer {del_bearer}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(del_high_by_tier50.status(), StatusCode::FORBIDDEN);

    // C-Level can delete unused custom role -> 200
    let del_high_by_cto = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::DELETE)
                .uri("/api/rbac/roles/custom_exec_advisor")
                .header(header::AUTHORIZATION, format!("Bearer {cto_bearer}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(del_high_by_cto.status(), StatusCode::OK);

    // 4. Custom role inherited by another role -> 409
    for payload in [
        json!({
            "id": "custom_parent",
            "label": "Custom Parent",
            "tier": 30,
            "scope": "team",
            "visibleRoleIds": ["team"],
            "permissions": ["dashboard:view"]
        }),
        json!({
            "id": "custom_child",
            "label": "Custom Child",
            "tier": 35,
            "scope": "team",
            "inherits": ["custom_parent"],
            "visibleRoleIds": ["team"],
            "permissions": ["brief:read"]
        }),
    ] {
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/rbac/roles")
                    .header(header::AUTHORIZATION, format!("Bearer {cto_bearer}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(payload.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::CREATED);
    }

    let del_inherited = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::DELETE)
                .uri("/api/rbac/roles/custom_parent")
                .header(header::AUTHORIZATION, format!("Bearer {cto_bearer}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(del_inherited.status(), StatusCode::CONFLICT);

    // 5. Custom role referenced in another role's visibleRoleIds -> 409
    for payload in [
        json!({
            "id": "custom_vis_target",
            "label": "Custom Vis Target",
            "tier": 30,
            "scope": "team",
            "visibleRoleIds": ["custom_vis_target"],
            "permissions": ["dashboard:view"]
        }),
        json!({
            "id": "custom_vis_viewer",
            "label": "Custom Vis Viewer",
            "tier": 35,
            "scope": "team",
            "visibleRoleIds": ["custom_vis_target"],
            "permissions": ["dashboard:view"]
        }),
    ] {
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/rbac/roles")
                    .header(header::AUTHORIZATION, format!("Bearer {cto_bearer}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(payload.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::CREATED);
    }

    let del_vis_target = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::DELETE)
                .uri("/api/rbac/roles/custom_vis_target")
                .header(header::AUTHORIZATION, format!("Bearer {cto_bearer}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(del_vis_target.status(), StatusCode::CONFLICT);

    // 6. Custom role referenced in role_rules -> 409
    let create_rule_role = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/rbac/roles")
                .header(header::AUTHORIZATION, format!("Bearer {cto_bearer}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "id": "custom_rule_role",
                        "label": "Custom Rule Role",
                        "tier": 30,
                        "scope": "team",
                        "visibleRoleIds": ["custom_rule_role"],
                        "permissions": ["dashboard:view"]
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(create_rule_role.status(), StatusCode::CREATED);

    sqlx::query("INSERT INTO role_rules (role_id, match_terms, priority) VALUES ('custom_rule_role', '[\"custom\"]', 99)")
        .execute(&state.pool)
        .await
        .unwrap();

    let del_rule_role = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::DELETE)
                .uri("/api/rbac/roles/custom_rule_role")
                .header(header::AUTHORIZATION, format!("Bearer {cto_bearer}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(del_rule_role.status(), StatusCode::CONFLICT);
}
