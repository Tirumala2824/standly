use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use sqlx::{Row, SqlitePool};
use standly_domain::{
    AddAliasRequest, AliasResponse, AppError, AppResult, AuthUser, CorrectionCount, DismissReason,
    Insight, InsightKind, InsightReview, InsightReviewCreatedResponse, InsightReviewRequest,
    InsightSeverity, InsightState, QualityByKind, QualityResponse, ReviewDecision,
};
use std::collections::{BTreeMap, HashMap, HashSet};

pub use crate::insights_builder::{
    delayed_commitment_insights, parse_ai_insight, parse_blocker_cluster_insight,
};
use crate::{db::propose_action, map_sqlx_err, rbac};

const LEAD_PERM: &str = "commitments:verify";

pub fn stable_insight_id(subject_key: &str) -> String {
    let mut h = Sha256::new();
    h.update(subject_key.as_bytes());
    format!("ins-{}", &hex::encode(h.finalize())[..12])
}

pub fn parse_review_decision(s: &str) -> Option<ReviewDecision> {
    match s {
        "accepted" => Some(ReviewDecision::Accepted),
        "dismissed" => Some(ReviewDecision::Dismissed),
        "deferred" => Some(ReviewDecision::Deferred),
        "resolved" => Some(ReviewDecision::Resolved),
        "clarification_requested" => Some(ReviewDecision::ClarificationRequested),
        "edited" => Some(ReviewDecision::Edited),
        _ => None,
    }
}

pub fn parse_dismiss_reason(s: &str) -> Option<DismissReason> {
    match s {
        "not_a_dependency" => Some(DismissReason::NotADependency),
        "not_a_blocker" => Some(DismissReason::NotABlocker),
        "already_resolved" => Some(DismissReason::AlreadyResolved),
        "wrong_person" => Some(DismissReason::WrongPerson),
        "wrong_commitment" => Some(DismissReason::WrongCommitment),
        "duplicate" => Some(DismissReason::Duplicate),
        "wrong_recommendation" => Some(DismissReason::WrongRecommendation),
        "other" => Some(DismissReason::Other),
        _ => None,
    }
}

