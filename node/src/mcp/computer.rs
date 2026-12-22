//! The narrow `computer` and `computer_observe` action boundaries.
//!
//! An action is a JSON object with a `"type"` discriminator. Each kind maps
//! onto exactly one cua-driver MCP tool with fully validated arguments, so no
//! other driver tool, option, or file path can be reached.
//!
//! - `computer` kinds are input actions. Without a target they act on the
//!   primary desktop (`"scope": "desktop"`). Every kind but `move` also takes
//!   `pid` and `window_id`, both or neither: it then acts only on that window,
//!   always with `"delivery_mode": "background"`, which cua-driver refuses
//!   rather than bring the window to the front. No element can be addressed
//!   and the delivery mode cannot be chosen.
//! - `computer_observe` kinds only look: `screenshot` (the desktop, in the
//!   frame desktop `computer` coordinates use), `list_windows`,
//!   `get_window_state` (its image is the frame of that window's `computer`
//!   coordinates; `"screenshot": false` returns the tree alone), and `zoom`.

use serde_json::{Map, Value, json};

/// Largest accepted desktop coordinate, in pixels.
const MAX_COORDINATE: u64 = 16_383;
/// Largest `type` text, in bytes.
const MAX_TEXT: usize = 2_048;
/// Largest key name, in bytes.
const MAX_KEY: usize = 16;
/// Most keys in one `hotkey` chord.
const MAX_CHORD: usize = 4;
/// Largest `list_windows` app filter, in bytes.
const MAX_APP: usize = 256;
/// Largest accepted process or window id.
const MAX_ID: u64 = u32::MAX as u64;

/// One validated cua-driver tool call.
#[derive(Debug, PartialEq)]
pub(super) struct Call {
    pub tool: &'static str,
    pub arguments: Value,
}

/// Validates an input `action` and maps it onto its cua-driver tool call.
pub(super) fn parse(action: &Value) -> Result<Call, &'static str> {
    let (kind, fields) = kind(action)?;
    let (tool, allowed): (&'static str, &[&str]) = match kind {
        "click" => (
            "click",
            &["type", "pid", "window_id", "x", "y", "button", "count"],
        ),
        "move" => ("move_cursor", &["type", "x", "y"]),
        "scroll" => (
            "scroll",
            &["type", "pid", "window_id", "x", "y", "direction", "amount"],
        ),
        "type" => ("type_text", &["type", "pid", "window_id", "text"]),
        "key" => ("press_key", &["type", "pid", "window_id", "key"]),
        "hotkey" => ("hotkey", &["type", "pid", "window_id", "keys"]),
        _ => return Err("unknown action type"),
    };
    only(fields, allowed)?;
    let mut arguments = match kind {
        "click" => json!({
            "x": coordinate(fields, "x")?,
            "y": coordinate(fields, "y")?,
            "button": choice(fields, "button", &["left", "right", "middle"], "left")?,
            "count": bounded(fields, "count", 1, 3, 1)?,
        }),
        "move" => json!({
            "x": coordinate(fields, "x")?,
            "y": coordinate(fields, "y")?,
        }),
        "scroll" => json!({
            "x": coordinate(fields, "x")?,
            "y": coordinate(fields, "y")?,
            "direction": choice(fields, "direction", &["up", "down", "left", "right"], "")?,
            "amount": bounded(fields, "amount", 1, 50, 3)?,
        }),
        "type" => json!({"text": text(fields)?, "literal": true}),
        "key" => json!({"key": key(fields.get("key"))?}),
        _ => json!({"keys": chord(fields)?}),
    };
    if fields.contains_key("pid") || fields.contains_key("window_id") {
        arguments["scope"] = json!("window");
        arguments["pid"] = json!(id(fields, "pid")?);
        arguments["window_id"] = json!(id(fields, "window_id")?);
        // Explicit, because cua-driver may escalate an omitted mode to the
        // foreground when its operator allows that.
        arguments["delivery_mode"] = json!("background");
    } else {
        arguments["scope"] = json!("desktop");
    }
    Ok(Call { tool, arguments })
}

