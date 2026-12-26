use sha2::{Digest, Sha256};
use sqlx::{Row, SqlitePool};
use standly_domain::{
    AddAliasRequest, AliasResponse, AppError, AppResult, AuthUser, CorrectionCount, DismissReason,
    Insight, InsightKind, InsightReview, InsightReviewCreatedResponse, InsightReviewRequest,
    InsightSeverity, InsightState, QualityResponse, ReviewDecision,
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

const SQLITE_IN_CHUNK_SIZE: usize = 500;

async fn fetch_latest_reviews(
    pool: &SqlitePool,
    insight_ids: &[String],
) -> AppResult<HashMap<String, (InsightState, InsightReview)>> {
    let mut latest = HashMap::new();
    for chunk in insight_ids.chunks(SQLITE_IN_CHUNK_SIZE) {
        let placeholders = vec!["?"; chunk.len()].join(",");
        let sql = format!(
            "SELECT insight_id, decision, reason, note, edited_summary, reviewer_name, created_at
             FROM (
                 SELECT insight_id, decision, reason, note, edited_summary, reviewer_name, created_at,
                        ROW_NUMBER() OVER (PARTITION BY insight_id ORDER BY id DESC) AS rn
                 FROM insight_reviews
                 WHERE insight_id IN ({placeholders})
             ) AS ranked
             WHERE rn = 1"
        );
        let mut q = sqlx::query(&sql);
        for id in chunk {
            q = q.bind(id);
        }
        let rows = q.fetch_all(pool).await.map_err(map_sqlx_err)?;
        for rev in rows {
            let insight_id: String = rev.get("insight_id");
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
            latest.insert(
                insight_id,
                (
                    st,
                    InsightReview {
                        decision: dec,
                        reason: reason_s.as_deref().and_then(parse_dismiss_reason),
                        note: rev.get("note"),
                        edited_summary: rev.get("edited_summary"),
                        reviewer_name: rev.get("reviewer_name"),
                        reviewed_at: created_at.clone(),
                        created_at: Some(created_at),
                    },
                ),
            );
        }
    }
    Ok(latest)
}

pub async fn finalize_scoped_insights(
    pool: &SqlitePool,
    as_of: &str,
    allowed_names: &HashSet<String>,
    candidates: Vec<Insight>,
) -> AppResult<Vec<Insight>> {
    let mut visible_candidates = Vec::new();
    let mut seen_ids = HashSet::new();
    let mut unique_ids = Vec::new();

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
        if seen_ids.insert(id.clone()) {
            unique_ids.push(id.clone());
        }
        ins.id = id;
        visible_candidates.push(ins);
    }

    let reviews_by_id = if unique_ids.is_empty() {
        HashMap::new()
    } else {
        fetch_latest_reviews(pool, &unique_ids).await?
    };

    let mut scoped = Vec::with_capacity(visible_candidates.len());
    for mut ins in visible_candidates {
        let (state, needs_review, review) = if let Some((st, rev)) = reviews_by_id.get(&ins.id) {
            (*st, false, Some(rev.clone()))
        } else {
            (InsightState::Open, true, None)
        };

        ins.state = Some(state);
        ins.needs_review = Some(needs_review);
        ins.is_new = Some(true);
        ins.first_seen_date = Some(as_of.to_string());
        ins.last_seen_date = Some(as_of.to_string());
        ins.review = review;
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
