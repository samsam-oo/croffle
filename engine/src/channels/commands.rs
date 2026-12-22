//! Outbound operations on a managed channel connection ([`super::registry`]).
//!
//! [`deliver`] is the only way to a provider: for the operations an AI turn
//! asks for ([`crate::ai::tools`]), which checks the bot's grant and any
//! approval first, and for the fixed answers and status marks of a
//! conversation. It refuses a malformed operation, a room the connection
//! does not name, and credential-shaped text, and rechecks that the
//! connection is still enabled at the caller's revision with an active
//! sponsor before its secrets are read. Nothing is ever resent: an
//! `Unavailable` answer may follow a message the provider did post.
//!
//! `typing`, `stop_typing`, and the drafts serve a running answer only: the
//! agent's commands do not offer them.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::PgPool;

use super::registry::{self, Connection};
use super::{discord, slack, webhook};
use crate::{Fault, documents, guard};

/// Longest message ID, thread ID, room ID, or emoji, in bytes.
const MAX_ID_BYTES: usize = 128;

/// One operation; omitted fields are empty. Which ones it takes depends on
/// `op`, see [`Operation::validate`]. It holds message text, so it has no
/// `Debug`.
#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Operation {
    pub(crate) op: String,
    pub(crate) connection_id: Option<String>,
    /// The room, always the parent of `thread`.
    pub(crate) channel: String,
    pub(crate) message: String,
    /// A `reply` whose thread is its own `message` starts that thread.
    pub(crate) thread: Option<String>,
    pub(crate) text: String,
    pub(crate) emoji: String,
    /// The JSON body of an outgoing webhook.
    pub(crate) payload: Option<Value>,
}

impl Operation {
    /// Whether the operation has exactly the fields `provider` needs for it:
    /// `payload` alone for an outgoing webhook's `send`; else a `channel`
    /// and for `send` a `text`, for `reply` a `message` and `text`, for
    /// `react` and `unreact` a `message` and `emoji`, and for `typing`
    /// nothing more. `thread` is optional in a chat, except that Slack's
    /// `typing` and `stop_typing` need it. Slack's `draft` takes nothing
    /// more; `finish_draft` and `discard_draft` name the draft as `message`,
    /// the first with the final `text`. The providers check their own ID and
    /// emoji formats and text length.
    pub(crate) fn validate(&self, provider: &str) -> Result<(), Fault> {
        let (message, text, emoji) = match (provider, self.op.as_str()) {
            ("outgoing", "send") => {
                let bare = self.channel.is_empty()
                    && self.message.is_empty()
                    && self.thread.is_none()
                    && self.text.is_empty()
                    && self.emoji.is_empty();
                return (bare && self.payload.is_some())
                    .then_some(())
                    .ok_or(Fault::Invalid);
            }
            ("discord" | "slack", "send") => (false, true, false),
            ("discord" | "slack", "reply") => (true, true, false),
            ("discord" | "slack", "react" | "unreact") => (true, false, true),
            ("discord", "typing") | ("slack", "draft") => (false, false, false),
            ("slack", "typing" | "stop_typing") if self.thread.is_some() => (false, false, false),
            ("slack", "finish_draft") => (true, true, false),
            ("slack", "discard_draft") => (true, false, false),
            _ => return Err(Fault::Invalid),
        };
        let valid = id(&self.channel)
            && self.thread.as_deref().is_none_or(id)
            && self.message.is_empty() != message
            && (!message || id(&self.message))
            && self.text.trim().is_empty() != text
            && !self.text.contains('\0')
            && self.emoji.is_empty() != emoji
            && self.emoji.len() <= MAX_ID_BYTES
            && !self.emoji.contains(char::is_control)
            && self.payload.is_none();
        valid.then_some(()).ok_or(Fault::Invalid)
    }
}

/// A provider ID that cannot leave its place in a URL or a JSON field.
fn id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_ID_BYTES
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b':' | b'-'))
}

/// Whether `c` reaches `op`'s room: one it names or, with direct messages
/// on, another one for an answer only. The caller answers just messages the
/// policy accepted, so such a room is the direct message it came from; an
/// agent's operation never gets here with one.
fn reaches(c: &Connection, op: &Operation) -> bool {
    c.config.provider == "outgoing"
        || c.config.rooms.contains(&op.channel)
        || (op.op != "send" && c.config.rules_for(&op.channel).dm)
}

