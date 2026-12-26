use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use sqlx::{Row, SqlitePool};
use standly_api::build_app;
use standly_api::config::{Config, RunMode};
use standly_api::connectors::crypto::encrypt_secrets;
use standly_domain::{
    AuthUser, Evidence, Insight, InsightKind, InsightSeverity, InsightState, InsightStatus,
    ResolvedRole, ReviewDecision,
};
use standly_storage::{calls, commitments, db, employees, insights};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{LazyLock, Once};
use std::time::Instant;
use tempfile::TempDir;
use tokio::sync::Mutex;
use tower::ServiceExt;
use tracing_subscriber::layer::SubscriberExt;

static QUERY_COUNTER: AtomicUsize = AtomicUsize::new(0);
static SUBSCRIBER_INIT: Once = Once::new();
static TEST_SERIAL_LOCK: LazyLock<Mutex<()>> = LazyLock::new(|| Mutex::new(()));

struct GlobalQueryCounterLayer;

impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for GlobalQueryCounterLayer {
    fn on_event(
        &self,
        event: &tracing::Event<'_>,
        _ctx: tracing_subscriber::layer::Context<'_, S>,
    ) {
        if event.metadata().target() == "sqlx::query" {
            QUERY_COUNTER.fetch_add(1, Ordering::SeqCst);
        }
    }
}

fn ensure_query_counter_installed() {
    SUBSCRIBER_INIT.call_once(|| {
        let subscriber = tracing_subscriber::registry().with(GlobalQueryCounterLayer);
        let _ = tracing::subscriber::set_global_default(subscriber);
    });
}

async fn count_queries<F, Fut, T>(f: F) -> (T, usize, f64)
where
    F: FnOnce() -> Fut,
    Fut: std::future::Future<Output = T>,
{
    ensure_query_counter_installed();
    let before = QUERY_COUNTER.load(Ordering::SeqCst);
    let start = Instant::now();
    let res = f().await;
    let elapsed_ms = start.elapsed().as_secs_f64() * 1000.0;
    let after = QUERY_COUNTER.load(Ordering::SeqCst);
    (res, after - before, elapsed_ms)
}

