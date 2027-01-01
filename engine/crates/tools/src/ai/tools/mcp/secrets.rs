//! Execution-only MCP argument templates and exact echo masking. Neither a
//! server's identity nor a JSON key is an input that may be substituted.

use regex::Regex;
use serde_json::{Map, Value};
use url::Url;

use super::{Destination, MAX_LEVELS, MAX_RESULT};
use crate::vault::tool::{self, Plan};
use crate::{Fault, guard};

pub(super) fn origin(destination: &Destination) -> Result<String, Fault> {
    let Destination::Server(server, _) = destination else {
        return Err(Fault::Forbidden);
    };
    // The relay is an additional recipient, not consented to by a site grant.
    if server.node_id.is_some() || server.stdio.is_some() {
        return Err(Fault::Forbidden);
    }
    let url = Url::parse(&server.url).map_err(|_| Fault::Forbidden)?;
    if url.scheme() != "https"
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(Fault::Forbidden);
    }
    Ok(url.origin().ascii_serialization())
}

/// Traverse in the same deterministic order at preparation and substitution.
/// Only marked string values are passed to the Vault parser.
fn collect<'a>(value: &'a Value, inputs: &mut Vec<&'a str>) -> Result<(), Fault> {
    match value {
        Value::String(text) if tool::marked(text) => inputs.push(text),
        Value::Array(items) => {
            for value in items {
                collect(value, inputs)?;
            }
        }
        Value::Object(fields) => {
            for (key, value) in fields {
                if tool::marked(key) {
                    return Err(Fault::Invalid);
                }
                collect(value, inputs)?;
            }
        }
        _ => {}
    }
    Ok(())
}

pub(super) async fn prepare(
    context: &super::super::Context<'_>,
    destination: &Destination,
    arguments: &Map<String, Value>,
) -> Result<Option<Plan>, Fault> {
    let mut inputs = Vec::new();
    for (key, value) in arguments {
        if tool::marked(key) {
            return Err(Fault::Invalid);
        }
        collect(value, &mut inputs)?;
    }
    if inputs.is_empty() {
        return Ok(None);
    }
    let origin = origin(destination)?;
    Plan::prepare(
        context.pool,
        context.nodes,
        context.device,
        context.bot,
        tool::Destination::Site(&origin),
        &inputs,
    )
    .await
    .map(Some)
}

pub(super) fn substitute(
    arguments: &mut Map<String, Value>,
    inputs: Vec<String>,
) -> Result<(), Fault> {
    fn replace(value: &mut Value, inputs: &mut impl Iterator<Item = String>) -> Result<(), Fault> {
        match value {
            Value::String(text) if tool::marked(text) => {
                *text = inputs.next().ok_or(Fault::Unavailable)?;
            }
            Value::Array(items) => {
                for value in items {
                    replace(value, inputs)?;
                }
            }
            Value::Object(fields) => {
                for value in fields.values_mut() {
                    replace(value, inputs)?;
                }
            }
            _ => {}
        }
        Ok(())
    }
    let mut inputs = inputs.into_iter();
    for value in arguments.values_mut() {
        replace(value, &mut inputs)?;
    }
    if inputs.next().is_some() {
        return Err(Fault::Unavailable);
    }
    Ok(())
}

/// Compile literal masks once per response, with a bounded regex program and
/// output size. A short mask never re-matches the replacement text itself.
/// No pattern or regex error (which can contain a value) escapes this module.
pub(super) struct Masks(Regex);

impl Masks {
    pub(super) fn new(masks: &[String]) -> Result<Self, Fault> {
        let mut masks: Vec<&str> = masks
            .iter()
            .map(String::as_str)
            .filter(|mask| !mask.is_empty())
            .collect();
        masks.sort_unstable_by_key(|mask| std::cmp::Reverse(mask.len()));
        masks.dedup();
        if masks.is_empty() {
            return Err(Fault::Unavailable);
        }
        let mut patterns = Vec::with_capacity(masks.len() * 2);
        for mask in masks {
            patterns.push(regex::escape(mask));
            let escaped = serde_json::to_string(mask).map_err(|_| Fault::Unavailable)?;
            let escaped = &escaped[1..escaped.len() - 1];
            if escaped != mask {
                patterns.push(regex::escape(escaped));
            }
        }
        let expression = patterns.join("|");
        regex::RegexBuilder::new(&expression)
            .size_limit(32 * 1024 * 1024)
            .build()
            .map(Self)
            .map_err(|_| Fault::Unavailable)
    }

