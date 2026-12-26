use regex::Regex;
use serde::Deserialize;
use serde_json::Value;
use sqlx::{Row, SqlitePool};
use standly_domain::{AppError, AppResult};
use std::collections::HashMap;
use std::path::Path;
use std::sync::OnceLock;

use crate::{map_sqlx_err, rbac};

static EMAIL_RE: OnceLock<Regex> = OnceLock::new();
static PHONE_RE: OnceLock<Regex> = OnceLock::new();
static LONG_DIGITS_RE: OnceLock<Regex> = OnceLock::new();

const PRESERVED_JSON_KEYS: [&str; 3] = [
    "employee_name",
    "previous_commitment_status",
    "expected_date",
];

#[derive(Debug, Deserialize)]
struct SeedFile {
    team: String,
    employees: Vec<SeedEmployee>,
    updates: Vec<SeedUpdate>,
}

#[derive(Debug, Deserialize)]
struct SeedEmployee {
    name: String,
    phone: String,
    role: Option<String>,
    #[serde(default = "default_true")]
    consent: bool,
    #[serde(default = "default_start")]
    calling_window_start: String,
    #[serde(default = "default_end")]
    calling_window_end: String,
    #[serde(default = "default_tz")]
    timezone: String,
    #[serde(default = "default_lang")]
    language: String,
    skip_date: Option<String>,
}

#[derive(Debug, Deserialize)]
struct SeedUpdate {
    date: String,
    employee: String,
    yesterday_update: Option<String>,
    #[serde(default = "default_unknown")]
    previous_commitment_status: String,
    today_plan: Option<String>,
    #[serde(default)]
    blockers: Vec<String>,
    #[serde(default)]
    dependencies: Vec<String>,
    #[serde(default)]
    uncertain_dependencies: Vec<String>,
    expected_date: Option<String>,
    notes: Option<String>,
}

