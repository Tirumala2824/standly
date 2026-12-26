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

    // Configure Bolna via database connector (no env vars set)
    let db_wh_sec = "db-wh-sec-1";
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
                        "name": "Primary Bolna",
                        "enabled": true,
                        "config": {
                            "base_url": mock_base_url,
                            "agent_id": "agent-standup-1",
                            "from_number": "+911234567890"
                        },
                        "secrets": {
                            "api_key": "bolna-key-1",
                            "webhook_secret": db_wh_sec
                        }
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(create_conn.status(), StatusCode::CREATED);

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
    assert_eq!(status_body["config_source"], "connector");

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