fn test_config(dir: &TempDir) -> Config {
    Config {
        mode: RunMode::Local,
        bind_addr: "127.0.0.1:0".into(),
        db_path: dir.path().join("perf.db"),
        seeds_dir: std::path::PathBuf::from("../seeds"),
        ai_service_url: "http://127.0.0.1:19999".into(),
        internal_token: "test-int".into(),
        session_secret: "a".repeat(64),
        connector_encryption_key: "c".repeat(64),
        bolna_webhook_secret: None,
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

fn admin_user() -> AuthUser {
    AuthUser {
        session_id: "sess-bench".into(),
        account_id: "acc-admin".into(),
        email: "admin@standly.local".into(),
        name: "Bench Admin".into(),
        title: "CTO".into(),
        team: "Engineering".into(),
        role: ResolvedRole {
            id: "cto".into(),
            label: "CTO".into(),
            group: "executive".into(),
            tier: 100,
            scope: "all".into(),
            tone: "#c8ff3e".into(),
            inherits: vec![],
            visible_role_ids: vec![
                "cto".into(),
                "vp".into(),
                "em".into(),
                "tl".into(),
                "ic".into(),
            ],
            permissions: vec![
                "calls:read_all".into(),
                "connectors:read".into(),
                "connectors:approve".into(),
                "commitments:verify".into(),
            ],
            effective_permissions: vec![
                "calls:read_all".into(),
                "connectors:read".into(),
                "connectors:approve".into(),
                "commitments:verify".into(),
            ],
            effective_visible_role_ids: vec![
                "cto".into(),
                "vp".into(),
                "em".into(),
                "tl".into(),
                "ic".into(),
            ],
        },
    }
}

fn make_insight(subject_key: &str, emp_name: &str, update_id: i64, cited: bool) -> Insight {
    Insight {
        id: String::new(),
        kind: InsightKind::DelayedCommitment,
        status: InsightStatus::Confirmed,
        severity: InsightSeverity::Medium,
        title: format!("Delayed item {subject_key}"),
        body: "Delayed body".into(),
        employees: vec![emp_name.to_string()],
        employee_ids: None,
        candidates: None,
        evidence: if cited {
            vec![Evidence {
                update_id,
                call_id: None,
                employee: emp_name.to_string(),
                update_date: Some("2026-02-01".into()),
                quote: "Still blocked".into(),
                subject: None,
            }]
        } else {
            vec![]
        },
        recommended_action: "Follow up".into(),
        review: None,
        review_history: None,
        state: None,
        edited_summary: None,
        new_evidence_since_review: None,
        first_seen_date: None,
        last_seen_date: None,
        is_new: None,
        needs_review: None,
        days_reported: None,
        first_seen: None,
        commitment_id: None,
        subject_key: Some(subject_key.to_string()),
        actions: None,
    }
}

struct SeededDataset {
    allowed_ids: HashSet<i64>,
    allowed_names: HashSet<String>,
    insight_candidates: Vec<Insight>,
}

#[allow(clippy::too_many_arguments)]
async fn seed_dataset(
    pool: &SqlitePool,
    num_employees: usize,
    num_days: usize,
    commitments_per_emp: usize,
    events_per_commitment: usize,
    num_insights: usize,
    num_connectors: usize,
    num_webhooks: usize,
    num_corrections: usize,
) -> SeededDataset {
    let mut tx = pool.begin().await.unwrap();

    sqlx::query("DELETE FROM corrections")
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("DELETE FROM webhook_events")
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("DELETE FROM commitment_events")
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("DELETE FROM commitments")
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("DELETE FROM updates")
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("DELETE FROM calls")
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("DELETE FROM insight_reviews")
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("DELETE FROM connectors")
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("DELETE FROM employees")
        .execute(&mut *tx)
        .await
        .unwrap();

    let mut emp_ids = Vec::with_capacity(num_employees);
    let mut allowed_ids = HashSet::new();
    let mut allowed_names = HashSet::new();

    for i in 0..num_employees {
        let name = format!("Engineer {i:03}");
        let phone = format!("+91900000{:04}", i);
        let res = sqlx::query(
            "INSERT INTO employees (team_id, name, phone, role, consent) VALUES (1, ?, ?, 'Backend Engineer', 1)",
        )
        .bind(&name)
        .bind(&phone)
        .execute(&mut *tx)
        .await
        .unwrap();
        let eid = res.last_insert_rowid();
        emp_ids.push((eid, name.clone()));
        allowed_ids.insert(eid);
        allowed_names.insert(name.to_lowercase());
    }

    let mut update_ids = Vec::with_capacity(num_employees * num_days);
    let mut exec_ids = Vec::with_capacity(num_employees * num_days);

    for day_idx in 0..num_days {
        let day = format!("2026-{:02}-{:02}", 1 + (day_idx / 28), 1 + (day_idx % 28));
        for (eid, _) in &emp_ids {
            let exec_id = format!("exec-{eid}-{day_idx}");
            let call_res = sqlx::query(
                "INSERT INTO calls (employee_id, execution_id, status, source, call_date, duration_seconds, processing_status)
                 VALUES (?, ?, 'completed', 'simulated', ?, 120.0, 'completed')",
            )
            .bind(*eid)
            .bind(&exec_id)
            .bind(&day)
            .execute(&mut *tx)
            .await
            .unwrap();
            let call_id = call_res.last_insert_rowid();
            exec_ids.push(exec_id);

            let upd_res = sqlx::query(
                "INSERT INTO updates (employee_id, call_id, update_date, yesterday_update, today_plan, blockers)
                 VALUES (?, ?, ?, 'Worked on API', 'Ship feature', '[]')",
            )
            .bind(*eid)
            .bind(call_id)
            .bind(&day)
            .execute(&mut *tx)
            .await
            .unwrap();
            update_ids.push(upd_res.last_insert_rowid());
        }
    }

    for (emp_idx, (eid, _)) in emp_ids.iter().enumerate() {
        for c_idx in 0..commitments_per_emp {
            let src_upd = update_ids.get(emp_idx).copied();
            let c_res = sqlx::query(
                "INSERT INTO commitments (employee_id, source_update_id, description, expected_date, status)
                 VALUES (?, ?, ?, '2026-03-10', 'open')",
            )
            .bind(*eid)
            .bind(src_upd)
            .bind(format!("Commitment {emp_idx}-{c_idx}"))
            .execute(&mut *tx)
            .await
            .unwrap();
            let cid = c_res.last_insert_rowid();
            for ev_idx in 0..events_per_commitment {
                sqlx::query(
                    "INSERT INTO commitment_events (commitment_id, status, note, source_update_id, event_date, actor)
                     VALUES (?, 'in_progress', ?, ?, '2026-02-01', 'standly')",
                )
                .bind(cid)
                .bind(format!("Event {ev_idx}"))
                .bind(src_upd)
                .execute(&mut *tx)
                .await
                .unwrap();
            }
        }
    }

    let mut insight_candidates = Vec::with_capacity(num_insights);
    for i in 0..num_insights {
        let subject_key = format!("delayed-commitment-{i}");
        let ins_id = insights::stable_insight_id(&subject_key);
        let emp_name = emp_ids[i % emp_ids.len()].1.clone();
        sqlx::query(
            "INSERT INTO insight_reviews (insight_id, kind, decision, reason, note, reviewer_id, reviewer_name, insight_snapshot)
             VALUES (?, 'delayed_commitment', 'accepted', NULL, 'looks valid', 'acc-admin', 'Bench Admin', '{}')",
        )
        .bind(&ins_id)
        .execute(&mut *tx)
        .await
        .unwrap();

        insight_candidates.push(make_insight(&subject_key, &emp_name, update_ids[0], true));
    }

    for i in 0..num_connectors {
        sqlx::query(
            "INSERT INTO connectors (id, kind, name, enabled, team_id, scopes, allowed_roles, require_approval, config_json, secrets_encrypted, created_at)
             VALUES (?, 'webhook', ?, 1, 'Engineering', '[\"dispatch\"]', '[]', 0, '{}', '', datetime('2026-01-01 00:00:00', ?))",
        )
        .bind(format!("conn-{i:04}"))
        .bind(format!("Connector {i}"))
        .bind(format!("+{i} minutes"))
        .execute(&mut *tx)
        .await
        .unwrap();
    }

    for i in 0..num_webhooks {
        let exec_id = &exec_ids[i % exec_ids.len()];
        sqlx::query(
            "INSERT INTO webhook_events (event_id, execution_id, provider_status, result)
             VALUES (?, ?, 'completed', 'ok')",
        )
        .bind(format!("wh-{i:05}"))
        .bind(exec_id)
        .execute(&mut *tx)
        .await
        .unwrap();
    }

    for i in 0..num_corrections {
        let upd_id = update_ids[i % update_ids.len()];
        sqlx::query(
            "INSERT INTO corrections (update_id, field, old_value, new_value, corrected_by)
             VALUES (?, 'today_plan', 'old', 'new', 'Bench Admin')",
        )
        .bind(upd_id)
        .execute(&mut *tx)
        .await
        .unwrap();
    }

    tx.commit().await.unwrap();

    SeededDataset {
        allowed_ids,
        allowed_names,
        insight_candidates,
    }
}

async fn login_as_demo_admin(app: &axum::Router) -> String {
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
    panic!("missing standly_session cookie");
}

async fn eqp_details(pool: &SqlitePool, sql: &str) -> String {
    let rows = sqlx::query(&format!("EXPLAIN QUERY PLAN {sql}"))
        .fetch_all(pool)
        .await
        .unwrap();
    rows.iter()
        .map(|r| r.get::<String, _>("detail"))
        .collect::<Vec<_>>()
        .join(" | ")
}

#[tokio::test]
async fn test_migrations_create_indexes_idempotently_on_fresh_and_existing_db() {
    let _serial = TEST_SERIAL_LOCK.lock().await;
    let expected_indexes = [
        "idx_calls_employee_id",
        "idx_updates_call_id",
        "idx_updates_date_id",
        "idx_commitments_employee_id",
        "idx_commitment_events_commitment_id",
        "idx_webhook_events_execution_received",
        "idx_corrections_update_id",
    ];

    let dir = TempDir::new().unwrap();
    let pool = db::init_pool(&dir.path().join("mig.db")).await.unwrap();

    let fetch_index_names = |pool: SqlitePool| async move {
        let rows = sqlx::query("SELECT name FROM sqlite_master WHERE type = 'index'")
            .fetch_all(&pool)
            .await
            .unwrap();
        rows.into_iter()
            .map(|r| r.get::<String, _>("name"))
            .collect::<HashSet<String>>()
    };

    // Fresh DB has all 7 indexes.
    let fresh_indexes = fetch_index_names(pool.clone()).await;
    for idx in &expected_indexes {
        assert!(
            fresh_indexes.contains(*idx),
            "fresh DB missing index {idx}; got {fresh_indexes:?}"
        );
    }

    // Simulate an existing pre-migration DB by dropping all 7 indexes and re-running run_migrations.
    for idx in &expected_indexes {
        sqlx::query(&format!("DROP INDEX {idx}"))
            .execute(&pool)
            .await
            .unwrap();
    }
    let after_drop = fetch_index_names(pool.clone()).await;
    for idx in &expected_indexes {
        assert!(!after_drop.contains(*idx));
    }

    db::run_migrations(&pool).await.unwrap();
    let upgraded_indexes = fetch_index_names(pool.clone()).await;
    for idx in &expected_indexes {
        assert!(
            upgraded_indexes.contains(*idx),
            "upgraded DB missing index {idx}"
        );
    }

    // Re-running migrations a third time remains idempotent.
    db::run_migrations(&pool).await.unwrap();
}

#[tokio::test]
async fn test_explain_query_plan_uses_indexes_for_all_audited_lookups() {
    let _serial = TEST_SERIAL_LOCK.lock().await;
    let dir = TempDir::new().unwrap();
    let (_app, state) = build_app(test_config(&dir)).await.unwrap();
    seed_dataset(&state.pool, 20, 15, 4, 3, 15, 10, 100, 50).await;

    let cases = [
        (
            "calls by employee_id (shape_employee)",
            "SELECT status, call_date, source FROM calls WHERE employee_id = 1 ORDER BY id DESC LIMIT 1",
            "idx_calls_employee_id",
            "SCAN calls",
        ),
        (
            "calls by employee_id (employee_calls)",
            "SELECT id, status FROM calls WHERE employee_id = 1 ORDER BY id DESC",
            "idx_calls_employee_id",
            "SCAN calls",
        ),
        (
            "updates by call_id (get_call_detail)",
            "SELECT id FROM updates WHERE call_id = 1 LIMIT 1",
            "idx_updates_call_id",
            "SCAN updates",
        ),
        (
            "list_calls pre-aggregated updates join",
            "SELECT c.id, u.update_id FROM calls c JOIN employees e ON e.id = c.employee_id LEFT JOIN (SELECT call_id, MIN(id) AS update_id FROM updates WHERE call_id IS NOT NULL GROUP BY call_id) u ON u.call_id = c.id ORDER BY c.id DESC",
            "idx_updates_call_id",
            "SCAN updates",
        ),
        (
            "updates by update_date range (reports)",
            "SELECT * FROM updates WHERE update_date <= '2026-02-01' ORDER BY update_date, id",
            "idx_updates_date_id",
            "SCAN updates",
        ),
        (
            "updates by update_date exact (timeline)",
            "SELECT u.id FROM updates u WHERE u.update_date = '2026-01-05' ORDER BY u.id DESC",
            "idx_updates_date_id",
            "SCAN updates",
        ),
        (
            "commitments by employee_id (call_context)",
            "SELECT description FROM commitments WHERE employee_id = 1 AND status IN ('open', 'in_progress') ORDER BY id",
            "idx_commitments_employee_id",
            "SCAN commitments",
        ),
        (
            "commitment_events batched IN (fetch_commitments)",
            "SELECT ce.* FROM commitment_events ce LEFT JOIN updates u ON u.id = ce.source_update_id WHERE ce.commitment_id IN (1, 2, 3) ORDER BY ce.commitment_id, ce.id",
            "idx_commitment_events_commitment_id",
            "SCAN ce",
        ),
        (
            "webhook_events by execution_id (get_call_detail)",
            "SELECT event_id, provider_status, result, received_at FROM webhook_events WHERE execution_id = 'exec-1-0' ORDER BY received_at",
            "idx_webhook_events_execution_received",
            "SCAN webhook_events",
        ),
        (
            "corrections by update_id (update_corrections)",
            "SELECT * FROM corrections WHERE update_id = 1 ORDER BY id",
            "idx_corrections_update_id",
            "SCAN corrections",
        ),
        (
            "insight_reviews batched IN (finalize_scoped_insights)",
            "SELECT insight_id, decision FROM (SELECT insight_id, decision, ROW_NUMBER() OVER (PARTITION BY insight_id ORDER BY id DESC) AS rn FROM insight_reviews WHERE insight_id IN ('ins-a', 'ins-b')) AS ranked WHERE rn = 1",
            "idx_insight_reviews",
            "SCAN insight_reviews",
        ),
    ];

    for (label, sql, expected_index, forbidden_scan) in cases {
        let plan = eqp_details(&state.pool, sql).await;
        assert!(
            plan.contains("SEARCH") && plan.contains(expected_index),
            "[{label}] expected indexed SEARCH using {expected_index}, got: {plan}"
        );
        assert!(
            !plan.contains(forbidden_scan),
            "[{label}] unexpected full table scan ({forbidden_scan}), got: {plan}"
        );
    }
}

#[tokio::test]
async fn test_constant_query_counts_as_row_counts_grow() {
    let _serial = TEST_SERIAL_LOCK.lock().await;
    let dir_small = TempDir::new().unwrap();
    let (app_small, state_small) = build_app(test_config(&dir_small)).await.unwrap();
    let sess_small = login_as_demo_admin(&app_small).await;
    let ds_small = seed_dataset(&state_small.pool, 5, 5, 2, 2, 5, 5, 10, 10).await;

    let dir_large = TempDir::new().unwrap();
    let (app_large, state_large) = build_app(test_config(&dir_large)).await.unwrap();
    let sess_large = login_as_demo_admin(&app_large).await;
    let ds_large = seed_dataset(&state_large.pool, 40, 10, 3, 3, 30, 25, 50, 50).await;

    let user = admin_user();

    let (emp_res_s, emp_q_small, _) = count_queries(|| async {
        app_small
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/employees")
                    .header(header::COOKIE, format!("standly_session={sess_small}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap()
    })
    .await;
    assert_eq!(emp_res_s.status(), StatusCode::OK);

    let (emp_res_l, emp_q_large, _) = count_queries(|| async {
        app_large
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/employees")
                    .header(header::COOKIE, format!("standly_session={sess_large}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap()
    })
    .await;
    assert_eq!(emp_res_l.status(), StatusCode::OK);
    assert_eq!(
        emp_q_small, emp_q_large,
        "GET /api/employees query count must be constant regardless of employee count"
    );

    let (_, comm_q_small, _) = count_queries(|| {
        commitments::fetch_commitments(
            &state_small.pool,
            "2026-03-04",
            &ds_small.allowed_ids,
            None,
            true,
        )
    })
    .await;
    let (_, comm_q_large, _) = count_queries(|| {
        commitments::fetch_commitments(
            &state_large.pool,
            "2026-03-04",
            &ds_large.allowed_ids,
            None,
            true,
        )
    })
    .await;
    assert_eq!(comm_q_small, 2);
    assert_eq!(comm_q_large, 2);

    let (_, calls_q_small, _) =
        count_queries(|| calls::list_calls(&state_small.pool, &user, None, "2026-03-04")).await;
    let (_, calls_q_large, _) =
        count_queries(|| calls::list_calls(&state_large.pool, &user, None, "2026-03-04")).await;
    assert_eq!(calls_q_small, 1);
    assert_eq!(calls_q_large, 1);

    let (_, calls_day_q_small, _) = count_queries(|| {
        calls::list_calls(&state_small.pool, &user, Some("2026-01-01"), "2026-03-04")
    })
    .await;
    let (_, calls_day_q_large, _) = count_queries(|| {
        calls::list_calls(&state_large.pool, &user, Some("2026-01-01"), "2026-03-04")
    })
    .await;
    assert_eq!(calls_day_q_small, 1);
    assert_eq!(calls_day_q_large, 1);

    let (_, ins_q_small, _) = count_queries(|| {
        insights::finalize_scoped_insights(
            &state_small.pool,
            "2026-03-04",
            &ds_small.allowed_names,
            ds_small.insight_candidates.clone(),
        )
    })
    .await;
    let (_, ins_q_large, _) = count_queries(|| {
        insights::finalize_scoped_insights(
            &state_large.pool,
            "2026-03-04",
            &ds_large.allowed_names,
            ds_large.insight_candidates.clone(),
        )
    })
    .await;
    assert_eq!(ins_q_small, 1);
    assert_eq!(ins_q_large, 1);

    let empty_names = HashSet::new();
    let (_, ins_q_empty, _) = count_queries(|| {
        insights::finalize_scoped_insights(&state_small.pool, "2026-03-04", &empty_names, vec![])
    })
    .await;
    assert_eq!(ins_q_empty, 0);

    let (conn_res_s, conn_q_small, _) = count_queries(|| async {
        app_small
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/connectors")
                    .header(header::COOKIE, format!("standly_session={sess_small}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap()
    })
    .await;
    assert_eq!(conn_res_s.status(), StatusCode::OK);

    let (conn_res_l, conn_q_large, _) = count_queries(|| async {
        app_large
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/connectors")
                    .header(header::COOKIE, format!("standly_session={sess_large}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap()
    })
    .await;
    assert_eq!(conn_res_l.status(), StatusCode::OK);
    assert_eq!(
        conn_q_small, conn_q_large,
        "GET /api/connectors query count must be constant regardless of connector count"
    );
}

#[tokio::test]
async fn test_batched_queries_preserve_exact_semantics_and_chunking() {
    let _serial = TEST_SERIAL_LOCK.lock().await;
    let dir = TempDir::new().unwrap();
    let cfg = test_config(&dir);
    let enc_key = cfg.connector_encryption_key.clone();
    let (app, state) = build_app(cfg).await.unwrap();
    let session = login_as_demo_admin(&app).await;
    let user = admin_user();

    // Clear pre-seeded rows
    for tbl in [
        "corrections",
        "webhook_events",
        "commitment_events",
        "commitments",
        "updates",
        "calls",
        "insight_reviews",
        "connectors",
        "employees",
    ] {
        sqlx::query(&format!("DELETE FROM {tbl}"))
            .execute(&state.pool)
            .await
            .unwrap();
    }

    // 1. Employees: one with 0 calls, one with 2 calls (verify latest call matches shape_employee)
    let e1 = sqlx::query(
        "INSERT INTO employees (team_id, name, phone, role, consent) VALUES (1, 'Alice Zero', '+911111111111', 'Backend Engineer', 1)",
    )
    .execute(&state.pool)
    .await
    .unwrap()
    .last_insert_rowid();
    let e2 = sqlx::query(
        "INSERT INTO employees (team_id, name, phone, role, consent, skip_date) VALUES (1, 'Bob Two', '+912222222222', 'Frontend Engineer', 1, '2026-03-04')",
    )
    .execute(&state.pool)
    .await
    .unwrap()
    .last_insert_rowid();

    let call_old = sqlx::query(
        "INSERT INTO calls (employee_id, execution_id, status, source, call_date) VALUES (?, 'ex-old', 'failed', 'live', '2026-03-01')",
    )
    .bind(e2)
    .execute(&state.pool)
    .await
    .unwrap()
    .last_insert_rowid();
    let call_new = sqlx::query(
        "INSERT INTO calls (employee_id, execution_id, status, source, call_date) VALUES (?, 'ex-new', 'completed', 'simulated', '2026-03-04')",
    )
    .bind(e2)
    .execute(&state.pool)
    .await
    .unwrap()
    .last_insert_rowid();

    let shaped_e1 = employees::shape_employee(&state.pool, e1, "2026-03-04")
        .await
        .unwrap();
    let shaped_e2 = employees::shape_employee(&state.pool, e2, "2026-03-04")
        .await
        .unwrap();
    assert!(shaped_e1.last_call.is_none());
    assert_eq!(shaped_e2.last_call.as_ref().unwrap().status, "completed");

    let emp_res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/employees")
                .header(header::COOKIE, format!("standly_session={session}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(emp_res.status(), StatusCode::OK);
    let emp_list: Vec<Value> =
        serde_json::from_slice(&emp_res.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(emp_list.len(), 2);
    assert_eq!(emp_list[0]["id"], e1);
    assert!(emp_list[0]["last_call"].is_null());
    assert_eq!(emp_list[1]["id"], e2);
    assert_eq!(emp_list[1]["last_call"]["status"], "completed");
    assert_eq!(emp_list[1]["last_call"]["call_date"], "2026-03-04");
    assert_eq!(emp_list[1]["last_call"]["source"], "simulated");

    // 2. Calls: call_old has 0 updates, call_new has 2 updates -> must return MIN(id) without duplicating call row
    let upd_first = sqlx::query(
        "INSERT INTO updates (employee_id, call_id, update_date, blockers) VALUES (?, ?, '2026-03-04', '[]')",
    )
    .bind(e2)
    .bind(call_new)
    .execute(&state.pool)
    .await
    .unwrap()
    .last_insert_rowid();
    let _upd_second = sqlx::query(
        "INSERT INTO updates (employee_id, call_id, update_date, blockers) VALUES (?, ?, '2026-03-04', '[]')",
    )
    .bind(e2)
    .bind(call_new)
    .execute(&state.pool)
    .await
    .unwrap()
    .last_insert_rowid();

    let all_calls = calls::list_calls(&state.pool, &user, None, "2026-03-04")
        .await
        .unwrap();
    assert_eq!(all_calls.len(), 2);
    assert_eq!(all_calls[0].id, call_new);
    assert_eq!(all_calls[0].update_id, Some(upd_first));
    assert_eq!(all_calls[1].id, call_old);
    assert_eq!(all_calls[1].update_id, None);

    let day_calls = calls::list_calls(&state.pool, &user, Some("2026-03-04"), "2026-03-04")
        .await
        .unwrap();
    assert_eq!(day_calls.len(), 1);
    assert_eq!(day_calls[0].id, call_new);
    assert_eq!(day_calls[0].update_id, Some(upd_first));

    // 3. Commitments: chunking across >500 commitments, including 0-event and multi-event commitments
    let mut tx = state.pool.begin().await.unwrap();
    let mut first_cid = 0i64;
    let mut last_cid = 0i64;
    for i in 0..520 {
        let cid = sqlx::query(
            "INSERT INTO commitments (employee_id, description, status) VALUES (?, ?, 'open')",
        )
        .bind(e1)
        .bind(format!("Chunked commitment {i}"))
        .execute(&mut *tx)
        .await
        .unwrap()
        .last_insert_rowid();
        if i == 0 {
            first_cid = cid;
            // 2 events on first commitment
            sqlx::query("INSERT INTO commitment_events (commitment_id, status, note, actor) VALUES (?, 'open', 'first', 'standly')")
                .bind(cid)
                .execute(&mut *tx)
                .await
                .unwrap();
            sqlx::query("INSERT INTO commitment_events (commitment_id, status, note, actor) VALUES (?, 'in_progress', 'second', 'standly')")
                .bind(cid)
                .execute(&mut *tx)
                .await
                .unwrap();
        } else if i == 519 {
            last_cid = cid;
            // 1 event on 520th commitment (second chunk!)
            sqlx::query("INSERT INTO commitment_events (commitment_id, status, note, actor) VALUES (?, 'reported_done', 'tail', 'standly')")
                .bind(cid)
                .execute(&mut *tx)
                .await
                .unwrap();
        }
    }
    tx.commit().await.unwrap();

    let allowed_ids: HashSet<i64> = [e1, e2].into_iter().collect();
    let (chunked_comms, chunked_comm_q, _) = count_queries(|| {
        commitments::fetch_commitments(&state.pool, "2026-03-04", &allowed_ids, None, true)
    })
    .await;
    let chunked_comms = chunked_comms.unwrap();
    assert_eq!(chunked_comms.len(), 520);
    // 1 commitments query + 2 chunked event queries (500 + 20)
    assert_eq!(chunked_comm_q, 3);
    let first = chunked_comms.iter().find(|c| c.id == first_cid).unwrap();
    let first_events = first.events.as_ref().unwrap();
    assert_eq!(first_events.len(), 2);
    assert_eq!(first_events[0].note.as_deref(), Some("first"));
    assert_eq!(first_events[1].note.as_deref(), Some("second"));
    // Middle commitment with 0 events still gets Some(vec![])
    assert_eq!(chunked_comms[1].events.as_ref().unwrap().len(), 0);
    let last = chunked_comms.iter().find(|c| c.id == last_cid).unwrap();
    assert_eq!(last.events.as_ref().unwrap().len(), 1);
    assert_eq!(
        last.events.as_ref().unwrap()[0].note.as_deref(),
        Some("tail")
    );

    // 4. Insights: multiple reviews (latest wins), uncited excluded, invisible excluded, >500 chunking
    let mut tx = state.pool.begin().await.unwrap();
    let key0 = "chunk-ins-0";
    let id0 = insights::stable_insight_id(key0);
    sqlx::query(
        "INSERT INTO insight_reviews (insight_id, kind, decision, note, reviewer_id, reviewer_name, insight_snapshot)
         VALUES (?, 'delayed_commitment', 'deferred', 'older', 'acc-1', 'Lead', '{}')",
    )
    .bind(&id0)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO insight_reviews (insight_id, kind, decision, note, reviewer_id, reviewer_name, insight_snapshot)
         VALUES (?, 'delayed_commitment', 'resolved', 'latest', 'acc-1', 'Lead', '{}')",
    )
    .bind(&id0)
    .execute(&mut *tx)
    .await
    .unwrap();

    let key_tail = "chunk-ins-515";
    let id_tail = insights::stable_insight_id(key_tail);
    sqlx::query(
        "INSERT INTO insight_reviews (insight_id, kind, decision, note, reviewer_id, reviewer_name, insight_snapshot)
         VALUES (?, 'delayed_commitment', 'dismissed', 'tail-review', 'acc-1', 'Lead', '{}')",
    )
    .bind(&id_tail)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let mut candidates = Vec::new();
    // Uncited candidate (must be dropped)
    candidates.push(make_insight("uncited", "Alice Zero", upd_first, false));
    // Invisible employee candidate (must be dropped)
    candidates.push(make_insight("invisible", "Charlie Hidden", upd_first, true));
    for i in 0..520 {
        candidates.push(make_insight(
            &format!("chunk-ins-{i}"),
            "Alice Zero",
            upd_first,
            true,
        ));
    }

    let allowed_names: HashSet<String> = ["alice zero".to_string()].into_iter().collect();
    let (finalized, ins_chunk_q, _) = count_queries(|| {
        insights::finalize_scoped_insights(&state.pool, "2026-03-04", &allowed_names, candidates)
    })
    .await;
    let finalized = finalized.unwrap();
    assert_eq!(finalized.len(), 520);
    // 520 unique IDs -> 2 chunks (500 + 20)
    assert_eq!(ins_chunk_q, 2);

    let ins0 = finalized.iter().find(|i| i.id == id0).unwrap();
    assert_eq!(ins0.state, Some(InsightState::Resolved));
    assert_eq!(ins0.needs_review, Some(false));
    assert_eq!(
        ins0.review.as_ref().unwrap().decision,
        ReviewDecision::Resolved
    );
    assert_eq!(
        ins0.review.as_ref().unwrap().note.as_deref(),
        Some("latest")
    );

    let ins_unreviewed = finalized
        .iter()
        .find(|i| i.id == insights::stable_insight_id("chunk-ins-1"))
        .unwrap();
    assert_eq!(ins_unreviewed.state, Some(InsightState::Open));
    assert_eq!(ins_unreviewed.needs_review, Some(true));
    assert!(ins_unreviewed.review.is_none());

    let ins_tail = finalized.iter().find(|i| i.id == id_tail).unwrap();
    assert_eq!(ins_tail.state, Some(InsightState::Dismissed));
    assert_eq!(
        ins_tail.review.as_ref().unwrap().note.as_deref(),
        Some("tail-review")
    );

    // 5. Connectors: encrypted secrets masked, config parsed, created_at DESC ordering preserved
    let mut secret_map = HashMap::new();
    secret_map.insert("signing".to_string(), "s3cr3t".to_string());
    let encrypted = encrypt_secrets(&enc_key, &secret_map).unwrap();

    sqlx::query(
        "INSERT INTO connectors (id, kind, name, enabled, team_id, scopes, allowed_roles, require_approval, config_json, secrets_encrypted, created_at)
         VALUES ('conn-older', 'webhook', 'Older', 1, 'Engineering', '[\"dispatch\"]', '[]', 0, '{\"url\":\"https://example.com/1\"}', ?, '2026-01-01 00:00:00')",
    )
    .bind(&encrypted)
    .execute(&state.pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO connectors (id, kind, name, enabled, team_id, scopes, allowed_roles, require_approval, config_json, secrets_encrypted, created_at)
         VALUES ('conn-newer', 'webhook', 'Newer', 1, 'Engineering', '[\"dispatch\"]', '[]', 0, '{\"url\":\"https://example.com/2\"}', '', '2026-02-01 00:00:00')",
    )
    .execute(&state.pool)
    .await
    .unwrap();

    let conn_res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/connectors")
                .header(header::COOKIE, format!("standly_session={session}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(conn_res.status(), StatusCode::OK);
    let conn_body: Value =
        serde_json::from_slice(&conn_res.into_body().collect().await.unwrap().to_bytes()).unwrap();
    let list = conn_body["connectors"].as_array().unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(list[0]["id"], "conn-newer");
    assert_eq!(list[1]["id"], "conn-older");
    assert_eq!(list[1]["config"]["url"], "https://example.com/1");
    assert_eq!(list[1]["secrets"]["signing"], "••••••••");
}

#[tokio::test]
async fn bench_60_day_dataset() {
    let _serial = TEST_SERIAL_LOCK.lock().await;
    let dir = TempDir::new().unwrap();
    let (app, state) = build_app(test_config(&dir)).await.unwrap();
    let session = login_as_demo_admin(&app).await;
    let ds = seed_dataset(&state.pool, 50, 60, 5, 4, 30, 20, 500, 200).await;
    let user = admin_user();

    let (emp_res, emp_q, emp_ms) = count_queries(|| async {
        let req = Request::builder()
            .uri("/api/employees")
            .header(header::COOKIE, format!("standly_session={session}"))
            .body(Body::empty())
            .unwrap();
        app.clone().oneshot(req).await.unwrap()
    })
    .await;
    assert_eq!(emp_res.status(), StatusCode::OK);
    let emps: Vec<Value> =
        serde_json::from_slice(&emp_res.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(emps.len(), 50);

    let (comms, comm_q, comm_ms) = count_queries(|| {
        commitments::fetch_commitments(&state.pool, "2026-03-04", &ds.allowed_ids, None, true)
    })
    .await;
    let comms = comms.unwrap();
    assert_eq!(comms.len(), 250);

    let (all_calls, calls_q, calls_ms) =
        count_queries(|| calls::list_calls(&state.pool, &user, None, "2026-03-04")).await;
    let all_calls = all_calls.unwrap();
    assert_eq!(all_calls.len(), 3000);

    let (day_calls, day_calls_q, day_calls_ms) =
        count_queries(|| calls::list_calls(&state.pool, &user, Some("2026-02-01"), "2026-03-04"))
            .await;
    let day_calls = day_calls.unwrap();
    assert_eq!(day_calls.len(), 50);

    let (ins, ins_q, ins_ms) = count_queries(|| {
        insights::finalize_scoped_insights(
            &state.pool,
            "2026-03-04",
            &ds.allowed_names,
            ds.insight_candidates.clone(),
        )
    })
    .await;
    let ins = ins.unwrap();
    assert_eq!(ins.len(), 30);

    let (conn_res, conn_q, conn_ms) = count_queries(|| async {
        let req = Request::builder()
            .uri("/api/connectors")
            .header(header::COOKIE, format!("standly_session={session}"))
            .body(Body::empty())
            .unwrap();
        app.clone().oneshot(req).await.unwrap()
    })
    .await;
    assert_eq!(conn_res.status(), StatusCode::OK);

    assert!(
        emp_q <= 10,
        "expected constant employee query count, got {emp_q}"
    );
    assert_eq!(comm_q, 2);
    assert_eq!(calls_q, 1);
    assert_eq!(day_calls_q, 1);
    assert_eq!(ins_q, 1);
    assert!(
        conn_q <= 6,
        "expected constant connector query count, got {conn_q}"
    );

    println!("=== 60-DAY SEEDED BENCHMARK (AFTER) ===");
    println!("GET /api/employees (rows=50): queries={emp_q}, time={emp_ms:.2}ms");
    println!("fetch_commitments+events (rows=250): queries={comm_q}, time={comm_ms:.2}ms");
    println!("list_calls unfiltered (rows=3000): queries={calls_q}, time={calls_ms:.2}ms");
    println!("list_calls date-filtered (rows=50): queries={day_calls_q}, time={day_calls_ms:.2}ms");
    println!("finalize_scoped_insights (rows=30): queries={ins_q}, time={ins_ms:.2}ms");
    println!("GET /api/connectors (rows=20): queries={conn_q}, time={conn_ms:.2}ms");
}