    fn text(&self, text: String, depth: usize) -> String {
        // Decode before matching: escaped characters can otherwise be exposed
        // later by the JSON projection or the held-result query. Include JSON
        // string scalars and strings containing yet another JSON document.
        if text.contains('\\') {
            if depth >= MAX_LEVELS {
                return guard::WITHHELD.to_owned();
            }
            if let Ok(value) = serde_json::from_str::<Value>(&text) {
                let safe = self.value(value, depth + 1).to_string();
                // Serialization itself can reintroduce a short mask, e.g.
                // a quote, slash, or brace used as JSON syntax. Do not expose
                // it as text, or recursively expand replacement markers.
                return if self.0.is_match(&safe) {
                    guard::WITHHELD.to_owned()
                } else {
                    safe
                };
            }
        }
        let mut matches = self.0.find_iter(&text).peekable();
        if matches.peek().is_none() {
            return text;
        }
        let mut safe = String::with_capacity(text.len().min(MAX_RESULT));
        let mut end = 0;
        for found in matches {
            // A one-byte secret echoed many times must not expand without bound.
            if safe.len() + found.start() - end + guard::WITHHELD.len() > MAX_RESULT {
                return guard::WITHHELD.to_owned();
            }
            safe.push_str(&text[end..found.start()]);
            safe.push_str(guard::WITHHELD);
            end = found.end();
        }
        if safe.len() + text.len() - end > MAX_RESULT {
            return guard::WITHHELD.to_owned();
        }
        safe.push_str(&text[end..]);
        safe
    }

    fn value(&self, value: Value, depth: usize) -> Value {
        // Containers and decoded JSON strings share one stack-depth budget.
        if depth >= MAX_LEVELS {
            return guard::WITHHELD.into();
        }
        match value {
            Value::String(text) => self.text(text, depth).into(),
            value @ (Value::Number(_) | Value::Bool(_) | Value::Null)
                if self.0.is_match(&value.to_string()) =>
            {
                guard::WITHHELD.into()
            }
            Value::Array(items) => items
                .into_iter()
                .map(|value| self.value(value, depth + 1))
                .collect(),
            Value::Object(fields) => Value::Object(
                fields
                    .into_iter()
                    .map(|(key, value)| (self.text(key, depth + 1), self.value(value, depth + 1)))
                    .collect(),
            ),
            value => value,
        }
    }

