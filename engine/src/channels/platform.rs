//! Guarded, permissioned operations on managed Discord and Slack bots.

use crate::db::PgPool;
use serde_json::{Map, Value};

use super::commands::Operation;
use super::registry::{self, Connection};
use crate::{Fault, guard};

pub(crate) const MAX_BYTES: usize = 10 * 1024 * 1024;
const MAX_FILES: usize = 10;
const MAX_ID_BYTES: usize = 128;

pub(crate) struct File {
    pub(crate) name: String,
    pub(crate) bytes: Vec<u8>,
}

/// Resolve the permission required by a platform operation after checking its
/// exact field shape. This is also used by tools before presenting approval.
pub(crate) fn permission(provider: &str, op: &Operation) -> Result<String, Fault> {
    if !matches!(provider, "discord" | "slack") || op.prepared {
        return Err(Fault::Invalid);
    }
    if op.op == "api" {
        if op.dm {
            return Err(Fault::Invalid);
        }
        validate_api(provider, op)?;
        return api_key(provider, op);
    }
    let valid = match op.op.as_str() {
        "upload" => {
            clean_destination(op)
                && op.message.is_empty()
                && op.emoji.is_empty()
                && op.payload.is_none()
                && !op.text.contains('\0')
        }
        "attachments" | "read_file" => {
            clean_destination(op)
                && valid_id(&op.message)
                && op.text.is_empty()
                && op.emoji.is_empty()
                && (op.op != "attachments" || op.payload.is_none())
                && (op.op != "read_file" || op.payload.as_ref().is_some_and(Value::is_string))
        }
        "rich" => {
            clean_destination(op)
                && op.message.is_empty()
                && op.emoji.is_empty()
                && !op.text.contains('\0')
                && if provider == "slack" {
                    super::slack::postable(op)
                } else {
                    super::discord::postable(op)
                }
        }
        "edit" => clean_message(op) && !op.text.trim().is_empty() && op.payload.is_none(),
        "delete" | "pin" | "unpin" => {
            clean_message(op) && op.text.is_empty() && op.payload.is_none()
        }
        "link" => clean_message(op) && op.text.is_empty() && op.payload.is_none(),
        "info" => {
            clean_destination(op)
                && op.message.is_empty()
                && op.text.is_empty()
                && op.payload.is_none()
        }
        _ => false,
    };
    if !valid || op.emoji.len() > MAX_ID_BYTES || !op.emoji.is_empty() {
        return Err(Fault::Invalid);
    }
    Ok(match op.op.as_str() {
        "upload" => "files.upload",
        "attachments" | "read_file" => "files.read",
        "rich" => "messages.rich",
        "edit" => "messages.edit",
        "delete" => "messages.delete",
        "pin" => "messages.pin",
        "unpin" => "messages.unpin",
        "link" => "messages.link",
        "info" => "channels.info",
        _ => return Err(Fault::Invalid),
    }
    .to_owned())
}

fn reaches_connection(c: &Connection, op: &Operation) -> bool {
    if op.dm {
        c.config.rules.dm
    } else {
        c.config.allows_room(&op.channel)
    }
}

fn clean_destination(op: &Operation) -> bool {
    valid_id(&op.channel)
        && op.thread.as_deref().is_none_or(valid_id)
        && !op.message.contains('/')
        && !op.channel.contains('/')
}

fn clean_message(op: &Operation) -> bool {
    clean_destination(op) && valid_id(&op.message)
}

fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_ID_BYTES
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b':' | b'-'))
}

