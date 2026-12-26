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
        mcp_default_timeout_secs: 30,
        mcp_max_timeout_secs: 120,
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
        .validate_production(None, Some("valid-webhook-val"), Some("valid-internal-val"))
        .is_err());
    assert!(cfg
        .validate_production(Some(&"a".repeat(32)), None, Some("valid-internal-val"))
        .is_err());
    assert!(cfg
        .validate_production(Some(&"a".repeat(32)), Some("valid-webhook-val"), None)
        .is_err());
    assert!(cfg
        .validate_production(
            Some(&"a".repeat(32)),
            Some("valid-webhook-val"),
            Some("valid-internal-val"),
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
async fn test_mcp_rbac_secret_masking_approval_and_cancellation_forwarding() {
    use axum::{
        extract::Path as AxumPath, http::HeaderMap, routing::post as axum_post, Json as AxumJson,
        Router as AxumRouter,
    };
    use std::sync::{Arc, Mutex};

    let received_calls: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let cancelled_ids: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));

    let calls_ref = received_calls.clone();
    let cancel_ref = cancelled_ids.clone();

    let mock_ai = AxumRouter::new()
        .route(
            "/internal/mcp/servers/test",
            axum_post(
                move |headers: HeaderMap, AxumJson(body): AxumJson<Value>| async move {
                    assert_eq!(
                        headers
                            .get("x-standly-internal-token")
                            .and_then(|v| v.to_str().ok()),
                        Some("test-int")
                    );
                    assert_eq!(body["secrets"]["bearer_token"], "demo-val");
                    AxumJson(json!({
                        "ok": true,
                        "message": "Connected via streamable_http; discovered 2 tools",
                        "protocol_version": "2025-11-25",
                        "server_info": { "name": "mock-upstream", "version": "1.0.0" },
                        "capabilities": { "tools": {} },
                        "tools": [
                            {
                                "name": "read_status",
                                "description": "Read status",
                                "input_schema": { "type": "object", "properties": {} }
                            },
                            {
                                "name": "deploy_prod",
                                "description": "Deploy to prod",
                                "input_schema": { "type": "object", "properties": {} }
                            }
                        ],
                        "latency_ms": 12.5
                    }))
                },
            ),
        )
        .route(
            "/internal/mcp/servers/call",
            axum_post(move |headers: HeaderMap, AxumJson(body): AxumJson<Value>| {
                let calls = calls_ref.clone();
                async move {
                    assert_eq!(
                        headers
                            .get("x-standly-internal-token")
                            .and_then(|v| v.to_str().ok()),
                        Some("test-int")
                    );
                    let tool = body["tool_name"].as_str().unwrap_or("").to_string();
                    calls.lock().unwrap().push(tool.clone());
                    AxumJson(json!({
                        "ok": true,
                        "call_id": body["call_id"],
                        "tool_name": tool,
                        "is_error": false,
                        "content": [{ "type": "text", "text": "executed" }],
                        "structured_content": { "status": "ok" },
                        "duration_ms": 4.2
                    }))
                }
            }),
        )
        .route(
            "/internal/mcp/calls/:call_id/cancel",
            axum_post(
                move |headers: HeaderMap, AxumPath(call_id): AxumPath<String>| {
                    let cancels = cancel_ref.clone();
                    async move {
                        assert_eq!(
                            headers
                                .get("x-standly-internal-token")
                                .and_then(|v| v.to_str().ok()),
                            Some("test-int")
                        );
                        cancels.lock().unwrap().push(call_id.clone());
                        AxumJson(json!({ "cancelled": true, "call_id": call_id }))
                    }
                },
            ),
        )
        .route(
            "/internal/mcp/server",
            axum_post(
                |headers: HeaderMap, AxumJson(body): AxumJson<Value>| async move {
                    assert_eq!(
                        headers
                            .get("x-standly-internal-token")
                            .and_then(|v| v.to_str().ok()),
                        Some("test-int")
                    );
                    AxumJson(json!({
                        "jsonrpc": "2.0",
                        "id": body["id"],
                        "result": { "tools": [{ "name": "standup-extraction" }] }
                    }))
                },
            ),
        );

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let ai_addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, mock_ai).await.unwrap();
    });

    let dir = TempDir::new().unwrap();
    let mut cfg = test_config(&dir, RunMode::Demo);
    cfg.ai_service_url = format!("http://{ai_addr}");
    let (app, state) = build_app(cfg).await.unwrap();

    // 1. Unauthenticated requests rejected with 401
    let unauth = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/mcp/servers")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(unauth.status(), StatusCode::UNAUTHORIZED);

    let (cto_token, _, _, _) = login_as(&app, "cto@technova.example", "exec-cto").await;
    let (lead_token, _, _, _) = login_as(&app, "rahul.sharma@technova.example", "lead-be").await;
    let (team_token, _, _, _) = login_as(&app, "divya.rao@technova.example", "team-fe").await;

    // 2. Team contributor lacks connectors:manage and skills:run -> 403 on list, create, rpc
    let team_list = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/mcp/servers")
                .header(header::AUTHORIZATION, format!("Bearer {team_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(team_list.status(), StatusCode::FORBIDDEN);

    let team_rpc = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/mcp/rpc")
                .header(header::AUTHORIZATION, format!("Bearer {team_token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(team_rpc.status(), StatusCode::FORBIDDEN);

    // 3. Team lead cannot create MCP servers (lacks connectors:manage) -> 403
    let lead_create = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/mcp/servers")
                .header(header::AUTHORIZATION, format!("Bearer {lead_token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "name": "Lead Server",
                        "transport": "streamable_http",
                        "endpoint_url": "http://127.0.0.1:9999/mcp"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(lead_create.status(), StatusCode::FORBIDDEN);

    // 4. CTO creates MCP server with secret & approval rule; secret is masked in response & encrypted at rest
    let create_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/mcp/servers")
                .header(header::AUTHORIZATION, format!("Bearer {cto_token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "name": "External Ops MCP",
                        "transport": "streamable_http",
                        "endpoint_url": "http://127.0.0.1:9999/mcp",
                        "secrets": { "bearer_token": "demo-val" },
                        "timeout_seconds": 45,
                        "approval_required_tools": ["deploy_prod"]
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
    assert_eq!(created["server"]["secrets"]["bearer_token"], "••••••••");
    assert!(!created.to_string().contains("demo-val"));

    let stored_enc: String =
        sqlx::query_scalar("SELECT secrets_encrypted FROM mcp_servers WHERE id = ?")
            .bind(&server_id)
            .fetch_one(&state.pool)
            .await
            .unwrap();
    assert!(!stored_enc.is_empty() && !stored_enc.contains("demo-val"));

    // 5. CTO tests connection; discovered tools saved
    let test_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri(format!("/api/mcp/servers/{server_id}/test"))
                .header(header::AUTHORIZATION, format!("Bearer {cto_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(test_res.status(), StatusCode::OK);
    let tested = body_json(test_res).await;
    assert_eq!(tested["result"]["ok"], true);
    assert_eq!(
        tested["server"]["discovered_tools"]
            .as_array()
            .unwrap()
            .len(),
        2
    );

    // 6. Team contributor still cannot invoke tools -> 403
    let team_call = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri(format!(
                    "/api/mcp/servers/{server_id}/tools/read_status/call"
                ))
                .header(header::AUTHORIZATION, format!("Bearer {team_token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({ "arguments": {} }).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(team_call.status(), StatusCode::FORBIDDEN);

    // 7. Team lead invokes approval-gated tool -> 409 approval_required; AI service not called
    let gated_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri(format!(
                    "/api/mcp/servers/{server_id}/tools/deploy_prod/call"
                ))
                .header(header::AUTHORIZATION, format!("Bearer {lead_token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({ "arguments": {} }).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(gated_res.status(), StatusCode::CONFLICT);
    let gated_body = body_json(gated_res).await;
    assert_eq!(gated_body["approval_required"], true);
    let approval_id = gated_body["approval_id"].as_str().unwrap().to_string();
    assert!(received_calls.lock().unwrap().is_empty());

    // 8. CTO approves the pending request; team lead retries with approval_id -> 200 OK
    let approve_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri(format!("/api/mcp/approvals/{approval_id}/decide"))
                .header(header::AUTHORIZATION, format!("Bearer {cto_token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "decision": "approved", "note": "Looks good" }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(approve_res.status(), StatusCode::OK);

    let approved_call = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri(format!(
                    "/api/mcp/servers/{server_id}/tools/deploy_prod/call"
                ))
                .header(header::AUTHORIZATION, format!("Bearer {lead_token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "arguments": {},
                        "approval_id": approval_id,
                        "call_id": "call-42",
                        "timeout_seconds": 60
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(approved_call.status(), StatusCode::OK);
    assert_eq!(received_calls.lock().unwrap().as_slice(), &["deploy_prod"]);

    // 9. Cancellation forwarding to ai-service
    let cancel_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/mcp/calls/call-99/cancel")
                .header(header::AUTHORIZATION, format!("Bearer {lead_token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({ "reason": "user_aborted" }).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(cancel_res.status(), StatusCode::OK);
    let cancel_body = body_json(cancel_res).await;
    assert_eq!(cancel_body["cancelled"], true);
    assert_eq!(cancelled_ids.lock().unwrap().as_slice(), &["call-99"]);

    // 10. Authenticated MCP JSON-RPC proxy to Standly skills server
    let rpc_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/mcp/rpc")
                .header(header::AUTHORIZATION, format!("Bearer {lead_token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({"jsonrpc": "2.0", "id": 7, "method": "tools/list"}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(rpc_res.status(), StatusCode::OK);
    let rpc_body = body_json(rpc_res).await;
    assert_eq!(rpc_body["id"], 7);

    // 11. Audit log captured all MCP governance events
    let actions: Vec<(String,)> =
        sqlx::query_as("SELECT action FROM audit_log WHERE action LIKE 'mcp_%'")
            .fetch_all(&state.pool)
            .await
            .unwrap();
    let action_set: std::collections::HashSet<String> = actions.into_iter().map(|(a,)| a).collect();
    for expected in [
        "mcp_server_created",
        "mcp_server_tested",
        "mcp_tool_approval_requested",
        "mcp_approval_decided",
        "mcp_tool_invoked",
        "mcp_call_cancelled",
        "mcp_server_rpc",
    ] {
        assert!(
            action_set.contains(expected),
            "missing audit_log action '{expected}'"
        );
    }
}
