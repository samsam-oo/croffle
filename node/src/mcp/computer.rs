//! The narrow `computer` action boundary.
//!
//! An action is a JSON object with a `"type"` discriminator. Every kind is an
//! input action on the primary desktop; there is no observation or capture
//! kind. Each kind maps onto exactly one cua-driver MCP tool, always with
//! `"scope": "desktop"` so no process, window, or element can be addressed.

use serde_json::{Map, Value, json};

/// Largest accepted desktop coordinate, in pixels.
const MAX_COORDINATE: u64 = 16_383;
/// Largest `type` text, in bytes.
const MAX_TEXT: usize = 2_048;
/// Largest key name, in bytes.
const MAX_KEY: usize = 16;
/// Most keys in one `hotkey` chord.
const MAX_CHORD: usize = 4;

/// One validated cua-driver tool call.
#[derive(Debug, PartialEq)]
pub(super) struct Call {
    pub tool: &'static str,
    pub arguments: Value,
}

/// Validates `action` and maps it onto its cua-driver tool call.
pub(super) fn parse(action: &Value) -> Result<Call, &'static str> {
    let Value::Object(fields) = action else {
        return Err("action must be an object");
    };
    let kind = fields
        .get("type")
        .and_then(Value::as_str)
        .ok_or("action.type must be a string")?;
    let (tool, allowed): (&'static str, &[&str]) = match kind {
        "click" => ("click", &["type", "x", "y", "button", "count"]),
        "move" => ("move_cursor", &["type", "x", "y"]),
        "scroll" => ("scroll", &["type", "x", "y", "direction", "amount"]),
        "type" => ("type_text", &["type", "text"]),
        "key" => ("press_key", &["type", "key"]),
        "hotkey" => ("hotkey", &["type", "keys"]),
        _ => return Err("unknown action type"),
    };
    if fields.keys().any(|key| !allowed.contains(&key.as_str())) {
        return Err("unknown field in action");
    }
    let arguments = match kind {
        "click" => json!({
            "scope": "desktop",
            "x": coordinate(fields, "x")?,
            "y": coordinate(fields, "y")?,
            "button": choice(fields, "button", &["left", "right", "middle"], "left")?,
            "count": bounded(fields, "count", 1, 3, 1)?,
        }),
        "move" => json!({
            "scope": "desktop",
            "x": coordinate(fields, "x")?,
            "y": coordinate(fields, "y")?,
        }),
        "scroll" => json!({
            "scope": "desktop",
            "x": coordinate(fields, "x")?,
            "y": coordinate(fields, "y")?,
            "direction": choice(fields, "direction", &["up", "down", "left", "right"], "")?,
            "amount": bounded(fields, "amount", 1, 50, 3)?,
        }),
        "type" => json!({"scope": "desktop", "text": text(fields)?, "literal": true}),
        "key" => json!({"scope": "desktop", "key": key(fields.get("key"))?}),
        _ => json!({"scope": "desktop", "keys": chord(fields)?}),
    };
    Ok(Call { tool, arguments })
}

/// JSON Schema of the `computer` tool's `action` argument.
pub(super) fn schema() -> Value {
    let coordinate = json!({"type": "integer", "minimum": 0, "maximum": MAX_COORDINATE});
    let key = json!({"type": "string", "minLength": 1, "maxLength": MAX_KEY});
    let variant = |kind: &str, properties: Value, required: &[&str]| {
        let mut properties = properties;
        if let Value::Object(map) = &mut properties {
            map.insert("type".to_owned(), json!({"const": kind}));
        }
        let mut required: Vec<&str> = required.to_vec();
        required.insert(0, "type");
        json!({
            "type": "object",
            "properties": properties,
            "required": required,
            "additionalProperties": false,
        })
    };
    json!({
        "description": "One input action on the node's primary desktop; x and y are desktop pixels.",
        "oneOf": [
            variant("click", json!({
                "x": coordinate,
                "y": coordinate,
                "button": {"enum": ["left", "right", "middle"]},
                "count": {"type": "integer", "minimum": 1, "maximum": 3},
            }), &["x", "y"]),
            variant("move", json!({"x": coordinate, "y": coordinate}), &["x", "y"]),
            variant("scroll", json!({
                "x": coordinate,
                "y": coordinate,
                "direction": {"enum": ["up", "down", "left", "right"]},
                "amount": {"type": "integer", "minimum": 1, "maximum": 50},
            }), &["x", "y", "direction"]),
            variant("type", json!({"text": {"type": "string", "minLength": 1}}), &["text"]),
            variant("key", json!({"key": key}), &["key"]),
            variant("hotkey", json!({
                "keys": {"type": "array", "items": key, "minItems": 2, "maxItems": MAX_CHORD},
            }), &["keys"]),
        ],
    })
}

fn coordinate(fields: &Map<String, Value>, name: &str) -> Result<u64, &'static str> {
    fields
        .get(name)
        .and_then(Value::as_u64)
        .filter(|value| *value <= MAX_COORDINATE)
        .ok_or("action coordinates must be integers from 0 to 16383")
}

fn bounded(
    fields: &Map<String, Value>,
    name: &str,
    min: u64,
    max: u64,
    default: u64,
) -> Result<u64, &'static str> {
    match fields.get(name) {
        None => Ok(default),
        Some(value) => value
            .as_u64()
            .filter(|value| (min..=max).contains(value))
            .ok_or("action count or amount is out of range"),
    }
}

