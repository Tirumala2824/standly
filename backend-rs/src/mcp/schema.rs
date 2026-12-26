use regex::Regex;
use serde_json::Value;

/// Validate a JSON payload against a cached MCP tool JSON Schema.
/// Returns `Ok(())` if valid, or `Err(errors)` with human-readable path-qualified diagnostics.
pub fn validate_arguments(schema: &Value, payload: &Value) -> Result<(), Vec<String>> {
    let mut errors = Vec::new();
    validate_node(schema, payload, "$", &mut errors);
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

fn validate_node(schema: &Value, value: &Value, path: &str, errors: &mut Vec<String>) {
    let Some(schema_obj) = schema.as_object() else {
        if let Some(b) = schema.as_bool() {
            if !b {
                errors.push(format!("{path}: value is disallowed by schema"));
            }
        }
        return;
    };

    // Combinators: allOf, anyOf, oneOf
    if let Some(all_of) = schema_obj.get("allOf").and_then(|v| v.as_array()) {
        for sub in all_of {
            validate_node(sub, value, path, errors);
        }
    }
    if let Some(any_of) = schema_obj.get("anyOf").and_then(|v| v.as_array()) {
        let matched = any_of.iter().any(|sub| {
            let mut sub_errs = Vec::new();
            validate_node(sub, value, path, &mut sub_errs);
            sub_errs.is_empty()
        });
        if !matched {
            errors.push(format!("{path}: value did not match any schema in 'anyOf'"));
        }
    }
    if let Some(one_of) = schema_obj.get("oneOf").and_then(|v| v.as_array()) {
        let matches = one_of
            .iter()
            .filter(|sub| {
                let mut sub_errs = Vec::new();
                validate_node(sub, value, path, &mut sub_errs);
                sub_errs.is_empty()
            })
            .count();
        if matches != 1 {
            errors.push(format!(
                "{path}: value must match exactly one schema in 'oneOf' (matched {matches})"
            ));
        }
    }

    // const / enum
    if let Some(expected_const) = schema_obj.get("const") {
        if value != expected_const {
            errors.push(format!("{path}: expected constant value {expected_const}"));
        }
    }
    if let Some(enum_vals) = schema_obj.get("enum").and_then(|v| v.as_array()) {
        if !enum_vals.iter().any(|v| v == value) {
            errors.push(format!(
                "{path}: value is not one of the allowed enum values"
            ));
        }
    }

    // type check
    if let Some(type_spec) = schema_obj.get("type") {
        let allowed_types: Vec<&str> = match type_spec {
            Value::String(s) => vec![s.as_str()],
            Value::Array(arr) => arr.iter().filter_map(|v| v.as_str()).collect(),
            _ => vec![],
        };
        if !allowed_types.is_empty() && !allowed_types.iter().any(|t| matches_type(value, t)) {
            errors.push(format!(
                "{path}: expected type {}, got {}",
                allowed_types.join(" | "),
                json_type_name(value)
            ));
            return;
        }
    }

    match value {
        Value::Object(map) => {
            if let Some(req) = schema_obj.get("required").and_then(|v| v.as_array()) {
                for r in req {
                    if let Some(key) = r.as_str() {
                        if !map.contains_key(key) {
                            errors.push(format!("{path}.{key}: missing required property"));
                        }
                    }
                }
            }

            let props = schema_obj.get("properties").and_then(|v| v.as_object());
            if let Some(props_map) = props {
                for (k, sub_schema) in props_map {
                    if let Some(prop_val) = map.get(k) {
                        let sub_path = format!("{path}.{k}");
                        validate_node(sub_schema, prop_val, &sub_path, errors);
                    }
                }
            }

            if let Some(add_props) = schema_obj.get("additionalProperties") {
                for (k, prop_val) in map {
                    let is_known = props.map(|p| p.contains_key(k)).unwrap_or(false);
                    if !is_known {
                        match add_props {
                            Value::Bool(false) => {
                                errors.push(format!(
                                    "{path}.{k}: additional property is not allowed"
                                ));
                            }
                            Value::Object(_) => {
                                let sub_path = format!("{path}.{k}");
                                validate_node(add_props, prop_val, &sub_path, errors);
                            }
                            _ => {}
                        }
                    }
                }
            }
        }
        Value::Array(arr) => {
            if let Some(min_items) = schema_obj.get("minItems").and_then(|v| v.as_u64()) {
                if (arr.len() as u64) < min_items {
                    errors.push(format!(
                        "{path}: expected at least {min_items} items, got {}",
                        arr.len()
                    ));
                }
            }
            if let Some(max_items) = schema_obj.get("maxItems").and_then(|v| v.as_u64()) {
                if (arr.len() as u64) > max_items {
                    errors.push(format!(
                        "{path}: expected at most {max_items} items, got {}",
                        arr.len()
                    ));
                }
            }
            if let Some(items_schema) = schema_obj.get("items") {
                for (idx, item) in arr.iter().enumerate() {
                    let sub_path = format!("{path}[{idx}]");
                    validate_node(items_schema, item, &sub_path, errors);
                }
            }
        }
        Value::String(s) => {
            let char_len = s.chars().count() as u64;
            if let Some(min_len) = schema_obj.get("minLength").and_then(|v| v.as_u64()) {
                if char_len < min_len {
                    errors.push(format!(
                        "{path}: string length {char_len} is less than minLength {min_len}"
                    ));
                }
            }
            if let Some(max_len) = schema_obj.get("maxLength").and_then(|v| v.as_u64()) {
                if char_len > max_len {
                    errors.push(format!(
                        "{path}: string length {char_len} exceeds maxLength {max_len}"
                    ));
                }
            }
            if let Some(pattern) = schema_obj.get("pattern").and_then(|v| v.as_str()) {
                if let Ok(re) = Regex::new(pattern) {
                    if !re.is_match(s) {
                        errors.push(format!(
                            "{path}: string does not match required pattern '{pattern}'"
                        ));
                    }
                }
            }
        }
        Value::Number(n) => {
            if let Some(f) = n.as_f64() {
                if let Some(min) = schema_obj.get("minimum").and_then(|v| v.as_f64()) {
                    if f < min {
                        errors.push(format!("{path}: value {f} is less than minimum {min}"));
                    }
                }
                if let Some(max) = schema_obj.get("maximum").and_then(|v| v.as_f64()) {
                    if f > max {
                        errors.push(format!("{path}: value {f} exceeds maximum {max}"));
                    }
                }
                if let Some(ex_min) = schema_obj.get("exclusiveMinimum").and_then(|v| v.as_f64()) {
                    if f <= ex_min {
                        errors.push(format!("{path}: value {f} must be greater than {ex_min}"));
                    }
                }
                if let Some(ex_max) = schema_obj.get("exclusiveMaximum").and_then(|v| v.as_f64()) {
                    if f >= ex_max {
                        errors.push(format!("{path}: value {f} must be less than {ex_max}"));
                    }
                }
            }
        }
        _ => {}
    }
}

fn matches_type(value: &Value, expected: &str) -> bool {
    match expected {
        "object" => value.is_object(),
        "array" => value.is_array(),
        "string" => value.is_string(),
        "boolean" => value.is_boolean(),
        "null" => value.is_null(),
        "number" => value.is_number(),
        "integer" => {
            value.is_i64()
                || value.is_u64()
                || value
                    .as_f64()
                    .map(|f| f.is_finite() && f.fract() == 0.0)
                    .unwrap_or(false)
        }
        _ => true,
    }
}

fn json_type_name(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn validates_required_types_bounds_and_additional_properties() {
        let schema = json!({
            "type": "object",
            "required": ["issue_id"],
            "additionalProperties": false,
            "properties": {
                "issue_id": { "type": "string", "minLength": 3, "pattern": "^[A-Z]+-[0-9]+$" },
                "limit": { "type": "integer", "minimum": 1, "maximum": 50 },
                "status": { "type": "string", "enum": ["open", "closed"] }
            }
        });

        assert!(validate_arguments(
            &schema,
            &json!({ "issue_id": "ENG-42", "limit": 10, "status": "open" })
        )
        .is_ok());

        // Missing required field
        let err = validate_arguments(&schema, &json!({ "limit": 5 })).unwrap_err();
        assert!(err.iter().any(|e| e.contains("issue_id")));

        // Wrong type + additional property
        let err = validate_arguments(
            &schema,
            &json!({ "issue_id": "ENG-42", "limit": "ten", "extra": true }),
        )
        .unwrap_err();
        assert!(err.iter().any(|e| e.contains("limit")));
        assert!(err.iter().any(|e| e.contains("extra")));

        // Pattern & enum violation
        let err = validate_arguments(&schema, &json!({ "issue_id": "bad", "status": "pending" }))
            .unwrap_err();
        assert_eq!(err.len(), 2);
    }
}
