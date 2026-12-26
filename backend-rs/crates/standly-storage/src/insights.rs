use serde_json::json;
use sha2::{Digest, Sha256};
use sqlx::{Row, SqlitePool};
use standly_domain::{
    AddAliasRequest, AliasResponse, AppError, AppResult, AuthUser, BatchInsightReviewRequest,
    BatchInsightReviewResponse, CorrectionCount, DismissReason, Insight, InsightKind,
    InsightReview, InsightReviewCreatedResponse, InsightReviewRequest, InsightSeverity,
    InsightState, QualityResponse, ReviewDecision,
};
use std::collections::{HashMap, HashSet};

pub use crate::insights_builder::{
    delayed_commitment_insights, parse_ai_insight, parse_blocker_cluster_insight,
};
use crate::{map_sqlx_err, rbac};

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
        "reopened" => Some(ReviewDecision::Reopened),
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

        let review_rows = sqlx::query(
            "SELECT decision, reason, note, edited_summary, reviewer_name, created_at
             FROM insight_reviews WHERE insight_id = ? ORDER BY id DESC",
        )
        .bind(&id)
        .fetch_all(pool)
        .await
        .map_err(map_sqlx_err)?;

        let history: Vec<InsightReview> = review_rows
            .into_iter()
            .map(|rev| {
                let dec_s: String = rev.get("decision");
                let dec = parse_review_decision(&dec_s).unwrap_or(ReviewDecision::Accepted);
                let reason_s: Option<String> = rev.get("reason");
                let created_at: String = rev.get("created_at");
                InsightReview {
                    decision: dec,
                    reason: reason_s.as_deref().and_then(parse_dismiss_reason),
                    note: rev.get("note"),
                    edited_summary: rev.get("edited_summary"),
                    reviewer_name: rev.get("reviewer_name"),
                    reviewed_at: created_at.clone(),
                    created_at: Some(created_at),
                }
            })
            .collect();

        let (state, needs_review, review, edited_summary) = if let Some(latest) = history.first() {
            let (st, needs_rev) = match latest.decision {
                ReviewDecision::Resolved => (InsightState::Resolved, false),
                ReviewDecision::Dismissed => (InsightState::Dismissed, false),
                ReviewDecision::Deferred => (InsightState::Deferred, false),
                ReviewDecision::ClarificationRequested => {
                    (InsightState::ClarificationRequested, false)
                }
                ReviewDecision::Accepted | ReviewDecision::Edited => {
                    (InsightState::Accepted, false)
                }
                ReviewDecision::Reopened => (InsightState::Open, true),
            };
            (
                st,
                needs_rev,
                Some(latest.clone()),
                latest.edited_summary.clone(),
            )
        } else {
            (InsightState::Open, true, None, None)
        };

        ins.id = id;
        ins.state = Some(state);
        ins.needs_review = Some(needs_review);
        ins.is_new = Some(true);
        ins.first_seen_date = Some(as_of.to_string());
        ins.last_seen_date = Some(as_of.to_string());
        ins.review = review;
        ins.edited_summary = edited_summary;
        ins.review_history = if history.is_empty() {
            None
        } else {
            Some(history)
        };
        scoped.push(ins);
    }
    scoped.sort_by_key(|i| {
        let sev = match i.severity {
            InsightSeverity::High => 0,
            InsightSeverity::Medium => 1,
            InsightSeverity::Low => 2,
        };
        let kind = match i.kind {
            InsightKind::CircularDependency => 0,
            InsightKind::DelayedCommitment => 1,
            InsightKind::RecurringBlocker => 2,
            InsightKind::AmbiguousDependency => 3,
            InsightKind::OneWayDependency => 4,
        };
        (sev, kind)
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
    let parsed_decision = parse_review_decision(&body.decision)
        .ok_or_else(|| AppError::Unprocessable("invalid review decision".into()))?;
    if let Some(ref reason) = body.reason {
        if parse_dismiss_reason(reason).is_none() {
            return Err(AppError::Unprocessable("invalid dismiss reason".into()));
        }
    }
    let kind = serde_json::to_value(insight.kind)
        .ok()
        .and_then(|v| v.as_str().map(|s| s.to_string()))
        .unwrap_or_else(|| "unknown".to_string());
    let snapshot = serde_json::to_string(insight).unwrap_or_else(|_| "{}".into());

    let mut tx = pool.begin().await.map_err(map_sqlx_err)?;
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
    .execute(&mut *tx)
    .await
    .map_err(map_sqlx_err)?;

    if parsed_decision == ReviewDecision::Reopened {
        let detail = json!({
            "decision": "reopened",
            "as_of": body.as_of,
            "note": body.note,
        })
        .to_string();
        sqlx::query(
            "INSERT INTO audit_log (actor, action, target_type, target_id, detail)
             VALUES (?, 'insight_reopened', 'insight', ?, ?)",
        )
        .bind(&user.name)
        .bind(insight_id)
        .bind(detail)
        .execute(&mut *tx)
        .await
        .map_err(map_sqlx_err)?;
    }

    tx.commit().await.map_err(map_sqlx_err)?;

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

pub async fn batch_record_insight_reviews(
    pool: &SqlitePool,
    user: &AuthUser,
    scoped_insights: &[Insight],
    body: BatchInsightReviewRequest,
) -> AppResult<BatchInsightReviewResponse> {
    user.require_permission(LEAD_PERM)?;

    let parsed_decision = parse_review_decision(&body.decision)
        .ok_or_else(|| AppError::Unprocessable("invalid review decision".into()))?;
    if matches!(
        parsed_decision,
        ReviewDecision::Edited | ReviewDecision::ClarificationRequested
    ) {
        return Err(AppError::Unprocessable(
            "edited and clarification_requested require item-specific text and cannot be applied in batch".into(),
        ));
    }
    if parsed_decision == ReviewDecision::Dismissed {
        match body.reason.as_deref() {
            Some(r) if parse_dismiss_reason(r).is_some() => {}
            _ => {
                return Err(AppError::Unprocessable(
                    "a valid dismiss reason is required for batch dismiss".into(),
                ));
            }
        }
    } else if let Some(ref reason) = body.reason {
        if parse_dismiss_reason(reason).is_none() {
            return Err(AppError::Unprocessable("invalid dismiss reason".into()));
        }
    }

    // Deduplicate while preserving order
    let mut unique_ids: Vec<String> = Vec::new();
    let mut seen: HashSet<&str> = HashSet::new();
    for id in &body.insight_ids {
        let trimmed = id.trim();
        if !trimmed.is_empty() && seen.insert(trimmed) {
            unique_ids.push(trimmed.to_string());
        }
    }
    if unique_ids.is_empty() {
        return Err(AppError::Unprocessable(
            "insight_ids must contain at least one insight".into(),
        ));
    }

    let scoped_by_id: HashMap<&str, &Insight> = scoped_insights
        .iter()
        .map(|ins| (ins.id.as_str(), ins))
        .collect();

    // Verify every requested insight exists in the caller's scoped list before mutating anything.
    let mut resolved_targets: Vec<(&str, &Insight)> = Vec::with_capacity(unique_ids.len());
    for id in &unique_ids {
        let ins = scoped_by_id.get(id.as_str()).copied().ok_or_else(|| {
            AppError::NotFound(format!(
                "insight '{id}' not found or outside your visible scope for {}",
                body.as_of
            ))
        })?;
        resolved_targets.push((id.as_str(), ins));
    }

    let mut tx = pool.begin().await.map_err(map_sqlx_err)?;
    let mut created = Vec::with_capacity(resolved_targets.len());

    for (insight_id, insight) in resolved_targets {
        let kind = serde_json::to_value(insight.kind)
            .ok()
            .and_then(|v| v.as_str().map(|s| s.to_string()))
            .unwrap_or_else(|| "unknown".to_string());
        let snapshot = serde_json::to_string(insight).unwrap_or_else(|_| "{}".into());

        let res = sqlx::query(
            "INSERT INTO insight_reviews (insight_id, kind, decision, reason, note, edited_summary, reviewer_id, reviewer_name, insight_snapshot)
             VALUES (?, ?, ?, ?, ?, NULL, ?, ?, ?)",
        )
        .bind(insight_id)
        .bind(&kind)
        .bind(&body.decision)
        .bind(&body.reason)
        .bind(&body.note)
        .bind(&user.account_id)
        .bind(&user.name)
        .bind(snapshot)
        .execute(&mut *tx)
        .await
        .map_err(map_sqlx_err)?;

        created.push(InsightReviewCreatedResponse {
            id: res.last_insert_rowid(),
            insight_id: insight_id.to_string(),
            decision: body.decision.clone(),
            reason: body.reason.clone(),
            note: body.note.clone(),
            edited_summary: None,
            reviewer_name: user.name.clone(),
        });
    }

    let audit_action = if parsed_decision == ReviewDecision::Reopened {
        "insight_batch_reopened"
    } else {
        "insight_batch_reviewed"
    };
    let detail = json!({
        "decision": body.decision,
        "reason": body.reason,
        "note": body.note,
        "as_of": body.as_of,
        "count": unique_ids.len(),
        "insight_ids": unique_ids,
    })
    .to_string();

    sqlx::query(
        "INSERT INTO audit_log (actor, action, target_type, target_id, detail)
         VALUES (?, ?, 'insight', NULL, ?)",
    )
    .bind(&user.name)
    .bind(audit_action)
    .bind(detail)
    .execute(&mut *tx)
    .await
    .map_err(map_sqlx_err)?;

    tx.commit().await.map_err(map_sqlx_err)?;

    Ok(BatchInsightReviewResponse {
        decision: body.decision,
        reviewer_name: user.name.clone(),
        reviews: created,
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
    let rows =
        sqlx::query("SELECT field, COUNT(*) AS n FROM corrections GROUP BY field ORDER BY n DESC")
            .fetch_all(pool)
            .await
            .map_err(map_sqlx_err)?;
    let corrections = rows
        .into_iter()
        .map(|r| CorrectionCount {
            field: r.get("field"),
            n: r.get("n"),
        })
        .collect();
    Ok(QualityResponse {
        by_kind: HashMap::new(),
        corrections,
    })
}