pub async fn finalize_scoped_insights(
    pool: &SqlitePool,
    as_of: &str,
    allowed_names: &HashSet<String>,
    candidates: Vec<Insight>,
) -> AppResult<Vec<Insight>> {
    let mut scoped = Vec::new();
    for mut ins in candidates {
        // CLAUDE.md rule 1: No uncited insight.
        if ins.evidence.is_empty() {
            continue;
        }
        let visible = ins
            .employees
            .iter()
            .any(|name| allowed_names.contains(&name.to_lowercase()));
        if !visible {
            continue;
        }
        let subject_key = ins
            .subject_key
            .clone()
            .unwrap_or_else(|| "unknown".to_string());
        let id = stable_insight_id(&subject_key);

        let latest_review = sqlx::query(
            "SELECT decision, reason, note, edited_summary, reviewer_name, created_at
             FROM insight_reviews WHERE insight_id = ? ORDER BY id DESC LIMIT 1",
        )
        .bind(&id)
        .fetch_optional(pool)
        .await
        .map_err(map_sqlx_err)?;

        let (state, needs_review, review) = if let Some(rev) = latest_review {
            let dec_s: String = rev.get("decision");
            let dec = parse_review_decision(&dec_s).unwrap_or(ReviewDecision::Accepted);
            let st = match dec {
                ReviewDecision::Resolved => InsightState::Resolved,
                ReviewDecision::Dismissed => InsightState::Dismissed,
                ReviewDecision::Deferred => InsightState::Deferred,
                ReviewDecision::ClarificationRequested => InsightState::ClarificationRequested,
                ReviewDecision::Accepted | ReviewDecision::Edited => InsightState::Accepted,
            };
            let reason_s: Option<String> = rev.get("reason");
            let created_at: String = rev.get("created_at");
            (
                st,
                false,
                Some(InsightReview {
                    decision: dec,
                    reason: reason_s.as_deref().and_then(parse_dismiss_reason),
                    note: rev.get("note"),
                    edited_summary: rev.get("edited_summary"),
                    reviewer_name: rev.get("reviewer_name"),
                    reviewed_at: created_at.clone(),
                    created_at: Some(created_at),
                }),
            )
        } else {
            (InsightState::Open, true, None)
        };

        if ins.kind == InsightKind::CircularDependency && ins.employees.len() >= 2 {
            let a = &ins.employees[0];
            let b = &ins.employees[1];
            let desc = format!(
                "Hold a 15-minute sync between {a} and {b} to agree the interface they are both waiting on."
            );
            let _ = propose_action(
                pool,
                "coordinate_sync",
                &desc,
                Some(&id),
                None,
                None,
                &json!({ "employees": [a, b] }),
                Some(as_of),
            )
            .await;
        }

        ins.id = id;
        ins.state = Some(state);
        ins.needs_review = Some(needs_review);
        ins.is_new = Some(true);
        ins.first_seen_date = Some(as_of.to_string());
        ins.last_seen_date = Some(as_of.to_string());
        ins.review = review;
        scoped.push(ins);
    }
    scoped.sort_by(|a, b| {
        let sev_rank = |s: InsightSeverity| match s {
            InsightSeverity::High => 0u8,
            InsightSeverity::Medium => 1,
            InsightSeverity::Low => 2,
        };
        let kind_rank = |k: InsightKind| match k {
            InsightKind::CircularDependency => 0u8,
            InsightKind::DelayedCommitment => 1,
            InsightKind::RecurringBlocker => 2,
            InsightKind::AmbiguousDependency => 3,
            InsightKind::OneWayDependency => 4,
        };
        (sev_rank(a.severity), kind_rank(a.kind), a.title.as_str()).cmp(&(
            sev_rank(b.severity),
            kind_rank(b.kind),
            b.title.as_str(),
        ))
    });
    Ok(scoped)
}

