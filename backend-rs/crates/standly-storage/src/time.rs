use chrono::{DateTime, NaiveDate, Utc};
use chrono_tz::{Asia::Kolkata, Tz};

/// Resolve a stored IANA timezone name, falling back to `Asia/Kolkata` only if invalid.
pub fn resolve_tz(tz_name: &str) -> Tz {
    tz_name.trim().parse::<Tz>().unwrap_or(Kolkata)
}

/// Format `now_utc` as `YYYY-MM-DD` in the given IANA timezone.
pub fn today_in_tz(now_utc: DateTime<Utc>, tz_name: &str) -> String {
    now_utc
        .with_timezone(&resolve_tz(tz_name))
        .date_naive()
        .format("%Y-%m-%d")
        .to_string()
}

/// Return the naive local date for `now_utc` in the given IANA timezone.
pub fn today_naive_in_tz(now_utc: DateTime<Utc>, tz_name: &str) -> NaiveDate {
    now_utc.with_timezone(&resolve_tz(tz_name)).date_naive()
}

/// Return true if `target_date` (`YYYY-MM-DD`) falls within `[ooo_start, ooo_end]` inclusive.
pub fn is_date_in_ooo_range(
    target_date: &str,
    ooo_start: Option<&str>,
    ooo_end: Option<&str>,
) -> bool {
    let (Some(start), Some(end)) = (ooo_start, ooo_end) else {
        return false;
    };
    let Ok(target) = NaiveDate::parse_from_str(target_date, "%Y-%m-%d") else {
        return false;
    };
    let Ok(s) = NaiveDate::parse_from_str(start, "%Y-%m-%d") else {
        return false;
    };
    let Ok(e) = NaiveDate::parse_from_str(end, "%Y-%m-%d") else {
        return false;
    };
    target >= s && target <= e
}