/// Validates an observation `action` and maps it onto its cua-driver tool
/// call. `screenshot` is the desktop capture `get_desktop_state`; the other
/// kinds keep the driver tool's name.
pub(super) fn parse_observation(action: &Value) -> Result<Call, &'static str> {
    let (kind, fields) = kind(action)?;
    let (tool, allowed): (&'static str, &[&str]) = match kind {
        "screenshot" => ("get_desktop_state", &["type"]),
        "list_windows" => ("list_windows", &["type", "app"]),
        "get_window_state" => (
            "get_window_state",
            &["type", "pid", "window_id", "screenshot"],
        ),
        "zoom" => (
            "zoom",
            &["type", "pid", "window_id", "x1", "y1", "x2", "y2"],
        ),
        _ => return Err("unknown observation type"),
    };
    only(fields, allowed)?;
    let arguments = match kind {
        "screenshot" => json!({}),
        "list_windows" => match fields.get("app") {
            None => json!({}),
            Some(filter) => json!({"app": app(filter)?}),
        },
        "get_window_state" => {
            let mut arguments = json!({
                "pid": id(fields, "pid")?,
                "window_id": id(fields, "window_id")?,
            });
            match fields.get("screenshot") {
                None | Some(Value::Bool(true)) => {}
                Some(Value::Bool(false)) => arguments["include_screenshot"] = json!(false),
                Some(_) => return Err("action screenshot must be true or false"),
            }
            arguments
        }
        _ => {
            let [x1, y1, x2, y2] = [
                coordinate(fields, "x1")?,
                coordinate(fields, "y1")?,
                coordinate(fields, "x2")?,
                coordinate(fields, "y2")?,
            ];
            if x1 >= x2 || y1 >= y2 {
                return Err("zoom corners must run from top-left to bottom-right");
            }
            json!({
                "pid": id(fields, "pid")?,
                "window_id": id(fields, "window_id")?,
                "x1": x1,
                "y1": y1,
                "x2": x2,
                "y2": y2,
            })
        }
    };
    Ok(Call { tool, arguments })
}

/// JSON Schema of the `computer` tool's `action` argument.
pub(super) fn schema() -> Value {
    let coordinate = json!({"type": "integer", "minimum": 0, "maximum": MAX_COORDINATE});
    let key = json!({"type": "string", "minLength": 1, "maxLength": MAX_KEY});
    json!({
        "description": "One input action (long edge of every image at most 1280 pixels). Without pid and window_id it acts on the primary desktop, and x and y are pixels of the latest computer_observe screenshot. With both it acts only on that window, in the background, and x and y are pixels of that window's latest get_window_state image; an app that cannot take background input refuses, and the window is never brought to the front.",
        "oneOf": [
            targeted("click", json!({
                "x": coordinate,
                "y": coordinate,
                "button": {"enum": ["left", "right", "middle"]},
                "count": {"type": "integer", "minimum": 1, "maximum": 3},
            }), &["x", "y"]),
            variant("move", json!({"x": coordinate, "y": coordinate}), &["x", "y"]),
            targeted("scroll", json!({
                "x": coordinate,
                "y": coordinate,
                "direction": {"enum": ["up", "down", "left", "right"]},
                "amount": {"type": "integer", "minimum": 1, "maximum": 50},
            }), &["x", "y", "direction"]),
            targeted("type", json!({"text": {"type": "string", "minLength": 1}}), &["text"]),
            targeted("key", json!({"key": key}), &["key"]),
            targeted("hotkey", json!({
                "keys": {"type": "array", "items": key, "minItems": 2, "maxItems": MAX_CHORD},
            }), &["keys"]),
        ],
    })
}

