//! What the agent may ask for through `/computer`: screen observations and
//! inputs, on the desktop or bound to one window.
//!
//! An observation is a `/computer` action object of one of these exact
//! forms, routed to the node's `computer_observe` tool as
//! `{"action": <canonical object>}`:
//!
//! - `{"type":"screenshot"}`, also written `{"type":"get_desktop_state"}` or
//!   `{"action":"screenshot"}`; all three become `{"type":"screenshot"}`.
//! - `{"type":"list_windows"}` with an optional `"app"` name filter.
//! - `{"type":"get_window_state","pid":n,"window_id":n}`, the window's
//!   accessibility tree and image; with `"screenshot":false` the tree
//!   alone. `"screenshot":true` is the default and left out.
//! - `{"type":"zoom","pid":n,"window_id":n,"x1":n,"y1":n,"x2":n,"y2":n}`
//!   with the top-left corner strictly above and left of the bottom-right.
//!
//! Every other object is an input action for the node's `computer` tool,
//! which validates it. A `pid` or `window_id` binds the input to that
//! window instead of the desktop: then both are required, only `click`,
//! `scroll`, `type`, `key`, and `hotkey` can be bound, and only with their
//! own fields, so nothing else can choose where or how the input lands.
//!
//! An object with an `action` key that is not exactly the screenshot form,
//! an observation or window-bound input with a missing, extra, or
//! out-of-range field, a duplicated top-level key, or anything but a JSON
//! object is `Invalid`, so an ambiguous request never reaches a node.

use std::fmt;

use serde::Deserialize;
use serde::de::{self, Deserializer, MapAccess, Visitor};
use serde_json::{Map, Value, json};

use crate::Fault;

/// Longest `list_windows` app filter, in UTF-8 bytes.
pub(super) const MAX_APP: usize = 256;
/// Largest zoom corner coordinate, in screenshot pixels.
pub(super) const MAX_COORDINATE: u64 = 16_383;

/// A parsed `/computer` action object.
#[derive(Debug, PartialEq)]
pub(crate) enum Action {
    /// An input for the `computer` tool.
    Input {
        /// The action object as written.
        action: Value,
        /// The window it is bound to; `None` for the desktop.
        window: Option<Window>,
    },
    /// A validated observation for the `computer_observe` tool.
    Observe(Observation),
}

/// One window of a node's desktop.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct Window {
    pub(crate) pid: u32,
    pub(crate) id: u32,
}

/// One validated observation.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum Observation {
    Screenshot,
    ListWindows {
        app: Option<String>,
    },
    WindowState {
        window: Window,
        /// Whether the window's image comes with its accessibility tree.
        screenshot: bool,
    },
    Zoom {
        window: Window,
        x1: u64,
        y1: u64,
        x2: u64,
        y2: u64,
    },
}

impl Observation {
    /// Whether a successful result must carry exactly one image.
    pub(crate) fn imaged(&self) -> bool {
        match self {
            Self::Screenshot | Self::Zoom { .. } => true,
            Self::ListWindows { .. } => false,
            Self::WindowState { screenshot, .. } => *screenshot,
        }
    }

    /// The canonical action object sent to the node.
    pub(super) fn action(&self) -> Value {
        match self {
            Self::Screenshot => json!({ "type": "screenshot" }),
            Self::ListWindows { app: None } => json!({ "type": "list_windows" }),
            Self::ListWindows { app: Some(app) } => json!({ "type": "list_windows", "app": app }),
            Self::WindowState {
                window,
                screenshot: true,
            } => json!({
                "type": "get_window_state", "pid": window.pid, "window_id": window.id,
            }),
            Self::WindowState {
                window,
                screenshot: false,
            } => json!({
                "type": "get_window_state", "pid": window.pid, "window_id": window.id,
                "screenshot": false,
            }),
            Self::Zoom {
                window,
                x1,
                y1,
                x2,
                y2,
            } => json!({
                "type": "zoom", "pid": window.pid, "window_id": window.id,
                "x1": x1, "y1": y1, "x2": x2, "y2": y2,
            }),
        }
    }
}

