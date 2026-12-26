use crate::{AppError, AppResult};

/// Returns `true` if `code` is a valid ISO 3166-1 alpha-2 country code format
/// (two uppercase ASCII letters, excluding ISO 3166-1 user-assigned private-use
/// codes `AA`, `QM`–`QZ`, `XA`–`XZ`, and `ZZ`).
pub fn is_valid_iso3166_alpha2(code: &str) -> bool {
    let bytes = code.as_bytes();
    if bytes.len() != 2 || !bytes[0].is_ascii_uppercase() || !bytes[1].is_ascii_uppercase() {
        return false;
    }
    let (a, b) = (bytes[0], bytes[1]);
    !((a == b'A' && b == b'A')
        || (a == b'Q' && (b'M'..=b'Z').contains(&b))
        || a == b'X'
        || (a == b'Z' && b == b'Z'))
}

/// Validates and normalizes an optional employee `region_code`.
///
/// Accepts:
/// - `None` or whitespace-only strings -> `Ok(None)`
/// - ISO 3166-1 alpha-2 country codes (e.g. `IN`, `US`, `GB`, `DE`, `SG`)
/// - Controlled office region codes formatted as `<ISO2>-<OFFICE>` where `<OFFICE>`
///   is 2–4 ASCII alphanumeric characters (e.g. `IN-BLR`, `US-SFO`, `GB-LON`, `DE-BER`)
///
/// Rejects invalid formats or user-assigned placeholder codes (`ZZ`, `XX`, `AA`, etc.)
/// with `AppError::Unprocessable`.
pub fn validate_region_code(raw: Option<&str>) -> AppResult<Option<String>> {
    let Some(s) = raw else {
        return Ok(None);
    };
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let upper = trimmed.to_ascii_uppercase();

    if let Some((country, office)) = upper.split_once('-') {
        let valid_office = (2..=4).contains(&office.len())
            && office
                .bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit());
        if is_valid_iso3166_alpha2(country) && valid_office {
            return Ok(Some(upper));
        }
    } else if is_valid_iso3166_alpha2(&upper) {
        return Ok(Some(upper));
    }

    Err(AppError::Unprocessable(
        "invalid region_code: use an ISO 3166-1 alpha-2 country code (e.g. IN, US, GB) or office code (e.g. IN-BLR, US-SFO)".into(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_none_and_blank() {
        assert_eq!(validate_region_code(None).unwrap(), None);
        assert_eq!(validate_region_code(Some("")).unwrap(), None);
        assert_eq!(validate_region_code(Some("   ")).unwrap(), None);
    }

    #[test]
    fn normalizes_valid_country_and_office_codes() {
        assert_eq!(
            validate_region_code(Some("in")).unwrap(),
            Some("IN".to_string())
        );
        assert_eq!(
            validate_region_code(Some(" US ")).unwrap(),
            Some("US".to_string())
        );
        assert_eq!(
            validate_region_code(Some("in-blr")).unwrap(),
            Some("IN-BLR".to_string())
        );
        assert_eq!(
            validate_region_code(Some("US-SFO")).unwrap(),
            Some("US-SFO".to_string())
        );
        assert_eq!(
            validate_region_code(Some("GB-LON")).unwrap(),
            Some("GB-LON".to_string())
        );
    }

    #[test]
    fn rejects_invalid_or_placeholder_codes() {
        for bad in [
            "ZZ",
            "XX",
            "AA",
            "QM",
            "USA",
            "12",
            "Asia/Kolkata",
            "IN-",
            "IN-A",
            "IN-BANGALORE",
            "ZZ-BLR",
            "IN-BLR-1",
        ] {
            assert!(
                validate_region_code(Some(bad)).is_err(),
                "expected '{bad}' to be rejected"
            );
        }
    }
}