fn validate_api(provider: &str, op: &Operation) -> Result<(), Fault> {
    if !op.channel.is_empty()
        || op.thread.is_some()
        || !op.message.is_empty()
        || !op.text.is_empty()
        || !op.emoji.is_empty()
        || op.payload.as_ref().is_none_or(|v| !v.is_object())
    {
        return Err(Fault::Invalid);
    }
    let payload = op.payload.as_ref().ok_or(Fault::Invalid)?;
    if payload.as_object().is_none_or(|m| {
        m.keys()
            .any(|k| !matches!(k.as_str(), "method" | "path" | "query" | "body"))
            || !m.get("method").is_some_and(Value::is_string)
            || m.get("query").is_some_and(|v| !v.is_object())
            || m.get("body")
                .is_some_and(|v| !(v.is_object() || v.is_array()))
    }) {
        return Err(Fault::Invalid);
    }
    let method = payload["method"].as_str().ok_or(Fault::Invalid)?;
    if provider == "slack" {
        if payload.get("path").is_some()
            || method.split('.').any(|segment| {
                segment.is_empty()
                    || !segment
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'_')
            })
        {
            return Err(Fault::Invalid);
        }
    } else {
        if !matches!(method, "GET" | "POST" | "PUT" | "PATCH" | "DELETE") {
            return Err(Fault::Invalid);
        }
        let path = payload
            .get("path")
            .and_then(Value::as_str)
            .ok_or(Fault::Invalid)?;
        if !path.starts_with('/') || path.starts_with("//") || path.len() > 512 {
            return Err(Fault::Invalid);
        }
        let segments: Vec<_> = path[1..].split('/').collect();
        if segments.is_empty()
            || segments.iter().any(|s| {
                s.is_empty()
                    || *s == "."
                    || *s == ".."
                    || !s
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'@'))
            })
        {
            return Err(Fault::Invalid);
        }
    }
    Ok(())
}

fn api_key(provider: &str, op: &Operation) -> Result<String, Fault> {
    let payload = op.payload.as_ref().ok_or(Fault::Invalid)?;
    let method = payload["method"]
        .as_str()
        .ok_or(Fault::Invalid)?
        .to_ascii_lowercase();
    if provider == "slack" {
        return Ok(format!("api.{method}"));
    }
    let path = payload["path"].as_str().ok_or(Fault::Invalid)?;
    let segments = path[1..]
        .split('/')
        .map(|part| {
            if part == "@me" {
                "me".to_owned()
            } else if part.bytes().all(|b| b.is_ascii_digit()) {
                "id".to_owned()
            } else {
                part.to_ascii_lowercase()
            }
        })
        .collect::<Vec<_>>();
    Ok(format!("api.{}.{}", method, segments.join(".")))
}

pub(crate) async fn execute(
    pool: &PgPool,
    c: &Connection,
    op: &Operation,
    files: Vec<File>,
) -> Result<Value, Fault> {
    permission(&c.config.provider, op)?;
    if op.op == "api" {
        if !c.config.all_rooms || !c.config.blocked_rooms.is_empty() {
            return Err(Fault::Forbidden);
        }
    } else if !reaches_connection(c, op) {
        return Err(Fault::Forbidden);
    }

    guard::check(&op.text)?;
    if let Some(payload) = &op.payload {
        crate::documents::guarded(payload)?;
    }
    if files.len() > MAX_FILES
        || files.iter().any(|f| {
            f.name.is_empty()
                || f.name.contains('/')
                || f.name.contains('\\')
                || f.bytes.len() > MAX_BYTES
        })
    {
        return Err(Fault::Invalid);
    }
    let total = files.iter().try_fold(0usize, |sum, f| {
        sum.checked_add(f.bytes.len()).ok_or(Fault::Invalid)
    })?;
    if total > MAX_BYTES
        || (op.op == "upload" && !(1..=MAX_FILES).contains(&files.len()))
        || (op.op != "upload" && !files.is_empty())
    {
        return Err(Fault::Invalid);
    }
    registry::current(pool, c).await?;
    let secrets = registry::secrets(pool, c)?;
    let result = match c.config.provider.as_str() {
        "discord" => super::discord::platform_execute(pool, c, &secrets, op, files).await?,
        "slack" => super::slack::platform_execute(pool, c, &secrets, op, files).await?,
        _ => return Err(Fault::Invalid),
    };
    Ok(sanitize(result))
}

pub(crate) async fn read(pool: &PgPool, c: &Connection, op: &Operation) -> Result<File, Fault> {
    permission(&c.config.provider, op)?;
    if op.op != "read_file" || !reaches_connection(c, op) {
        return Err(Fault::Forbidden);
    }
    registry::current(pool, c).await?;
    let secrets = registry::secrets(pool, c)?;
    let file = match c.config.provider.as_str() {
        "discord" => super::discord::platform_read(pool, c, &secrets, op).await?,
        "slack" => super::slack::platform_read(pool, c, &secrets, op).await?,
        _ => return Err(Fault::Invalid),
    };
    if file.bytes.len() > MAX_BYTES
        || file.name.is_empty()
        || file.name.len() > 255
        || file.name.contains('/')
        || file.name.contains('\\')
        || file.name.contains(char::is_control)
    {
        return Err(Fault::Unavailable);
    }
    Ok(file)
}