/// Runs `op` on `c`, as it was when the caller chose it, and answers the
/// provider's message ID for `send`, `reply`, `draft`, and `finish_draft`,
/// else a fixed text.
/// `Invalid` for a malformed operation or credential-shaped text,
/// `Forbidden` for a room `c` does not reach, and whatever
/// [`registry::current`] and the provider answer.
pub(crate) async fn deliver(
    pool: &PgPool,
    c: &Connection,
    op: &Operation,
) -> Result<String, Fault> {
    let provider = c.config.provider.as_str();
    op.validate(provider)?;
    if !reaches(c, op) {
        return Err(Fault::Forbidden);
    }
    guard::check(&op.text)?;
    op.payload.as_ref().map_or(Ok(()), documents::guarded)?;
    registry::current(pool, c).await?;
    let secrets = registry::secrets(c)?;
    match provider {
        "discord" => discord::execute(c, &secrets, op).await,
        "slack" => slack::execute(c, &secrets, op).await,
        "outgoing" => webhook::execute(c, &secrets, op).await,
        _ => Err(Fault::Invalid),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn valid(provider: &str, op: Value) -> bool {
        serde_json::from_value::<Operation>(op).is_ok_and(|op| op.validate(provider).is_ok())
    }

    #[test]
    fn an_operation_takes_only_its_own_fields() {
        for op in [
            json!({"op": "send", "channel": "C1", "text": "hi"}),
            json!({"op": "send", "channel": "C1", "thread": "17.01", "text": "hi"}),
            json!({"op": "reply", "channel": "C1", "message": "17.01", "text": "hi"}),
            json!({"op": "react", "channel": "C1", "message": "17.01", "emoji": "eyes"}),
            json!({"op": "unreact", "channel": "C1", "message": "17.01", "emoji": "eyes"}),
        ] {
            assert!(valid("slack", op.clone()), "{op}");
            assert!(valid("discord", op.clone()), "{op}");
            assert!(!valid("outgoing", op.clone()), "{op}");
            assert!(!valid("incoming", op.clone()), "{op}");
        }
        for op in [
            json!({"op": "send", "text": "hi"}),
            json!({"op": "send", "channel": "C1", "text": "  "}),
            json!({"op": "send", "channel": "C1", "message": "17.01", "text": "hi"}),
            json!({"op": "send", "channel": "C1", "text": "hi", "payload": {}}),
            json!({"op": "send", "channel": "C1/../C2", "text": "hi"}),
            json!({"op": "send", "channel": "C1", "thread": "", "text": "hi"}),
            json!({"op": "reply", "channel": "C1", "text": "hi"}),
            json!({"op": "reply", "channel": "C1", "message": "a/b", "text": "hi"}),
            json!({"op": "react", "channel": "C1", "message": "17.01"}),
            json!({"op": "react", "channel": "C1", "message": "1", "emoji": "a", "text": "b"}),
            json!({"op": "delete", "channel": "C1", "message": "17.01"}),
            json!({"op": "send", "channel": "C1", "text": "hi", "bot": 1}),
        ] {
            assert!(!valid("slack", op.clone()), "{op}");
        }
        assert!(valid("discord", json!({"op": "typing", "channel": "1"})));
        assert!(valid(
            "outgoing",
            json!({"op": "send", "payload": {"a": 1}})
        ));
        assert!(!valid("outgoing", json!({"op": "send"})));
        assert!(!valid(
            "outgoing",
            json!({"op": "send", "channel": "https", "payload": {"a": 1}})
        ));
    }

    #[test]
    fn slack_status_and_drafts_take_only_their_own_fields() {
        for op in [
            json!({"op": "typing", "channel": "C1", "thread": "17.01"}),
            json!({"op": "stop_typing", "channel": "C1", "thread": "17.01"}),
            json!({"op": "draft", "channel": "C1"}),
            json!({"op": "draft", "channel": "C1", "thread": "17.01"}),
            json!({"op": "finish_draft", "channel": "C1", "message": "17.02", "text": "hi"}),
            json!({"op": "discard_draft", "channel": "C1", "message": "17.02"}),
        ] {
            assert!(valid("slack", op.clone()), "{op}");
            assert!(!valid("outgoing", op.clone()), "{op}");
            assert_eq!(valid("discord", op.clone()), op["op"] == "typing", "{op}");
        }
        for op in [
            json!({"op": "typing", "channel": "C1"}),
            json!({"op": "stop_typing", "channel": "C1"}),
            json!({"op": "typing", "channel": "C1", "thread": "17.01", "text": "hi"}),
            json!({"op": "stop_typing", "channel": "C1", "thread": "17.01", "message": "17.02"}),
            json!({"op": "draft", "channel": "C1", "text": "hi"}),
            json!({"op": "draft", "channel": "C1", "message": "17.02"}),
            json!({"op": "finish_draft", "channel": "C1", "message": "17.02"}),
            json!({"op": "finish_draft", "channel": "C1", "text": "hi"}),
            json!({"op": "discard_draft", "channel": "C1"}),
            json!({"op": "discard_draft", "channel": "C1", "message": "17.02", "text": "hi"}),
        ] {
            assert!(!valid("slack", op.clone()), "{op}");
        }
    }
}