fn default_true() -> bool {
    true
}
fn default_start() -> String {
    "10:00".into()
}
fn default_end() -> String {
    "18:00".into()
}
fn default_tz() -> String {
    "Asia/Kolkata".into()
}
fn default_lang() -> String {
    "en".into()
}
fn default_unknown() -> String {
    "unknown".into()
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn redact_phones(text: &str) -> String {
    let phone_re =
        PHONE_RE.get_or_init(|| Regex::new(r"\+?\d[\d\s().-]{7,}\d").expect("phone regex"));
    let mut out = String::with_capacity(text.len());
    let mut last_copied = 0;
    let mut search_from = 0;

    while search_from < text.len() {
        let Some(m) = phone_re.find_at(text, search_from) else {
            break;
        };
        let start = m.start();
        let prev_ok = text[..start]
            .chars()
            .next_back()
            .is_none_or(|c| !is_word_char(c));

        if prev_ok {
            // Emulate `(?<!\w)\+?\d[\d\s().-]{7,}\d(?!\w)` with greedy backtracking on the right boundary.
            let mut candidate_end = m.end();
            let mut matched_end = None;
            while candidate_end > start {
                let next_ok = text[candidate_end..]
                    .chars()
                    .next()
                    .is_none_or(|c| !is_word_char(c));
                if next_ok {
                    if let Some(sub) = phone_re.find(&text[start..candidate_end]) {
                        if sub.start() == 0 && sub.end() == candidate_end - start {
                            matched_end = Some(candidate_end);
                            break;
                        }
                    }
                }
                let prev_char_len = text[start..candidate_end]
                    .chars()
                    .next_back()
                    .map_or(1, |c| c.len_utf8());
                candidate_end -= prev_char_len;
            }
            if let Some(end) = matched_end {
                out.push_str(&text[last_copied..start]);
                out.push_str("[phone]");
                last_copied = end;
                search_from = end;
                continue;
            }
        }
        let step = text[start..].chars().next().map_or(1, |c| c.len_utf8());
        search_from = start + step;
    }

    out.push_str(&text[last_copied..]);
    out
}

pub fn redact_pii(text: &str) -> String {
    let email =
        EMAIL_RE.get_or_init(|| Regex::new(r"[\w.+-]+@[\w-]+\.[\w.-]+").expect("email regex"));
    let digits = LONG_DIGITS_RE.get_or_init(|| Regex::new(r"\b\d{9,}\b").expect("digits regex"));
    let s1 = email.replace_all(text, "[email]");
    let s2 = redact_phones(&s1);
    digits.replace_all(&s2, "[number]").to_string()
}

/// Recursively applies `redact_pii` to JSON string leaves while preserving canonical keys
/// (`employee_name`, `previous_commitment_status`, `expected_date`) so ISO dates and
/// status enums are not altered.
pub fn redact_json_value(value: &Value) -> Value {
    match value {
        Value::String(s) => Value::String(redact_pii(s)),
        Value::Array(arr) => Value::Array(arr.iter().map(redact_json_value).collect()),
        Value::Object(map) => {
            let mut out = serde_json::Map::with_capacity(map.len());
            for (k, v) in map {
                let redacted = if PRESERVED_JSON_KEYS.contains(&k.as_str()) {
                    v.clone()
                } else {
                    redact_json_value(v)
                };
                out.insert(k.clone(), redacted);
            }
            Value::Object(out)
        }
        _ => value.clone(),
    }
}

pub async fn reset_and_seed(
    pool: &SqlitePool,
    seeds_dir: &Path,
    is_production: bool,
) -> AppResult<(usize, usize)> {
    let tables = [
        "audit_log",
        "corrections",
        "person_aliases",
        "actions",
        "promises",
        "insight_reviews",
        "insights",
        "commitment_events",
        "commitments",
        "updates",
        "webhook_events",
        "calls",
        "employees",
    ];
    for t in tables {
        sqlx::query(&format!("DELETE FROM {t}"))
            .execute(pool)
            .await
            .map_err(map_sqlx_err)?;
    }
    sqlx::query("DELETE FROM teams WHERE id != 1")
        .execute(pool)
        .await
        .map_err(map_sqlx_err)?;

    load_seed_if_exists(pool, seeds_dir, is_production).await
}

pub async fn load_seed_if_exists(
    pool: &SqlitePool,
    seeds_dir: &Path,
    is_production: bool,
) -> AppResult<(usize, usize)> {
    rbac::seed_rbac_defaults(pool, is_production).await?;
    let seed_path = seeds_dir.join("seed.json");
    if !seed_path.exists() {
        return Ok((0, 0));
    }
    let raw = std::fs::read_to_string(&seed_path)
        .map_err(|e| AppError::Internal(format!("failed reading seed.json: {e}")))?;
    let data: SeedFile = serde_json::from_str(&raw)
        .map_err(|e| AppError::Internal(format!("invalid seed.json: {e}")))?;

    sqlx::query("INSERT OR IGNORE INTO teams (name) VALUES (?)")
        .bind(&data.team)
        .execute(pool)
        .await
        .map_err(map_sqlx_err)?;
    let team_id: i64 = sqlx::query_scalar("SELECT id FROM teams WHERE name = ?")
        .bind(&data.team)
        .fetch_one(pool)
        .await
        .map_err(map_sqlx_err)?;

    let mut emp_ids: HashMap<String, i64> = HashMap::new();
    for emp in &data.employees {
        let existing: Option<i64> = sqlx::query_scalar("SELECT id FROM employees WHERE name = ?")
            .bind(&emp.name)
            .fetch_optional(pool)
            .await
            .map_err(map_sqlx_err)?;
        let eid = if let Some(id) = existing {
            id
        } else {
            let res = sqlx::query(
                "INSERT INTO employees (team_id, name, phone, role, consent, calling_window_start, calling_window_end, timezone, language, skip_date)
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            )
            .bind(team_id)
            .bind(&emp.name)
            .bind(&emp.phone)
            .bind(&emp.role)
            .bind(if emp.consent { 1 } else { 0 })
            .bind(&emp.calling_window_start)
            .bind(&emp.calling_window_end)
            .bind(&emp.timezone)
            .bind(&emp.language)
            .bind(&emp.skip_date)
            .execute(pool)
            .await
            .map_err(map_sqlx_err)?;
            res.last_insert_rowid()
        };
        emp_ids.insert(emp.name.clone(), eid);
    }

    let mut updates = data.updates;
    updates.sort_by(|a, b| a.date.cmp(&b.date));

    let mut inserted = 0usize;
    for (idx, u) in updates.iter().enumerate() {
        let Some(&emp_id) = emp_ids.get(&u.employee) else {
            continue;
        };
        let exec_id = format!("seed-{:03}", idx + 1);
        let call_res = sqlx::query(
            "INSERT OR IGNORE INTO calls (employee_id, execution_id, status, transcript, source, call_date, processing_status, provider_status)
             VALUES (?, ?, 'completed', NULL, 'seed', ?, 'processed', 'completed')",
        )
        .bind(emp_id)
        .bind(&exec_id)
        .bind(&u.date)
        .execute(pool)
        .await
        .map_err(map_sqlx_err)?;
        if call_res.rows_affected() == 0 {
            continue;
        }
        let call_id = call_res.last_insert_rowid();
        let upd_res = sqlx::query(
            "INSERT INTO updates (employee_id, call_id, update_date, yesterday_update, previous_commitment_status, today_plan, blockers, dependencies, uncertain_dependencies, expected_date, notes, extraction_method)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 'seed')",
        )
        .bind(emp_id)
        .bind(call_id)
        .bind(&u.date)
        .bind(&u.yesterday_update)
        .bind(&u.previous_commitment_status)
        .bind(&u.today_plan)
        .bind(serde_json::to_string(&u.blockers).unwrap_or_else(|_| "[]".into()))
        .bind(serde_json::to_string(&u.dependencies).unwrap_or_else(|_| "[]".into()))
        .bind(serde_json::to_string(&u.uncertain_dependencies).unwrap_or_else(|_| "[]".into()))
        .bind(&u.expected_date)
        .bind(&u.notes)
        .execute(pool)
        .await
        .map_err(map_sqlx_err)?;
        let update_id = upd_res.last_insert_rowid();
        if let Some(ref plan) = u.today_plan {
            if !plan.trim().is_empty() {
                let c_res = sqlx::query(
                    "INSERT INTO commitments (employee_id, source_update_id, description, expected_date, status)
                     VALUES (?, ?, ?, ?, 'open')",
                )
                .bind(emp_id)
                .bind(update_id)
                .bind(plan)
                .bind(&u.expected_date)
                .execute(pool)
                .await
                .map_err(map_sqlx_err)?;
                let cid = c_res.last_insert_rowid();
                sqlx::query(
                    "INSERT INTO commitment_events (commitment_id, status, note, source_update_id, event_date, actor)
                     VALUES (?, 'open', 'created from today''s plan', ?, ?, 'standly')",
                )
                .bind(cid)
                .bind(update_id)
                .bind(&u.date)
                .execute(pool)
                .await
                .map_err(map_sqlx_err)?;
            }
        }
        inserted += 1;
    }

    let rows = sqlx::query("SELECT COUNT(*) as c FROM employees")
        .fetch_one(pool)
        .await
        .map_err(map_sqlx_err)?;
    let total_emp: i64 = rows.get("c");
    Ok((total_emp as usize, inserted))
}