/// Classifies the `/computer` action text. Faults: `Invalid` as described
/// in the module documentation.
pub(crate) fn classify(action: &str) -> Result<Action, Fault> {
    let Object(object) = serde_json::from_str(action).map_err(|_| Fault::Invalid)?;
    if let Some(action) = object.get("action") {
        return match (object.len(), action.as_str()) {
            (1, Some("screenshot")) => Ok(Action::Observe(Observation::Screenshot)),
            _ => Err(Fault::Invalid),
        };
    }
    let observation = match object.get("type").and_then(Value::as_str) {
        Some("screenshot" | "get_desktop_state") => {
            only(&object, &[])?;
            Observation::Screenshot
        }
        Some("list_windows") => {
            only(&object, &["app"])?;
            let app = object.get("app").map(app).transpose()?;
            Observation::ListWindows { app }
        }
        Some("get_window_state") => {
            only(&object, &["pid", "window_id", "screenshot"])?;
            Observation::WindowState {
                window: window(&object)?,
                screenshot: match object.get("screenshot") {
                    None => true,
                    Some(screenshot) => screenshot.as_bool().ok_or(Fault::Invalid)?,
                },
            }
        }
        Some("zoom") => {
            only(&object, &["pid", "window_id", "x1", "y1", "x2", "y2"])?;
            let (x1, y1) = (coordinate(&object, "x1")?, coordinate(&object, "y1")?);
            let (x2, y2) = (coordinate(&object, "x2")?, coordinate(&object, "y2")?);
            if x1 >= x2 || y1 >= y2 {
                return Err(Fault::Invalid);
            }
            Observation::Zoom {
                window: window(&object)?,
                x1,
                y1,
                x2,
                y2,
            }
        }
        kind => {
            let window = target(kind, &object)?;
            return Ok(Action::Input {
                action: Value::Object(object),
                window,
            });
        }
    };
    Ok(Action::Observe(observation))
}

/// The window an input of `kind` is bound to; `None` without a `pid` and a
/// `window_id`. `Invalid` for half a window, a kind that cannot be bound to
/// one, or a field that is not the kind's own.
fn target(kind: Option<&str>, object: &Map<String, Value>) -> Result<Option<Window>, Fault> {
    if !object.contains_key("pid") && !object.contains_key("window_id") {
        return Ok(None);
    }
    let allowed: &[&str] = match kind {
        Some("click") => &["pid", "window_id", "x", "y", "button", "count"],
        Some("scroll") => &["pid", "window_id", "x", "y", "direction", "amount"],
        Some("type") => &["pid", "window_id", "text"],
        Some("key") => &["pid", "window_id", "key"],
        Some("hotkey") => &["pid", "window_id", "keys"],
        _ => return Err(Fault::Invalid),
    };
    only(object, allowed)?;
    window(object).map(Some)
}

/// `Invalid` when `object` has a key besides `type` and `allowed`.
fn only(object: &Map<String, Value>, allowed: &[&str]) -> Result<(), Fault> {
    if object
        .keys()
        .all(|key| key == "type" || allowed.contains(&key.as_str()))
    {
        Ok(())
    } else {
        Err(Fault::Invalid)
    }
}

/// A non-empty app filter of at most [`MAX_APP`] bytes without control
/// characters.
fn app(value: &Value) -> Result<String, Fault> {
    match value.as_str() {
        Some(app)
            if !app.is_empty() && app.len() <= MAX_APP && !app.chars().any(char::is_control) =>
        {
            Ok(app.to_owned())
        }
        _ => Err(Fault::Invalid),
    }
}

/// The required `pid` and `window_id`.
fn window(object: &Map<String, Value>) -> Result<Window, Fault> {
    Ok(Window {
        pid: id(object, "pid")?,
        id: id(object, "window_id")?,
    })
}

/// A required process or window ID: an integer from 1 to `u32::MAX`.
fn id(object: &Map<String, Value>, key: &str) -> Result<u32, Fault> {
    object
        .get(key)
        .and_then(Value::as_u64)
        .and_then(|id| u32::try_from(id).ok())
        .filter(|&id| id > 0)
        .ok_or(Fault::Invalid)
}

/// A required corner coordinate: an integer from 0 to [`MAX_COORDINATE`].
fn coordinate(object: &Map<String, Value>, key: &str) -> Result<u64, Fault> {
    object
        .get(key)
        .and_then(Value::as_u64)
        .filter(|&value| value <= MAX_COORDINATE)
        .ok_or(Fault::Invalid)
}

/// A JSON object whose top-level keys are distinct: a repeated key would
/// let the approval text and the dispatched action disagree.
struct Object(Map<String, Value>);

impl<'de> Deserialize<'de> for Object {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Unique;