/// JSON Schema of the `computer_observe` tool's `action` argument.
pub(super) fn observation_schema() -> Value {
    let coordinate = json!({"type": "integer", "minimum": 0, "maximum": MAX_COORDINATE});
    let id = json!({"type": "integer", "minimum": 1, "maximum": MAX_ID});
    json!({
        "description": "One look at the node's screen. screenshot captures the primary desktop in the pixel frame computer actions use; list_windows finds pid and window_id; get_window_state returns one window's accessibility tree and screenshot, or with \"screenshot\": false the tree alone; zoom crops a region of that window screenshot, in its pixels.",
        "oneOf": [
            variant("screenshot", json!({}), &[]),
            variant("list_windows", json!({
                "app": {"type": "string", "minLength": 1, "maxLength": MAX_APP},
            }), &[]),
            variant("get_window_state", json!({
                "pid": id,
                "window_id": id,
                "screenshot": {"type": "boolean"},
            }), &["pid", "window_id"]),
            variant("zoom", json!({
                "pid": id,
                "window_id": id,
                "x1": coordinate,
                "y1": coordinate,
                "x2": coordinate,
                "y2": coordinate,
            }), &["pid", "window_id", "x1", "y1", "x2", "y2"]),
        ],
    })
}

/// [`variant`] for an input that may name a window by `pid` and `window_id`.
fn targeted(kind: &str, properties: Value, required: &[&str]) -> Value {
    let id = json!({"type": "integer", "minimum": 1, "maximum": MAX_ID});
    let mut branch = variant(kind, properties, required);
    branch["properties"]["pid"] = id.clone();
    branch["properties"]["window_id"] = id;
    branch["dependentRequired"] = json!({"pid": ["window_id"], "window_id": ["pid"]});
    branch
}

/// One `oneOf` branch: an object with `"type": kind` plus `properties`.
pub(super) fn variant(kind: &str, mut properties: Value, required: &[&str]) -> Value {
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
}

/// The `type` discriminator and the fields of an action object.
pub(super) fn kind(action: &Value) -> Result<(&str, &Map<String, Value>), &'static str> {
    let Value::Object(fields) = action else {
        return Err("action must be an object");
    };
    let kind = fields
        .get("type")
        .and_then(Value::as_str)
        .ok_or("action.type must be a string")?;
    Ok((kind, fields))
}

fn only(fields: &Map<String, Value>, allowed: &[&str]) -> Result<(), &'static str> {
    if fields.keys().any(|key| !allowed.contains(&key.as_str())) {
        return Err("unknown field in action");
    }
    Ok(())
}

fn id(fields: &Map<String, Value>, name: &str) -> Result<u64, &'static str> {
    fields
        .get(name)
        .and_then(Value::as_u64)
        .filter(|value| (1..=MAX_ID).contains(value))
        .ok_or("action pid and window_id must be integers from 1 to 4294967295")
}