fn choice(
    fields: &Map<String, Value>,
    name: &str,
    options: &[&'static str],
    default: &'static str,
) -> Result<&'static str, &'static str> {
    match fields.get(name) {
        None if !default.is_empty() => Ok(default),
        value => value
            .and_then(Value::as_str)
            .and_then(|value| options.iter().copied().find(|option| *option == value))
            .ok_or("action button or direction is not supported"),
    }
}

fn text(fields: &Map<String, Value>) -> Result<&str, &'static str> {
    fields
        .get("text")
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty() && text.len() <= MAX_TEXT)
        .filter(|text| {
            !text
                .chars()
                .any(|c| c.is_control() && c != '\n' && c != '\t')
        })
        .ok_or("action text must be 1 to 2048 bytes without control characters")
}

fn key(value: Option<&Value>) -> Result<&str, &'static str> {
    value
        .and_then(Value::as_str)
        .filter(|key| {
            !key.is_empty() && key.len() <= MAX_KEY && key.bytes().all(|b| b.is_ascii_graphic())
        })
        .ok_or("action key must be 1 to 16 printable ASCII characters")
}

fn chord(fields: &Map<String, Value>) -> Result<Vec<&str>, &'static str> {
    let keys = fields
        .get("keys")
        .and_then(Value::as_array)
        .filter(|keys| (2..=MAX_CHORD).contains(&keys.len()))
        .ok_or("action keys must list 2 to 4 keys")?;
    keys.iter().map(|value| key(Some(value))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(action: Value) -> Result<Call, &'static str> {
        parse(&action)
    }

    #[test]
    fn click_maps_to_a_desktop_click_with_defaults() {
        assert_eq!(
            call(json!({"type": "click", "x": 10, "y": 20})),
            Ok(Call {
                tool: "click",
                arguments: json!({"scope": "desktop", "x": 10, "y": 20, "button": "left", "count": 1}),
            })
        );
        assert_eq!(
            call(json!({"type": "click", "x": 0, "y": 16383, "button": "right", "count": 2}))
                .map(|call| call.arguments),
            Ok(json!({"scope": "desktop", "x": 0, "y": 16383, "button": "right", "count": 2}))
        );
    }

    #[test]
    fn every_kind_maps_to_one_documented_tool() {
        let cases = [
            (
                json!({"type": "move", "x": 5, "y": 6}),
                "move_cursor",
                json!({"scope": "desktop", "x": 5, "y": 6}),
            ),
            (
                json!({"type": "scroll", "x": 1, "y": 2, "direction": "down"}),
                "scroll",
                json!({"scope": "desktop", "x": 1, "y": 2, "direction": "down", "amount": 3}),
            ),
            (
                json!({"type": "type", "text": "hello\tworld\n"}),
                "type_text",
                json!({"scope": "desktop", "text": "hello\tworld\n", "literal": true}),
            ),
            (
                json!({"type": "key", "key": "enter"}),
                "press_key",
                json!({"scope": "desktop", "key": "enter"}),
            ),
            (
                json!({"type": "hotkey", "keys": ["ctrl", "shift", "t"]}),
                "hotkey",
                json!({"scope": "desktop", "keys": ["ctrl", "shift", "t"]}),
            ),
        ];
        for (action, tool, arguments) in cases {
            assert_eq!(call(action), Ok(Call { tool, arguments }));
        }
    }

    #[test]
    fn rejects_unknown_kinds_fields_and_targets() {
        for action in [
            json!("click"),
            json!({"x": 1, "y": 1}),
            json!({"type": "screenshot"}),
            json!({"type": "drag", "x": 1, "y": 1}),
            json!({"type": "click", "x": 1, "y": 1, "pid": 7}),
            json!({"type": "click", "x": 1, "y": 1, "window_id": 7}),
            json!({"type": "type", "text": "a", "element_token": "s1:1"}),
            json!({"type": "key", "key": "a", "scope": "window"}),
        ] {
            assert!(call(action).is_err());
        }
    }

    #[test]
    fn rejects_out_of_range_values() {
        for action in [
            json!({"type": "click", "x": -1, "y": 1}),
            json!({"type": "click", "x": 1.5, "y": 1}),
            json!({"type": "click", "x": 16384, "y": 1}),
            json!({"type": "click", "x": "1", "y": 1}),
            json!({"type": "click", "x": 1}),
            json!({"type": "click", "x": 1, "y": 1, "count": 4}),
            json!({"type": "click", "x": 1, "y": 1, "button": "back"}),
            json!({"type": "scroll", "x": 1, "y": 1}),
            json!({"type": "scroll", "x": 1, "y": 1, "direction": "down", "amount": 0}),
            json!({"type": "scroll", "x": 1, "y": 1, "direction": "down", "amount": 51}),
            json!({"type": "type", "text": ""}),
            json!({"type": "type", "text": "a\u{0}b"}),
            json!({"type": "type", "text": "\u{1b}[2J"}),
            json!({"type": "type", "text": "a".repeat(MAX_TEXT + 1)}),
            json!({"type": "key", "key": ""}),
            json!({"type": "key", "key": "page up"}),
            json!({"type": "key", "key": "a".repeat(MAX_KEY + 1)}),
            json!({"type": "key", "key": "é"}),
            json!({"type": "hotkey", "keys": ["ctrl"]}),
            json!({"type": "hotkey", "keys": ["ctrl", "alt", "shift", "super", "t"]}),
            json!({"type": "hotkey", "keys": ["ctrl", 1]}),
        ] {
            assert!(call(action.clone()).is_err(), "accepted {action}");
        }
        assert!(call(json!({"type": "type", "text": "a".repeat(MAX_TEXT)})).is_ok());
    }

    #[test]
    fn schema_lists_every_kind() {
        let schema = schema();
        let kinds: Vec<&str> = schema["oneOf"]
            .as_array()
            .map(|variants| {
                variants
                    .iter()
                    .filter_map(|variant| variant["properties"]["type"]["const"].as_str())
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(kinds, ["click", "move", "scroll", "type", "key", "hotkey"]);
    }
}
