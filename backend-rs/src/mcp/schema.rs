use regex::Regex;
use serde_json::Value;

/// Validate a JSON value against a JSON Schema (Draft 7 / 2020-12 subset) before MCP dispatch.
/// Returns `Ok(())` if valid, or `Err(Vec<String>)` with human-readable field-path error details.
pub fn validate_against_schema(schema: &Value, instance: &Value) -> Result<(), Vec<String>> {
    if schema.is_null() || schema == &Value::Bool(true) {
        return Ok(());
    }
    if schema == &Value::Bool(false) {
        return Err(vec!["$: schema rejects all values".to_string()]);
    }
    let Some(obj) = schema.as_object() else {
        return Ok(());
    };
    if obj.is_empty() {
        return Ok(());
    }
    let mut errors = Vec::new();
    validate_node(schema, instance, "$", &mut errors);
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

fn validate_node(schema: &Value, instance: &Value, path: &str, errors: &mut Vec<String>) {
    let Some(obj) = schema.as_object() else {
        return;
    };

    // const
    if let Some(const_val) = obj.get("const") {
        if instance != const_val {
            errors.push(format!("{path}: must equal {const_val}"));
        }
    }

    // enum
    if let Some(Value::Array(allowed)) = obj.get("enum") {
        if !allowed.iter().any(|v| v == instance) {
            errors.push(format!(
                "{path}: value is not one of the allowed enum values"
            ));
        }
    }

    // type (string or array of strings)
    if let Some(type_spec) = obj.get("type") {
        if !matches_type(type_spec, instance) {
            errors.push(format!(
                "{path}: expected type {type_spec}, got {}",
                json_type_name(instance)
            ));
            return;
        }
    }

    // allOf
    if let Some(Value::Array(subs)) = obj.get("allOf") {
        for sub in subs {
            validate_node(sub, instance, path, errors);
        }
    }

    // anyOf
    if let Some(Value::Array(subs)) = obj.get("anyOf") {
        let any_ok = subs.iter().any(|sub| {
            let mut tmp = Vec::new();
            validate_node(sub, instance, path, &mut tmp);
            tmp.is_empty()
        });
        if !any_ok {
            errors.push(format!("{path}: does not match any schema in anyOf"));
        }
    }

    // oneOf
    if let Some(Value::Array(subs)) = obj.get("oneOf") {
        let matches = subs
            .iter()
            .filter(|sub| {
                let mut tmp = Vec::new();
                validate_node(sub, instance, path, &mut tmp);
                tmp.is_empty()
            })
            .count();
        if matches != 1 {
            errors.push(format!(
                "{path}: must match exactly one schema in oneOf (matched {matches})"
            ));
        }
    }

    match instance {
        Value::Object(map) => {
            if let Some(Value::Array(required)) = obj.get("required") {
                for req in required {
                    if let Some(key) = req.as_str() {
                        if !map.contains_key(key) {
                            errors.push(format!("{path}.{key}: required field is missing"));
                        }
                    }
                }
            }

            let props = obj.get("properties").and_then(|v| v.as_object());
            if let Some(props) = props {
                for (k, prop_schema) in props {
                    if let Some(val) = map.get(k) {
                        let child_path = format!("{path}.{k}");
                        validate_node(prop_schema, val, &child_path, errors);
                    }
                }
            }

            if let Some(addl) = obj.get("additionalProperties") {
                for (k, val) in map {
                    let known = props.map(|p| p.contains_key(k)).unwrap_or(false);
                    if !known {
                        match addl {
                            Value::Bool(false) => {
                                errors.push(format!("{path}.{k}: additional property not allowed"));
                            }
                            Value::Object(_) => {
                                let child_path = format!("{path}.{k}");
                                validate_node(addl, val, &child_path, errors);
                            }
                            _ => {}
                        }
                    }
                }
            }
        }
        Value::Array(items) => {
            if let Some(min) = obj.get("minItems").and_then(|v| v.as_u64()) {
                if (items.len() as u64) < min {
                    errors.push(format!(
                        "{path}: expected at least {min} items, got {}",
                        items.len()
                    ));
                }
            }
            if let Some(max) = obj.get("maxItems").and_then(|v| v.as_u64()) {
                if (items.len() as u64) > max {
                    errors.push(format!(
                        "{path}: expected at most {max} items, got {}",
                        items.len()
                    ));
                }
            }
            if let Some(item_schema) = obj.get("items") {
                if item_schema.is_object() {
                    for (idx, item) in items.iter().enumerate() {
                        let child_path = format!("{path}[{idx}]");
                        validate_node(item_schema, item, &child_path, errors);
                    }
                }
            }
        }
        Value::String(s) => {
            let char_len = s.chars().count() as u64;
            if let Some(min) = obj.get("minLength").and_then(|v| v.as_u64()) {
                if char_len < min {
                    errors.push(format!(
                        "{path}: string length {char_len} is less than minLength {min}"
                    ));
                }
            }
            if let Some(max) = obj.get("maxLength").and_then(|v| v.as_u64()) {
                if char_len > max {
                    errors.push(format!(
                        "{path}: string length {char_len} exceeds maxLength {max}"
                    ));
                }
            }
            if let Some(pat) = obj.get("pattern").and_then(|v| v.as_str()) {
                if let Ok(re) = Regex::new(pat) {
                    if !re.is_match(s) {
                        errors.push(format!("{path}: string does not match pattern '{pat}'"));
                    }
                }
            }
        }
        Value::Number(n) => {
            if let Some(num) = n.as_f64() {
                if let Some(min) = obj.get("minimum").and_then(|v| v.as_f64()) {
                    if num < min {
                        errors.push(format!("{path}: {num} is less than minimum {min}"));
                    }
                }
                if let Some(max) = obj.get("maximum").and_then(|v| v.as_f64()) {
                    if num > max {
                        errors.push(format!("{path}: {num} exceeds maximum {max}"));
                    }
                }
            }
        }
        _ => {}
    }
}

fn matches_type(type_spec: &Value, instance: &Value) -> bool {
    match type_spec {
        Value::String(t) => matches_single_type(t, instance),
        Value::Array(types) => types
            .iter()
            .filter_map(|v| v.as_str())
            .any(|t| matches_single_type(t, instance)),
        _ => true,
    }
}

fn matches_single_type(t: &str, instance: &Value) -> bool {
    match t {
        "null" => instance.is_null(),
        "boolean" => instance.is_boolean(),
        "object" => instance.is_object(),
        "array" => instance.is_array(),
        "string" => instance.is_string(),
        "number" => instance.is_number(),
        "integer" => {
            instance.is_i64()
                || instance.is_u64()
                || instance
                    .as_f64()
                    .map(|f| f.fract() == 0.0 && f.is_finite())
                    .unwrap_or(false)
        }
        _ => true,
    }
}

fn json_type_name(v: &Value) -> &'static str {
    match v {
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
    fn validates_required_and_types() {
        let schema = json!({
            "type": "object",
            "required": ["query", "limit"],
            "properties": {
                "query": { "type": "string", "minLength": 1 },
                "limit": { "type": "integer", "minimum": 1, "maximum": 50 }
            },
            "additionalProperties": false
        });
        assert!(validate_against_schema(&schema, &json!({ "query": "abc", "limit": 10 })).is_ok());

        let errs = validate_against_schema(&schema, &json!({ "query": 42, "extra": true }))
            .expect_err("should fail");
        assert!(errs.iter().any(|e| e.contains("$.limit")));
        assert!(errs.iter().any(|e| e.contains("$.query")));
        assert!(errs.iter().any(|e| e.contains("$.extra")));
    }
}