fn app(value: &Value) -> Result<&str, &'static str> {
    value
        .as_str()
        .filter(|app| !app.is_empty() && app.len() <= MAX_APP)
        .filter(|app| !app.chars().any(char::is_control))
        .ok_or("action app must be 1 to 256 bytes without control characters")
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
    fn a_window_target_always_asks_for_background_delivery() {
        let cases = [
            (
                json!({"type": "click", "x": 10, "y": 20}),
                json!({"x": 10, "y": 20, "button": "left", "count": 1}),
            ),
            (
                json!({"type": "scroll", "x": 1, "y": 2, "direction": "down"}),
                json!({"x": 1, "y": 2, "direction": "down", "amount": 3}),
            ),
            (
                json!({"type": "type", "text": "hi"}),
                json!({"text": "hi", "literal": true}),
            ),
            (
                json!({"type": "key", "key": "enter"}),
                json!({"key": "enter"}),
            ),
            (
                json!({"type": "hotkey", "keys": ["cmd", "l"]}),
                json!({"keys": ["cmd", "l"]}),
            ),
        ];
        for (mut action, mut arguments) in cases {
            action["pid"] = json!(42);
            action["window_id"] = json!(MAX_ID);
            arguments["scope"] = json!("window");
            arguments["pid"] = json!(42);
            arguments["window_id"] = json!(MAX_ID);
            arguments["delivery_mode"] = json!("background");
            assert_eq!(
                parse(&action).map(|call| call.arguments),
                Ok(arguments),
                "{action}"
            );
        }
    }

    /// Half a target must not fall back to the desktop.
    #[test]
    fn a_window_target_needs_both_valid_ids() {
        for target in [
            json!({"pid": 42}),
            json!({"window_id": 7}),
            json!({"pid": 42, "window_id": null}),
            json!({"pid": 0, "window_id": 7}),
            json!({"pid": 42, "window_id": 0}),
            json!({"pid": -1, "window_id": 7}),
            json!({"pid": 42, "window_id": MAX_ID + 1}),
            json!({"pid": "42", "window_id": 7}),
            json!({"pid": 42, "window_id": 7, "delivery_mode": "foreground"}),
            json!({"pid": 42, "window_id": 7, "scope": "desktop"}),
        ] {
            let mut action = json!({"type": "key", "key": "enter"});
            if let (Value::Object(action), Value::Object(target)) = (&mut action, target) {
                action.extend(target);
            }
            assert!(parse(&action).is_err(), "accepted {action}");
        }
    }

    #[test]
    fn rejects_unknown_kinds_fields_and_targets() {
        for action in [
            json!("click"),
            json!({"x": 1, "y": 1}),
            json!({"type": "drag", "x": 1, "y": 1}),
            json!({"type": "move", "x": 1, "y": 1, "pid": 7, "window_id": 7}),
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
        let observation = observation_schema();
        let kinds: Vec<&str> = observation["oneOf"]
            .as_array()
            .map(|variants| {
                variants
                    .iter()
                    .filter_map(|variant| variant["properties"]["type"]["const"].as_str())
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            kinds,
            ["screenshot", "list_windows", "get_window_state", "zoom"]
        );
    }

    #[test]
    fn observations_map_to_their_driver_tools_with_exact_arguments() {
        let cases = [
            (
                json!({"type": "screenshot"}),
                "get_desktop_state",
                json!({}),
            ),
            (json!({"type": "list_windows"}), "list_windows", json!({})),
            (
                json!({"type": "list_windows", "app": "Calculator"}),
                "list_windows",
                json!({"app": "Calculator"}),
            ),
            (
                json!({"type": "get_window_state", "pid": 42, "window_id": 7}),
                "get_window_state",
                json!({"pid": 42, "window_id": 7}),
            ),
            (
                json!({"type": "get_window_state", "pid": 42, "window_id": 7, "screenshot": true}),
                "get_window_state",
                json!({"pid": 42, "window_id": 7}),
            ),
            (
                json!({"type": "get_window_state", "pid": 42, "window_id": 7, "screenshot": false}),
                "get_window_state",
                json!({"pid": 42, "window_id": 7, "include_screenshot": false}),
            ),
            (
                json!({"type": "zoom", "pid": 42, "window_id": 7,
                    "x1": 10, "y1": 20, "x2": 30, "y2": 40}),
                "zoom",
                json!({"pid": 42, "window_id": 7, "x1": 10, "y1": 20, "x2": 30, "y2": 40}),
            ),
            (
                json!({"type": "zoom", "pid": 4_294_967_295_u64, "window_id": 1,
                    "x1": 0, "y1": 5, "x2": 16_383, "y2": 6}),
                "zoom",
                json!({"pid": 4_294_967_295_u64, "window_id": 1,
                    "x1": 0, "y1": 5, "x2": 16_383, "y2": 6}),
            ),
        ];
        for (action, tool, arguments) in cases {
            assert_eq!(parse_observation(&action), Ok(Call { tool, arguments }));
        }
    }

    #[test]
    fn observations_and_inputs_do_not_cross() {
        assert!(parse(&json!({"type": "screenshot"})).is_err());
        let zoom = json!({"type": "zoom", "pid": 1, "window_id": 1,
            "x1": 0, "y1": 0, "x2": 1, "y2": 1});
        assert!(parse(&zoom).is_err());
        assert!(parse_observation(&zoom).is_ok());
        assert!(parse_observation(&json!({"type": "key", "key": "enter"})).is_err());
        assert!(parse_observation(&json!({"type": "click", "x": 1, "y": 1})).is_err());
    }

    #[test]
    fn rejects_malformed_observations() {
        let zoom = |extra: Value| {
            let mut action = json!({"type": "zoom", "pid": 1, "window_id": 2,
                "x1": 0, "y1": 0, "x2": 10, "y2": 10});
            if let (Value::Object(action), Value::Object(extra)) = (&mut action, extra) {
                action.extend(extra);
            }
            action
        };
        for action in [
            json!("screenshot"),
            json!({"action": "screenshot"}),
            json!({"type": "get_desktop_state"}),
            json!({"type": "Screenshot"}),
            json!({"type": "get_accessibility_tree", "pid": 1, "window_id": 2}),
            json!({"type": "list_apps"}),
            json!({"type": "screenshot", "max_image_dimension": 0}),
            json!({"type": "screenshot", "screenshot_out_file": "/tmp/x.png"}),
            json!({"type": "screenshot", "session": "s"}),
            json!({"type": "list_windows", "pid": 1}),
            json!({"type": "list_windows", "app": ""}),
            json!({"type": "list_windows", "app": 3}),
            json!({"type": "list_windows", "app": "a\nb"}),
            json!({"type": "list_windows", "app": "a".repeat(MAX_APP + 1)}),
            json!({"type": "get_window_state", "pid": 1}),
            json!({"type": "get_window_state", "window_id": 2}),
            json!({"type": "get_window_state", "pid": 0, "window_id": 2}),
            json!({"type": "get_window_state", "pid": -1, "window_id": 2}),
            json!({"type": "get_window_state", "pid": 1, "window_id": 4_294_967_296_u64}),
            json!({"type": "get_window_state", "pid": "1", "window_id": 2}),
            json!({"type": "get_window_state", "pid": 1.5, "window_id": 2}),
            json!({"type": "get_window_state", "pid": 1, "window_id": 2, "query": "x"}),
            json!({"type": "get_window_state", "pid": 1, "window_id": 2, "screenshot": "false"}),
            json!({"type": "get_window_state", "pid": 1, "window_id": 2, "screenshot": null}),
            json!({"type": "screenshot", "screenshot": false}),
            json!({"type": "get_window_state", "pid": 1, "window_id": 2,
                "screenshot_out_file": "/tmp/x.png"}),
            zoom(json!({"x1": 11})),
            zoom(json!({"y1": 11})),
            zoom(json!({"x1": 10})),
            zoom(json!({"y2": 0})),
            zoom(json!({"x2": 16_384})),
            zoom(json!({"x1": -1})),
            zoom(json!({"y2": 2.5})),
            zoom(json!({"pid": 0})),
            zoom(json!({"session": "s"})),
            json!({"type": "zoom", "window_id": 2, "x1": 0, "y1": 0, "x2": 1, "y2": 1}),
            json!({"type": "zoom", "pid": 1, "window_id": 2, "x1": 0, "y1": 0, "x2": 1}),
        ] {
            assert!(parse_observation(&action).is_err(), "accepted {action}");
        }
        assert!(parse_observation(&zoom(json!({}))).is_ok());
        let longest = json!({"type": "list_windows", "app": "a".repeat(MAX_APP)});
        assert!(parse_observation(&longest).is_ok());
    }
}