    pub(super) fn redact(&self, value: Value) -> Value {
        self.value(value, 0)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::mcp::Server;

    const MARK: &str = "<vault:0123456789abcdef0123456789abcdef:password|url>";

    #[test]
    fn only_nested_string_values_are_substituted_in_order() {
        let mut arguments =
            json!({"a":[MARK, {"header":format!("prefix {MARK} suffix"), "n":7}], "b":false})
                .as_object()
                .expect("argument object")
                .clone();
        let mut inputs = Vec::new();
        let original = Value::Object(arguments.clone());
        collect(&original, &mut inputs).expect("collect marked string values");
        assert_eq!(inputs.len(), 2);
        substitute(
            &mut arguments,
            vec![
                "encoded%20value".into(),
                "prefix encoded%20value suffix".into(),
            ],
        )
        .expect("substitute both resolved inputs");
        assert_eq!(
            Value::Object(arguments),
            json!({"a":["encoded%20value", {"header":"prefix encoded%20value suffix", "n":7}], "b":false})
        );
        let keyed = json!({"nested":{(MARK):"no"}});
        assert_eq!(collect(&keyed, &mut Vec::new()), Err(Fault::Invalid));
    }

    #[test]
    fn secret_destinations_are_engine_https_only_and_exact_origin() {
        let server = Server {
            id: "0123456789abcdef0123456789abcdef".into(),
            name: "Tickets".into(),
            url: "https://mcp.example.com/mcp".into(),
            stdio: None,
            node_id: None,
        };
        assert_eq!(
            origin(&Destination::Server(server.clone(), None)).expect("HTTPS server origin"),
            "https://mcp.example.com"
        );
        let port = Server {
            url: "https://mcp.example.com:8443/path".into(),
            ..server.clone()
        };
        assert_eq!(
            origin(&Destination::Server(port, None)).expect("HTTPS origin with explicit port"),
            "https://mcp.example.com:8443"
        );
        for url in [
            "http://localhost/mcp",
            "https://user@host.example/mcp",
            "https://host.example/mcp?key=x",
            "file:///mcp",
        ] {
            assert_eq!(
                origin(&Destination::Server(
                    Server {
                        url: url.into(),
                        ..server.clone()
                    },
                    None
                )),
                Err(Fault::Forbidden)
            );
        }
        assert_eq!(
            origin(&Destination::Server(
                Server {
                    node_id: Some(7),
                    ..server
                },
                None
            )),
            Err(Fault::Forbidden)
        );
        let target = crate::integrations::Target {
            profile: crate::integrations::Profile {
                id: "profile".into(),
                name: "Fixture".into(),
                provider: "composio".into(),
                generation: "generation".into(),
                user_id: "user".into(),
            },
            account: crate::integrations::Account {
                id: "app_fixture".into(),
                profile_id: "profile".into(),
                app: "fixture".into(),
                label: "Fixture".into(),
                identity: None,
                status: "connected".into(),
                bot_ids: None,
                generation: "generation".into(),
                connection_id: "connection".into(),
                import_user_id: None,
            },
        };
        assert_eq!(
            origin(&Destination::Account(Box::new(target))),
            Err(Fault::Forbidden)
        );
    }

    #[test]
    fn exact_masks_cover_keys_numbers_transforms_and_nested_escaped_json_before_holding() {
        let masks = Masks::new(&[
            "plain-7".into(),
            "user:plain-7".into(),
            "dXNlcjpwbGFpbi03".into(),
            "plain%207".into(),
            "123456".into(),
        ])
        .expect("compile raw and transformed masks");
        let result = json!({
            "content":[{"type":"text","text":"status ok; plain-7; user:plain-7; dXNlcjpwbGFpbi03; plain%207"}],
            "structuredContent":{"safe":"retained", "plain-7-key":123456, "nested":[r#"{"echo":"\u0070lain-7","n":123456,"safe":"yes"}"#, r#""\u0070lain-7""#]}
        });
        let safe = masks.redact(result);
        let text = safe.to_string();
        for mask in [
            "plain-7",
            "dXNlcjpwbGFpbi03",
            "plain%207",
            "123456",
            "\\u0070",
        ] {
            assert!(!text.contains(mask));
        }
        assert!(
            safe["content"][0]["text"]
                .as_str()
                .expect("safe text response")
                .starts_with("status ok; ")
        );
        assert_eq!(safe["structuredContent"]["safe"], "retained");
        let large = json!({"content":[{"type":"text", "text":format!("{} {}", "safe ".repeat(3000), text)}]});
        let mut held = None;
        super::super::project_call(masks.redact(large), 8000, |whole, _| {
            held = Some(whole);
            Some("held".into())
        });
        let held = held.expect("oversized safe response is held");
        assert!(!held.contains("plain-7") && held.contains("retained"));
    }

    #[test]
    fn escaped_echoes_in_non_json_text_and_primitive_echoes_are_masked() {
        let secret = "quote\"and\\slash";
        let masks =
            Masks::new(&[secret.into(), "true".into(), "null".into()]).expect("compile echo masks");
        let escaped = serde_json::to_string(secret).expect("JSON-escape secret fixture");
        let result = masks.redact(json!({
            "note":format!("received {escaped}; safe suffix"),
            "bool":true, "none":null, "unchanged":false
        }));
        assert_eq!(
            result["note"],
            format!("received \"{}\"; safe suffix", guard::WITHHELD)
        );
        assert_eq!(result["bool"], guard::WITHHELD);
        assert_eq!(result["none"], guard::WITHHELD);
        assert_eq!(result["unchanged"], false);
    }

    #[test]
    fn decoding_json_cannot_reintroduce_a_punctuation_secret_as_text() {
        let masks = Masks::new(&["\"".into()]).expect("compile punctuation mask");
        let result = masks.redact(json!({"text":r#"{"keep":"\u0073afe"}"#, "safe":"retained"}));
        assert_eq!(result["text"], guard::WITHHELD);
        assert_eq!(result["safe"], "retained");
    }

    #[test]
    fn masking_uses_one_nesting_budget_across_json_text_and_containers() {
        let masks = Masks::new(&["secret-7".into()]).expect("compile response mask");
        let mut text = String::from("safe\\");
        // Each document is shallow enough for serde, but the combined walk
        // must not receive a fresh nesting budget at each decoded string.
        for _ in 0..3 {
            text = format!(
                "{}{}{}",
                "[".repeat(60),
                serde_json::to_string(&text).expect("encode nested text fixture"),
                "]".repeat(60)
            );
        }
        assert!(text.len() < MAX_RESULT);
        let safe = masks.redact(json!({
            "text": text,
            "echo": "secret-7",
            "retained": "ordinary"
        }));
        assert!(
            safe["text"]
                .as_str()
                .expect("bounded text response")
                .contains(guard::WITHHELD),
            "a subtree beyond the combined nesting budget must be withheld"
        );
        assert_eq!(safe["echo"], guard::WITHHELD);
        assert_eq!(safe["retained"], "ordinary");
    }

    #[test]
    fn masking_preserves_json_text_within_the_combined_nesting_budget() {
        let masks = Masks::new(&["secret-7".into()]).expect("compile response mask");
        let document = serde_json::to_string(&json!([["safe\\"]]))
            .expect("encode shallow text fixture");
        let safe = masks.redact(json!({"text": document}));
        assert_eq!(safe["text"], document);
    }

    #[test]
    fn short_masks_are_single_pass_and_bounded() {
        let masks =
            Masks::new(&["a".into(), "ab".into()]).expect("compile overlapping short masks");
        assert_eq!(
            masks.redact(json!("ab a ok")),
            json!(format!("{0} {0} ok", guard::WITHHELD))
        );
        assert_eq!(
            masks.redact(json!("a".repeat(MAX_RESULT / guard::WITHHELD.len() + 1))),
            json!(guard::WITHHELD)
        );
    }
}
