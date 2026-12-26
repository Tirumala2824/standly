use serde_json::Value;
use standly_domain::{
    Commitment, EffectiveCommitmentStatus, Evidence, Insight, InsightKind, InsightSeverity,
    InsightStatus,
};

pub fn parse_ai_insight(val: &Value) -> Option<Insight> {
    let kind = match val.get("kind").and_then(|v| v.as_str())? {
        "circular_dependency" => InsightKind::CircularDependency,
        "one_way_dependency" => InsightKind::OneWayDependency,
        "ambiguous_dependency" => InsightKind::AmbiguousDependency,
        "recurring_blocker" => InsightKind::RecurringBlocker,
        "delayed_commitment" => InsightKind::DelayedCommitment,
        _ => return None,
    };
    let status = match val
        .get("status")
        .and_then(|v| v.as_str())
        .unwrap_or("uncertain")
    {
        "confirmed" => InsightStatus::Confirmed,
        "potential" => InsightStatus::Potential,
        _ => InsightStatus::Uncertain,
    };
    let severity = match val
        .get("severity")
        .and_then(|v| v.as_str())
        .unwrap_or("medium")
    {
        "high" => InsightSeverity::High,
        "low" => InsightSeverity::Low,
        _ => InsightSeverity::Medium,
    };
    let evidence: Vec<Evidence> = val
        .get("evidence")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();
    let employees: Vec<String> = val
        .get("employees")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();
    let employee_ids: Option<Vec<i64>> = val
        .get("employee_ids")
        .and_then(|v| serde_json::from_value(v.clone()).ok());
    let candidates: Option<Vec<String>> = val
        .get("candidates")
        .and_then(|v| serde_json::from_value(v.clone()).ok());

    Some(Insight {
        id: String::new(),
        kind,
        status,
        severity,
        title: val
            .get("title")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        body: val
            .get("body")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        employees,
        employee_ids,
        candidates,
        evidence,
        recommended_action: val
            .get("recommended_action")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        review: None,
        review_history: None,
        state: None,
        edited_summary: None,
        new_evidence_since_review: None,
        first_seen_date: None,
        last_seen_date: None,
        is_new: None,
        needs_review: None,
        days_reported: val.get("days_reported").and_then(|v| v.as_i64()),
        first_seen: val
            .get("first_seen")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()),
        commitment_id: val.get("commitment_id").and_then(|v| v.as_i64()),
        subject_key: val
            .get("subject_key")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()),
        actions: None,
    })
}

pub fn parse_blocker_cluster_insight(rb: &Value, as_of: &str) -> Option<Insight> {
    if rb.get("unresolved").and_then(|v| v.as_bool()) != Some(true) {
        return None;
    }
    let emp = rb
        .get("employee")
        .and_then(|v| v.as_str())
        .unwrap_or("Unknown")
        .to_string();
    let eid = rb.get("employee_id").and_then(|v| v.as_i64()).unwrap_or(0);
    let first_uid = rb
        .get("first_update_id")
        .and_then(|v| v.as_i64())
        .unwrap_or(0);
    let blocker = rb.get("blocker").and_then(|v| v.as_str()).unwrap_or("");
    let days_reported = rb
        .get("days_reported")
        .and_then(|v| v.as_i64())
        .unwrap_or(2);
    let first_seen = rb
        .get("first_seen")
        .and_then(|v| v.as_str())
        .unwrap_or(as_of)
        .to_string();
    let last_seen = rb
        .get("last_seen")
        .and_then(|v| v.as_str())
        .unwrap_or(as_of)
        .to_string();
    let severity = match rb.get("severity").and_then(|v| v.as_str()) {
        Some("high") => InsightSeverity::High,
        Some("low") => InsightSeverity::Low,
        _ => InsightSeverity::Medium,
    };
    let evidence: Vec<Evidence> = rb
        .get("quotes")
        .and_then(|v| v.as_array())
        .map(|quotes| {
            quotes
                .iter()
                .filter_map(|q| {
                    Some(Evidence {
                        update_id: q.get("update_id")?.as_i64()?,
                        call_id: q.get("call_id").and_then(|v| v.as_i64()),
                        employee: emp.clone(),
                        update_date: q
                            .get("update_date")
                            .and_then(|v| v.as_str())
                            .map(|s| s.to_string())
                            .or_else(|| Some(last_seen.clone())),
                        quote: q.get("quote")?.as_str()?.to_string(),
                        subject: None,
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    Some(Insight {
        id: String::new(),
        kind: InsightKind::RecurringBlocker,
        status: InsightStatus::Confirmed,
        severity,
        title: format!("Recurring blocker for {emp}"),
        body: format!(
            "\"{blocker}\" has been reported on {days_reported} days ({first_seen} to {last_seen}) and is still unresolved."
        ),
        employees: vec![emp],
        employee_ids: Some(vec![eid]),
        candidates: None,
        evidence,
        recommended_action: "Tech Lead should resolve this blocker or name an owner for it.".into(),
        review: None,
        review_history: None,
        state: None,
        edited_summary: None,
        new_evidence_since_review: None,
        first_seen_date: None,
        last_seen_date: None,
        is_new: None,
        needs_review: None,
        days_reported: Some(days_reported),
        first_seen: Some(first_seen),
        commitment_id: None,
        subject_key: Some(format!("recurring:{eid}:{first_uid}")),
        actions: None,
    })
}

pub fn delayed_commitment_insights(commits: Vec<Commitment>) -> Vec<Insight> {
    let mut out = Vec::new();
    for c in commits {
        if c.effective_status == EffectiveCommitmentStatus::Delayed {
            if let Some(src_uid) = c.source_update_id {
                let exp = c.expected_date.as_deref().unwrap_or("");
                out.push(Insight {
                    id: String::new(),
                    kind: InsightKind::DelayedCommitment,
                    status: InsightStatus::Confirmed,
                    severity: InsightSeverity::High,
                    title: format!("Past its expected date: {}", c.description),
                    body: format!(
                        "{} expected this by {exp} and it is still unresolved. Reported status only; not verified.",
                        c.employee_name
                    ),
                    employees: vec![c.employee_name.clone()],
                    employee_ids: Some(vec![c.employee_id]),
                    candidates: None,
                    evidence: vec![Evidence {
                        update_id: src_uid,
                        call_id: None,
                        employee: c.employee_name.clone(),
                        update_date: c.source_date.clone(),
                        quote: c.description.clone(),
                        subject: None,
                    }],
                    recommended_action: format!(
                        "Tech Lead to check with {} what is in the way and reset the date if needed.",
                        c.employee_name
                    ),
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
                    commitment_id: Some(c.id),
                    subject_key: Some(format!("delayed:{}", c.id)),
                    actions: None,
                });
            }
        }
    }
    out
}