/// Reject provider data that could disclose credentials or signed links. Do
/// this recursively so nested arrays/objects receive identical treatment.
fn sanitize(value: Value) -> Value {
    match value {
        Value::String(s) if guard::check(&s).is_err() || has_query_url(&s) => {
            Value::String(guard::WITHHELD.to_owned())
        }
        Value::Array(a) => Value::Array(a.into_iter().map(sanitize).collect()),
        Value::Object(m) => {
            let mut safe = Map::new();
            for (key, value) in m {
                if guard::check(&key).is_err() || has_query_url(&key) {
                    safe.insert(
                        guard::WITHHELD.to_owned(),
                        Value::String(guard::WITHHELD.to_owned()),
                    );
                } else if sensitive_key(&key) {
                    safe.insert(key, Value::String(guard::WITHHELD.to_owned()));
                } else {
                    safe.insert(key, sanitize(value));
                }
            }
            Value::Object(safe)
        }
        other => other,
    }
}

fn sensitive_key(key: &str) -> bool {
    let key = key.to_ascii_lowercase();
    [
        "token",
        "secret",
        "authorization",
        "webhook",
        "signature",
        "credential",
    ]
    .iter()
    .any(|part| key.contains(part))
}

fn has_query_url(value: &str) -> bool {
    value.split_whitespace().any(|word| {
        let lower = word.to_ascii_lowercase();
        (lower.starts_with("https://") || lower.starts_with("http://"))
            && word
                .split_once('?')
                .is_some_and(|(_, query)| !query.is_empty())
    })
}
#[cfg(test)]
mod tests {
    use super::*;

    fn api(method: &str, path: Option<&str>) -> Operation {
        let mut payload = serde_json::json!({ "method": method });
        if let Some(path) = path {
            payload["path"] = Value::String(path.to_owned());
        }
        Operation {
            op: "api".into(),
            payload: Some(payload),
            ..Operation::default()
        }
    }

    #[test]
    fn api_permission_normalizes_ids_without_aliasing_paths() {
        assert_eq!(
            permission("discord", &api("GET", Some("/guilds/123/roles")))
                .expect("valid Discord API route"),
            "api.get.guilds.id.roles"
        );
        assert_eq!(
            permission("discord", &api("GET", Some("/users/@me")))
                .expect("valid Discord API route"),
            "api.get.users.me"
        );
        assert_eq!(
            permission("slack", &api("chat_postMessage", None)).expect("valid Slack API method"),
            "api.chat_postmessage"
        );
    }

    #[test]
    fn api_rejects_path_syntax_that_could_escape_the_api_route() {
        for path in [
            "//evil.example/x",
            "/guilds/../roles",
            "/guilds/%2e%2e/roles",
            "/guilds/1;https://evil.example",
            "/guilds\\\\1",
            "/guilds/1?x=y",
            "/guilds//roles",
        ] {
            assert!(
                permission("discord", &api("GET", Some(path))).is_err(),
                "{path}"
            );
        }
        assert_eq!(
            permission("slack", &api("chat.postMessage", None)).expect("valid Slack API method"),
            "api.chat.postmessage"
        );
        assert!(permission("slack", &api("chat_postMessage", Some("/x"))).is_err());
        let dm = Operation {
            op: "read_file".into(),
            channel: "dm-id".into(),
            message: "file-id".into(),
            payload: Some(Value::String("file-id".into())),
            dm: true,
            ..Operation::default()
        };
        assert_eq!(
            permission("slack", &dm).expect("valid bound DM file read"),
            "files.read"
        );
    }

    #[test]
    fn result_guard_checks_nested_credentials_and_signed_urls() {
        assert_eq!(
            sanitize(serde_json::json!({"files":[{"url":"https://cdn.example/x?sig=secret"}]}))["files"]
                [0]["url"],
            guard::WITHHELD
        );
        assert_eq!(
            sanitize(serde_json::json!([{"nested":[concat!("xoxb-", "synthetic1")]}]))[0]["nested"]
                [0],
            guard::WITHHELD
        );
        assert_eq!(
            sanitize(serde_json::json!({"token":"abc","ok":true,"count":2})),
            serde_json::json!({"token":guard::WITHHELD,"ok":true,"count":2})
        );
    }
}