        impl<'de> Visitor<'de> for Unique {
            type Value = Object;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a JSON object")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Object, A::Error> {
                let mut object = Map::new();
                while let Some(key) = map.next_key::<String>()? {
                    let value = map.next_value()?;
                    if object.insert(key, value).is_some() {
                        return Err(de::Error::custom("duplicate key"));
                    }
                }
                Ok(Object(object))
            }
        }

        deserializer.deserialize_map(Unique)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn observed(text: &str) -> Observation {
        match classify(text) {
            Ok(Action::Observe(observation)) => observation,
            other => panic!("{text}: {other:?}"),
        }
    }

    #[test]
    fn normalizes_every_screenshot_spelling() {
        for text in [
            r#"{"type":"screenshot"}"#,
            r#"{"type":"get_desktop_state"}"#,
            r#"{"action":"screenshot"}"#,
        ] {
            let observation = observed(text);
            assert_eq!(observation, Observation::Screenshot);
            assert_eq!(observation.action(), json!({ "type": "screenshot" }));
            assert!(observation.imaged());
        }
    }

    #[test]
    fn reads_window_and_zoom_observations() {
        let listed = observed(r#"{"type":"list_windows","app":"Safari"}"#);
        assert_eq!(
            listed.action(),
            json!({ "type": "list_windows", "app": "Safari" })
        );
        assert!(!listed.imaged());
        assert_eq!(
            observed(r#"{"type":"list_windows"}"#).action(),
            json!({ "type": "list_windows" })
        );
        assert_eq!(
            observed(r#"{"type":"get_window_state","pid":7,"window_id":4294967295}"#).action(),
            json!({ "type": "get_window_state", "pid": 7, "window_id": 4_294_967_295_u32 })
        );
        let zoom = r#"{"y2":16383,"x2":20,"type":"zoom","pid":7,"window_id":9,"x1":0,"y1":5}"#;
        assert_eq!(
            observed(zoom).action(),
            json!({
                "type": "zoom", "pid": 7, "window_id": 9,
                "x1": 0, "y1": 5, "x2": 20, "y2": 16383,
            })
        );
    }

    #[test]
    fn a_window_state_without_a_screenshot_has_no_image() {
        let window = Window { pid: 7, id: 9 };
        let tree =
            observed(r#"{"type":"get_window_state","pid":7,"window_id":9,"screenshot":false}"#);
        assert_eq!(
            tree,
            Observation::WindowState {
                window,
                screenshot: false,
            }
        );
        assert!(!tree.imaged());
        assert_eq!(
            tree.action(),
            json!({
                "type": "get_window_state", "pid": 7, "window_id": 9, "screenshot": false,
            })
        );
        // The default, spelled out or not, is one request that every node
        // understands.
        for text in [
            r#"{"type":"get_window_state","pid":7,"window_id":9}"#,
            r#"{"type":"get_window_state","pid":7,"window_id":9,"screenshot":true}"#,
        ] {
            let state = observed(text);
            assert!(state.imaged(), "{text}");
            assert_eq!(
                state.action(),
                json!({ "type": "get_window_state", "pid": 7, "window_id": 9 }),
                "{text}"
            );
        }
    }

    #[test]
    fn passes_desktop_inputs_through_unchanged() {
        for text in [
            r#"{"type":"click","x":1,"y":2}"#,
            r#"{"type":"move","x":1,"y":2}"#,
            r#"{"type":"click","x":1,"y":2,"scope":"window"}"#,
            r#"{"type":"get_accessibility_tree"}"#,
            r#"{"type":7}"#,
            r#"{"x":1}"#,
        ] {
            let action: Value = serde_json::from_str(text).expect("json");
            let window = None;
            assert_eq!(
                classify(text),
                Ok(Action::Input { action, window }),
                "{text}"
            );
        }
    }

    #[test]
    fn binds_supported_inputs_to_their_window() {
        for text in [
            r#"{"type":"click","pid":7,"window_id":4294967295,"x":1,"y":2,"button":"left","count":2}"#,
            r#"{"type":"scroll","pid":7,"window_id":4294967295,"x":1,"y":2,"direction":"down","amount":3}"#,
            r#"{"type":"type","pid":7,"window_id":4294967295,"text":"hi"}"#,
            r#"{"type":"key","pid":7,"window_id":4294967295,"key":"enter"}"#,
            r#"{"type":"hotkey","pid":7,"window_id":4294967295,"keys":["cmd","c"]}"#,
        ] {
            let action: Value = serde_json::from_str(text).expect("json");
            let window = Some(Window {
                pid: 7,
                id: u32::MAX,
            });
            assert_eq!(
                classify(text),
                Ok(Action::Input { action, window }),
                "{text}"
            );
        }
    }

    /// None of these may fall back to an input on the desktop.
    #[test]
    fn refuses_inputs_with_an_ambiguous_or_unsafe_window() {
        for text in [
            // Half a window.
            r#"{"type":"click","pid":7,"x":1,"y":2}"#,
            r#"{"type":"click","window_id":9,"x":1,"y":2}"#,
            r#"{"type":"type","pid":7,"window_id":null,"text":"hi"}"#,
            // Not IDs.
            r#"{"type":"key","pid":0,"window_id":9,"key":"enter"}"#,
            r#"{"type":"key","pid":7,"window_id":4294967296,"key":"enter"}"#,
            r#"{"type":"key","pid":-7,"window_id":9,"key":"enter"}"#,
            r#"{"type":"key","pid":"7","window_id":9,"key":"enter"}"#,
            r#"{"type":"key","pid":7,"window_id":9.0,"key":"enter"}"#,
            r#"{"type":"key","pid":true,"window_id":9,"key":"enter"}"#,
            r#"{"type":"key","pid":[7],"window_id":9,"key":"enter"}"#,
            // Two windows, one of them escaped.
            r#"{"type":"key","pid":7,"window_id":9,"window_id":8,"key":"enter"}"#,
            r#"{"type":"key","pid":7,"p\u0069d":8,"window_id":9,"key":"enter"}"#,
            // Kinds that act on the desktop alone, or on nothing known.
            r#"{"type":"move","pid":7,"window_id":9,"x":1,"y":2}"#,
            r#"{"type":"drag","pid":7,"window_id":9}"#,
            r#"{"type":7,"pid":7,"window_id":9}"#,
            r#"{"pid":7,"window_id":9}"#,
            // Other ways to say where or how the input lands.
            r#"{"type":"click","pid":7,"window_id":9,"x":1,"y":2,"scope":"desktop"}"#,
            r#"{"type":"click","pid":7,"window_id":9,"x":1,"y":2,"delivery_mode":"foreground"}"#,
            r#"{"type":"click","pid":7,"window_id":9,"element_index":3}"#,
            r#"{"type":"click","pid":7,"window_id":9,"element_token":"s1:3"}"#,
            r#"{"type":"type","pid":7,"window_id":9,"text":"hi","x":1,"y":2}"#,
        ] {
            assert_eq!(classify(text), Err(Fault::Invalid), "{text}");
        }
    }

    #[test]
    fn refuses_ambiguous_or_malformed_observations() {
        for text in [
            r#"{"action":"screenshot","type":"screenshot"}"#,
            r#"{"action":"screenshot","x":1}"#,
            r#"{"action":"click"}"#,
            r#"{"action":{"type":"screenshot"}}"#,
            r#"{"type":"screenshot","type":"click"}"#,
            r#"{"type":"click","type":"screenshot"}"#,
            r#"{"type":"screenshot","max_image_dimension":0}"#,
            r#"{"type":"get_desktop_state","screenshot_out_file":"/tmp/x"}"#,
            r#"{"type":"list_windows","app":""}"#,
            r#"{"type":"list_windows","app":"a\nb"}"#,
            r#"{"type":"list_windows","app":7}"#,
            r#"{"type":"list_windows","pid":1}"#,
            r#"{"type":"get_window_state","pid":7}"#,
            r#"{"type":"get_window_state","pid":0,"window_id":1}"#,
            r#"{"type":"get_window_state","pid":7,"window_id":0}"#,
            r#"{"type":"get_window_state","pid":7,"window_id":4294967296}"#,
            r#"{"type":"get_window_state","pid":-1,"window_id":1}"#,
            r#"{"type":"get_window_state","pid":7.0,"window_id":1}"#,
            r#"{"type":"get_window_state","pid":"7","window_id":1}"#,
            r#"{"type":"get_window_state","pid":7,"window_id":1,"query":"x"}"#,
            r#"{"type":"get_window_state","pid":7,"window_id":1,"screenshot":"false"}"#,
            r#"{"type":"get_window_state","pid":7,"window_id":1,"screenshot":0}"#,
            r#"{"type":"get_window_state","pid":7,"window_id":1,"screenshot":null}"#,
            r#"{"type":"get_window_state","pid":7,"window_id":1,"screenshot":false,"screenshot":true}"#,
            r#"{"type":"get_window_state","screenshot":false}"#,
            r#"{"type":"screenshot","screenshot":false}"#,
            r#"{"type":"list_windows","screenshot":false}"#,
            r#"{"type":"zoom","pid":7,"window_id":1,"x1":0,"y1":0,"x2":5,"y2":5,"screenshot":false}"#,
            r#"{"type":"zoom","pid":7,"window_id":1,"x1":5,"y1":0,"x2":5,"y2":1}"#,
            r#"{"type":"zoom","pid":7,"window_id":1,"x1":0,"y1":2,"x2":5,"y2":1}"#,
            r#"{"type":"zoom","pid":7,"window_id":1,"x1":0,"y1":0,"x2":16384,"y2":1}"#,
            r#"{"type":"zoom","pid":7,"window_id":1,"x1":0,"y1":0,"x2":5}"#,
            r#"{"type":"zoom","window_id":1,"x1":0,"y1":0,"x2":5,"y2":5}"#,
            r#"{"type":"zoom","pid":7,"window_id":1,"x1":0.5,"y1":0,"x2":5,"y2":5}"#,
            r#"["screenshot"]"#,
            r#""screenshot""#,
            r#"{"type":"screenshot"} {}"#,
            "not json",
        ] {
            assert_eq!(classify(text), Err(Fault::Invalid), "{text}");
        }
    }
}