pub async fn record_insight_review(
    pool: &SqlitePool,
    user: &AuthUser,
    insight_id: &str,
    insight: &Insight,
    body: InsightReviewRequest,
) -> AppResult<InsightReviewCreatedResponse> {
    user.require_permission(LEAD_PERM)?;
    if parse_review_decision(&body.decision).is_none() {
        return Err(AppError::Unprocessable("invalid review decision".into()));
    }
    let kind = serde_json::to_value(insight.kind)
        .ok()
        .and_then(|v| v.as_str().map(|s| s.to_string()))
        .unwrap_or_else(|| "unknown".to_string());
    let snapshot = serde_json::to_string(insight).unwrap_or_else(|_| "{}".into());

    let res = sqlx::query(
        "INSERT INTO insight_reviews (insight_id, kind, decision, reason, note, edited_summary, reviewer_id, reviewer_name, insight_snapshot)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(insight_id)
    .bind(&kind)
    .bind(&body.decision)
    .bind(&body.reason)
    .bind(&body.note)
    .bind(&body.edited_summary)
    .bind(&user.account_id)
    .bind(&user.name)
    .bind(snapshot)
    .execute(pool)
    .await
    .map_err(map_sqlx_err)?;

    Ok(InsightReviewCreatedResponse {
        id: res.last_insert_rowid(),
        insight_id: insight_id.to_string(),
        decision: body.decision,
        reason: body.reason,
        note: body.note,
        edited_summary: body.edited_summary,
        reviewer_name: user.name.clone(),
    })
}

pub async fn add_alias(
    pool: &SqlitePool,
    user: &AuthUser,
    body: AddAliasRequest,
) -> AppResult<AliasResponse> {
    user.require_permission(LEAD_PERM)?;
    let dir = rbac::build_directory(pool, user).await?;
    if !dir.allowed_backend_ids.contains(&body.employee_id) {
        return Err(AppError::NotFound("employee not found".into()));
    }
    let trimmed = body.alias.trim().to_string();
    sqlx::query(
        "INSERT INTO person_aliases (alias, employee_id, speaker_id, source) VALUES (?, ?, ?, 'lead')
         ON CONFLICT (alias, speaker_id) DO UPDATE SET employee_id = excluded.employee_id",
    )
    .bind(&trimmed)
    .bind(body.employee_id)
    .bind(body.speaker_id)
    .execute(pool)
    .await
    .map_err(map_sqlx_err)?;

    Ok(AliasResponse {
        alias: trimmed,
        employee_id: body.employee_id,
        speaker_id: body.speaker_id,
    })
}

pub async fn get_quality(pool: &SqlitePool, user: &AuthUser) -> AppResult<QualityResponse> {
    user.require_permission(LEAD_PERM)?;
    let dir = rbac::build_directory(pool, user).await?;

    let review_rows = sqlx::query(
        "SELECT r.kind, r.decision, r.insight_snapshot FROM insight_reviews r
         JOIN (SELECT insight_id, MAX(id) AS last_id FROM insight_reviews
               WHERE decision != 'edited' GROUP BY insight_id) l ON l.last_id = r.id",
    )
    .fetch_all(pool)
    .await
    .map_err(map_sqlx_err)?;

    let mut by_kind_map: BTreeMap<String, HashMap<String, i64>> = BTreeMap::new();
    for r in review_rows {
        let snapshot_str: Option<String> = r.get("insight_snapshot");
        let snapshot: Value = snapshot_str
            .as_deref()
            .and_then(|s| serde_json::from_str(s).ok())
            .unwrap_or_else(|| json!({}));
        let visible = snapshot
            .get("employees")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|e| e.as_str())
                    .any(|name| dir.allowed_names.contains(&name.to_lowercase()))
            })
            .unwrap_or(false);
        if !visible {
            continue;
        }
        let kind: String = r.get("kind");
        let decision: String = r.get("decision");
        let entry = by_kind_map.entry(kind).or_insert_with(|| {
            let mut m = HashMap::new();
            for d in [
                "accepted",
                "dismissed",
                "resolved",
                "deferred",
                "clarification_requested",
            ] {
                m.insert(d.to_string(), 0);
            }
            m
        });
        *entry.entry(decision).or_insert(0) += 1;
    }

    let by_kind: Vec<QualityByKind> = by_kind_map
        .into_iter()
        .map(|(kind, counts)| {
            let accepted = *counts.get("accepted").unwrap_or(&0);
            let dismissed = *counts.get("dismissed").unwrap_or(&0);
            let resolved = *counts.get("resolved").unwrap_or(&0);
            let deferred = *counts.get("deferred").unwrap_or(&0);
            let clarification_requested = *counts.get("clarification_requested").unwrap_or(&0);
            let reviewed: i64 = counts.values().sum();
            let judged = accepted + dismissed;
            let acceptance = if judged > 0 {
                Some(((accepted as f64 / judged as f64) * 1000.0).round() / 1000.0)
            } else {
                None
            };
            QualityByKind {
                kind,
                reviewed,
                accepted,
                dismissed,
                resolved,
                deferred,
                clarification_requested,
                acceptance,
            }
        })
        .collect();

    let corr_rows = sqlx::query(
        "SELECT c.field, u.employee_id FROM corrections c JOIN updates u ON u.id = c.update_id",
    )
    .fetch_all(pool)
    .await
    .map_err(map_sqlx_err)?;
    let mut corr_counts: HashMap<String, i64> = HashMap::new();
    for r in corr_rows {
        let eid: i64 = r.get("employee_id");
        if dir.allowed_backend_ids.contains(&eid) {
            *corr_counts.entry(r.get::<String, _>("field")).or_insert(0) += 1;
        }
    }
    let mut corr_vec: Vec<(String, i64)> = corr_counts.into_iter().collect();
    corr_vec.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let corrections = corr_vec
        .into_iter()
        .map(|(field, n)| CorrectionCount { field, n })
        .collect();

    Ok(QualityResponse {
        by_kind,
        corrections,
    })
}
