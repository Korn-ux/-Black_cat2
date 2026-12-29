//! Checking a call's arguments against its tool's JSON Schema.

use serde_json::Value;

/// Check arguments against the tool's schema before running anything.
/// Lenient where small models slip (a float for an integer, extra keys).
pub fn validate(schema: &Value, input: &Value) -> Result<(), String> {
    let obj = input.as_object().ok_or("arguments must be a JSON object")?;
    for r in schema["required"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        if obj.get(r).is_none_or(Value::is_null) {
            return Err(format!("missing required argument \"{r}\""));
        }
    }
    for (k, v) in obj {
        let Some(p) = schema["properties"].get(k) else { continue };
        let ok = match p["type"].as_str() {
            Some("string") => v.is_string(),
            Some("integer") | Some("number") => v.is_number(),
            Some("boolean") => v.is_boolean(),
            Some("array") => v.is_array(),
            _ => true,
        };
        if !ok {
            return Err(format!("argument \"{k}\" should be a {}", p["type"].as_str().unwrap_or("value")));
        }
        if let Some(choices) = p["enum"].as_array() {
            if !choices.contains(v) {
                return Err(format!("argument \"{k}\" must be one of {}", Value::Array(choices.clone())));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::catalog::find;
    use serde_json::json;

    #[test]
    fn validates_arguments() {
        let s = (find("click").unwrap().schema)();
        assert!(validate(&s, &json!({ "x": 10, "y": 20.0 })).is_ok());
        assert!(validate(&s, &json!({ "x": 10 })).unwrap_err().contains("\"y\""));
        assert!(validate(&s, &json!({ "x": "10", "y": 1 })).is_err());
        let v = (find("volume").unwrap().schema)();
        assert!(validate(&v, &json!({ "action": "louder" })).is_err());
        assert!(validate(&v, &json!("up")).is_err());
    }
}
