//! croffle wire protocol: generated protobuf types and a validated codec.
//!
//! Untrusted app bytes go through [`decode_envelope`] for the live log or
//! [`decode_rpc`] for typed RPC. Both bound the input before parsing and accept
//! only canonical protobuf with a validated payload. [`encode_envelope`] and
//! [`encode_rpc`] apply the same wire rules to outgoing messages. RPC request
//! semantics and connection state are validated by the transport and handlers.

use std::error::Error;
use std::fmt;

use prost::Message;

mod media;
mod rpc;
mod value;

pub use media::{MAX_MEDIA_BYTES, decode_media, encode_media};
pub use rpc::{
    MAX_RPC_ARGUMENT_BYTES, MAX_RPC_BYTES, MAX_RPC_REPLY_BYTES, RPC_CHUNK_BYTES, decode_rpc,
    encode_rpc,
};
pub use value::{MAX_VALUE_BYTES, MAX_VALUE_DEPTH, MAX_VALUE_NODES, decode_value, encode_value};

/// Generated types for the `croffle.v1` protobuf package.
pub mod v1 {
    include!(concat!(env!("OUT_DIR"), "/croffle.v1.rs"));

    /// Shows only the lengths of `text`, `data`, and `hostname`, which carry
    /// node keys, JSON-RPC payloads, screen bytes, and host names that must
    /// not reach logs.
    impl std::fmt::Debug for NodeFrame {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.debug_struct("NodeFrame")
                .field("kind", &self.kind)
                .field("id", &self.id)
                .field("text_len", &self.text.len())
                .field("data_len", &self.data.len())
                .field("scopes", &self.scopes)
                .field("hostname_len", &self.hostname.len())
                .finish()
        }
    }
}

use v1::Envelope;
use v1::envelope::Payload;

/// Protocol version spoken by this crate, announced in [`v1::Hello`].
pub const PROTOCOL_VERSION: u32 = 1;

/// Largest encoded envelope accepted by [`decode_envelope`], in bytes.
///
/// Every envelope that passes [`validate`] encodes to fewer bytes, because
/// all of its text fields are bounded.
pub const MAX_ENVELOPE_BYTES: usize = 64 * 1024;

/// Largest text accepted in any text field, in UTF-8 bytes.
pub const MAX_CHAT_TEXT_BYTES: usize = 16 * 1024;

/// Largest [`v1::Authenticate::key`] accepted, in bytes.
pub const MAX_KEY_BYTES: usize = 128;

/// Largest [`v1::Event::kind`] or [`v1::Error::code`] accepted, in bytes.
pub const MAX_NAME_BYTES: usize = 64;

/// Largest [`v1::ChatModel::model`] accepted, in bytes.
pub const MAX_MODEL_BYTES: usize = 96;

/// Largest [`v1::ChatModel::effort`] level accepted, in bytes.
pub const MAX_EFFORT_BYTES: usize = 32;

/// Largest [`v1::ChatModel::account_id`] accepted: 2^53 - 1, the largest
/// integer a JavaScript number holds exactly.
pub const MAX_ACCOUNT_ID: i64 = (1 << 53) - 1;

/// Latest [`v1::Event::created_at_ms`] accepted: 8.64e15 Unix milliseconds,
/// the latest time a JavaScript `Date` holds. Zero means unknown.
pub const MAX_CREATED_AT_MS: i64 = 8_640_000_000_000_000;

/// Most images of one message: [`v1::SendChat::image_ids`] and
/// [`v1::Event::image_count`].
pub const MAX_CHAT_IMAGES: usize = 6;

/// Most images and files of one message together:
/// [`v1::SendChat::image_ids`] with [`v1::SendChat::file_ids`], and
/// [`v1::Event::image_count`] with [`v1::Event::file_count`].
pub const MAX_CHAT_ATTACHMENTS: usize = 6;

/// Length of each of [`v1::SendChat::image_ids`] and
/// [`v1::SendChat::file_ids`], and of the IDs in a [`v1::Post`], in bytes.
pub const UPLOAD_ID_BYTES: usize = 32;

/// Longest [`v1::PostFile::name`], in characters.
pub const MAX_FILE_NAME_CHARS: usize = 128;

/// Most distinct emoji in [`v1::Post::reactions`].
pub const MAX_POST_REACTIONS: usize = 128;
/// Most active actor/emoji pairs in one [`v1::Post`].
pub const MAX_REACTORS: usize = 512;

/// Longest [`v1::PostReaction::emoji`] and [`v1::Post::emoji`], in bytes.
pub const MAX_EMOJI_BYTES: usize = 64;

/// Kinds of the entries that change a post.
const CHANGES: [&str; 3] = ["post_edit", "post_delete", "post_react"];

/// [`v1::Event::kind`] of a gallery the AI shows.
pub const ASSISTANT_IMAGES: &str = "assistant_images";

/// Start of every [`v1::Event::kind`] that has a [`v1::Event::post`], and only
/// of those.
pub const POST: &str = "post";

/// [`v1::Post::author_bot`] or [`v1::Post::to_bot`] of an only bot whose number
/// this engine never learned.
pub const UNNUMBERED_BOT: i64 = -1;

/// Values of [`v1::ChatModel::provider`].
pub const MODEL_PROVIDERS: [&str; 2] = ["codex", "claude"];

/// Reason an envelope was rejected.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum WireError {
    /// The input or output exceeds the applicable codec's byte limit.
    TooLarge {
        /// Length of the rejected input in bytes.
        len: usize,
    },
    /// The input is not a valid protobuf encoding of an envelope.
    Malformed(prost::DecodeError),
    /// The input differs from the canonical encoding of the decoded message:
    /// unknown, repeated, or reordered fields, padded varints, or
    /// non-canonical values.
    NonCanonical,
    /// The envelope has no payload, or a payload this version does not know.
    MissingPayload,
    /// [`v1::Hello::protocol_version`] is zero.
    ZeroProtocolVersion,
    /// A text field that must not be empty is empty; the text of a
    /// [`v1::SendChat`] may be when it has images or files.
    EmptyChatText,
    /// A text field is longer than [`MAX_CHAT_TEXT_BYTES`].
    ChatTextTooLong {
        /// Length of the rejected text in UTF-8 bytes.
        len: usize,
    },
    /// The named schema field breaks its rule: a non-positive required ID, a
    /// negative optional ID or cursor, an event time out of range, or a
    /// malformed key, kind, code, provider, model, effort, saved-model flag,
    /// fast mode, account, image or file ID list, image or file count, reply
    /// mark, or post.
    InvalidField(&'static str),
}

impl fmt::Display for WireError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLarge { len } => {
                write!(f, "wire payload of {len} bytes exceeds its size limit")
            }
            Self::Malformed(_) => f.write_str("envelope is not valid protobuf"),
            Self::NonCanonical => f.write_str("envelope is not canonically encoded"),
            Self::MissingPayload => f.write_str("envelope has no known payload"),
            Self::ZeroProtocolVersion => f.write_str("hello has protocol version zero"),
            Self::EmptyChatText => f.write_str("text is empty"),
            Self::ChatTextTooLong { len } => write!(
                f,
                "text of {len} bytes exceeds the limit of {MAX_CHAT_TEXT_BYTES} bytes"
            ),
            Self::InvalidField(field) => write!(f, "field {field} is invalid"),
        }
    }
}

impl Error for WireError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Malformed(error) => Some(error),
            _ => None,
        }
    }
}

/// Decodes and validates an envelope received from an untrusted peer.
///
/// The size limit is checked before any parsing. Only canonical encodings are
/// accepted, so unknown fields are rejected rather than silently dropped.
pub fn decode_envelope(bytes: &[u8]) -> Result<Envelope, WireError> {
    if bytes.len() > MAX_ENVELOPE_BYTES {
        return Err(WireError::TooLarge { len: bytes.len() });
    }
    let envelope = Envelope::decode(bytes).map_err(WireError::Malformed)?;
    // The decoder tolerates unknown or repeated fields, padded varints, and
    // explicit defaults, which are longer than the canonical encoding, but
    // also reordered fields and non-canonical values such as a bool encoded
    // as 2, which are not. Only a byte comparison catches all of them; the
    // length check skips the re-encoding for the common case.
    if envelope.encoded_len() != bytes.len() || envelope.encode_to_vec() != bytes {
        return Err(WireError::NonCanonical);
    }
    validate(&envelope)?;
    Ok(envelope)
}

/// Validates an envelope and encodes it.
pub fn encode_envelope(envelope: &Envelope) -> Result<Vec<u8>, WireError> {
    validate(envelope)?;
    Ok(envelope.encode_to_vec())
}

/// Checks the semantic rules every envelope must satisfy.
pub fn validate(envelope: &Envelope) -> Result<(), WireError> {
    match &envelope.payload {
        None => Err(WireError::MissingPayload),
        Some(Payload::Hello(hello)) if hello.protocol_version == 0 => {
            Err(WireError::ZeroProtocolVersion)
        }
        Some(Payload::Hello(_) | Payload::Ping(_)) => Ok(()),
        Some(Payload::ChatMessage(message)) => required_text(&message.text),
        Some(Payload::Authenticate(auth)) => validate_authenticate(auth),
        Some(Payload::SendChat(send)) => validate_send_chat(send),
        Some(Payload::Decide(decide)) => check(decide.approval_id > 0, "approval_id"),
        Some(Payload::Event(event)) => validate_event(event),
        Some(Payload::Error(error)) => check(is_name(&error.code), "code"),
        Some(Payload::Ready(ready)) => {
            check(ready.device_id > 0, "device_id")?;
            check(ready.cursor >= 0, "cursor")
        }
    }
}

fn validate_send_chat(send: &v1::SendChat) -> Result<(), WireError> {
    check(send.session_id > 0, "session_id")?;
    check(are_upload_ids(&send.image_ids), "image_ids")?;
    check(
        are_upload_ids(&send.file_ids)
            && send.image_ids.len() + send.file_ids.len() <= MAX_CHAT_ATTACHMENTS,
        "file_ids",
    )?;
    check(send.reply_to >= 0, "reply_to")?;
    if send.image_ids.is_empty() && send.file_ids.is_empty() {
        required_text(&send.text)?;
    } else {
        bounded_text(&send.text)?;
    }
    let Some(choice) = &send.model_override else {
        return Ok(());
    };
    check(
        MODEL_PROVIDERS.contains(&choice.provider.as_str()),
        "provider",
    )?;
    check(is_model(&choice.model), "model")?;
    check(
        choice
            .effort
            .as_deref()
            .is_none_or(|effort| effort.is_empty() || is_effort(effort)),
        "effort",
    )?;
    check(
        choice
            .account_id
            .is_none_or(|id| (1..=MAX_ACCOUNT_ID).contains(&id)),
        "account_id",
    )?;
    // A pinned account runs exactly the named model, never a saved model.
    check(
        !choice.use_saved_model
            || (choice.model.is_empty()
                && choice.account_id.is_none()
                && (choice.effort.is_some() || choice.fast.is_some())),
        "use_saved_model",
    )?;
    // The engine knows model-specific fast support; the default names none.
    check(
        choice.fast != Some(true) || choice.use_saved_model || !choice.model.is_empty(),
        "fast",
    )
}

fn validate_authenticate(auth: &v1::Authenticate) -> Result<(), WireError> {
    check(is_key(&auth.key), "key")?;
    check(auth.cursor >= 0, "cursor")
}

fn validate_event(event: &v1::Event) -> Result<(), WireError> {
    check(event.cursor > 0, "cursor")?;
    check(is_name(&event.kind), "kind")?;
    check(event.bot_id >= 0, "bot_id")?;
    check(event.session_id >= 0, "session_id")?;
    check(event.approval_id >= 0, "approval_id")?;
    check(event.kind.starts_with(POST) == event.post.is_some(), "post")?;
    if let Some(reactions) = &event.chat_reactions {
        check(
            event.post.is_none()
                && event.bot_id > 0
                && event.session_id > 0
                && matches!(
                    event.kind.as_str(),
                    "user"
                        | "assistant_images"
                        | "import_user"
                        | "import_assistant"
                        | "ai_started"
                        | "ai_boundary"
                        | "ai_delta"
                        | "ai_steered"
                        | "ai_fallback"
                        | "assistant_part"
                        | "assistant"
                        | "ai_cancelled"
                        | "ai_failed"
                )
                && reactions.changed > event.cursor
                && valid_reactions(&reactions.reactions, true),
            "chat_reactions",
        )?;
    }
    if let Some(post) = &event.post {
        check(event.actor_id == 0, "actor_id")?;
        check(event.bot_id == 0, "bot_id")?;
        check(event.session_id > 0, "session_id")?;
        validate_post(post)?;
        validate_changes(event, post)?;
    } else {
        check(event.actor_id > 0, "actor_id")?;
    }
    check(
        (0..=MAX_CREATED_AT_MS).contains(&event.created_at_ms),
        "created_at_ms",
    )?;
    let images = event.image_count as usize;
    check(
        match event.kind.as_str() {
            "user" | "import_user" | "import_assistant" | POST => images <= MAX_CHAT_IMAGES,
            ASSISTANT_IMAGES => (1..=MAX_CHAT_IMAGES).contains(&images),
            _ => images == 0,
        },
        "image_count",
    )?;
    // `images` is at most MAX_CHAT_IMAGES here.
    check(
        match event.kind.as_str() {
            "user" | POST => {
                event.file_count as usize <= MAX_CHAT_ATTACHMENTS.saturating_sub(images)
            }
            _ => event.file_count == 0,
        },
        "file_count",
    )?;
    if let Some(post) = &event.post {
        let shown = post.files.iter().filter(|file| file.image).count();
        check(
            shown == images && post.files.len() - shown == event.file_count as usize,
            "files",
        )?;
    }
    check(event.call_id >= 0, "call_id")?;
    check(
        event.reply_to == 0 || (event.reply_to > 0 && event.kind == "user"),
        "reply_to",
    )?;
    bounded_text(&event.text)
}

fn validate_post(post: &v1::Post) -> Result<(), WireError> {
    let absent_or_id = |id: &str| id.is_empty() || is_id(id);
    check(post.room_seq > 0, "room_seq")?;
    check(is_id(&post.author), "author")?;
    check(post.author_bot >= UNNUMBERED_BOT, "author_bot")?;
    check(is_id(&post.id), "id")?;
    check(is_name(&post.step), "step")?;
    check(absent_or_id(&post.to), "to")?;
    check(
        post.to_bot >= UNNUMBERED_BOT && (post.to_bot == 0) == post.to.is_empty(),
        "to_bot",
    )?;
    check(absent_or_id(&post.answers), "answers")?;
    check(absent_or_id(&post.quote), "quote")?;
    check(absent_or_id(&post.batch), "batch")?;
    check(
        post.files.iter().all(|file| {
            is_id(&file.id)
                && file.name.chars().count() <= MAX_FILE_NAME_CHARS
                && file.name.is_empty() == file.image
                && (1..=MAX_NAME_BYTES).contains(&file.r#type.len())
                && file.size > 0
        }),
        "files",
    )
}

/// What only some kinds of entries have.
fn validate_changes(event: &v1::Event, post: &v1::Post) -> Result<(), WireError> {
    let kind = event.kind.as_str();
    check(
        CHANGES.contains(&kind) == !post.of.is_empty() && (post.of.is_empty() || is_id(&post.of)),
        "of",
    )?;
    let is_emoji = |emoji: &str| (1..=MAX_EMOJI_BYTES).contains(&emoji.len());
    let reacts = kind == "post_react";
    check(
        if reacts {
            is_emoji(&post.emoji)
        } else {
            post.emoji.is_empty() && !post.on
        },
        "emoji",
    )?;
    check(
        !post.deleted
            || (kind == POST
                && event.text.is_empty()
                && post.files.is_empty()
                && post.quote.is_empty()
                && post.changed == 0),
        "deleted",
    )?;
    check(
        post.changed == 0 || (kind == POST && post.changed > post.room_seq),
        "changed",
    )?;
    check(!post.edited || post.changed > 0, "edited")?;
    check(
        (post.reactions.is_empty() || post.changed > 0) && valid_reactions(&post.reactions, false),
        "reactions",
    )
}

/// Wire validation bounds shape and aggregate size; the engine checks that
/// emoji are Unicode emoji graphemes before storing a new reaction.
fn valid_reactions(reactions: &[v1::PostReaction], private: bool) -> bool {
    let pairs: usize = reactions.iter().map(|reaction| reaction.by.len()).sum();
    if reactions.len() > if private { 16 } else { MAX_POST_REACTIONS }
        || pairs > if private { 16 } else { MAX_REACTORS }
    {
        return false;
    }
    let mut counts = std::collections::HashMap::new();
    reactions.iter().enumerate().all(|(at, reaction)| {
        (1..=MAX_EMOJI_BYTES).contains(&reaction.emoji.len())
            && !reaction.by.is_empty()
            && reactions[..at]
                .iter()
                .all(|other| other.emoji != reaction.emoji)
            && reaction.by.iter().enumerate().all(|(index, actor)| {
                (if private {
                    matches!(actor.as_str(), "user" | "bot")
                } else {
                    is_reaction_actor(actor)
                }) && !reaction.by[..index].contains(actor)
                    && {
                        let count = counts.entry(actor.as_str()).or_insert(0_u8);
                        *count += 1;
                        *count <= 8
                    }
            })
    })
}

fn is_reaction_actor(actor: &str) -> bool {
    if is_id(actor) {
        return true;
    }
    let Some((owner, bot)) = actor.split_once(':') else {
        return false;
    };
    is_id(owner)
        && bot.starts_with(|c: char| matches!(c, '1'..='9'))
        && bot.bytes().all(|byte| byte.is_ascii_digit())
        && bot.parse::<i64>().is_ok_and(|id| id > 0)
}

fn check(valid: bool, field: &'static str) -> Result<(), WireError> {
    if valid {
        Ok(())
    } else {
        Err(WireError::InvalidField(field))
    }
}

fn required_text(text: &str) -> Result<(), WireError> {
    if text.is_empty() {
        return Err(WireError::EmptyChatText);
    }
    bounded_text(text)
}

fn bounded_text(text: &str) -> Result<(), WireError> {
    match text.len() {
        len if len > MAX_CHAT_TEXT_BYTES => Err(WireError::ChatTextTooLong { len }),
        _ => Ok(()),
    }
}

/// Whether `model` names a model the way an AI choice does: empty for the
/// provider's default, or 1 to [`MAX_MODEL_BYTES`] ASCII characters starting
/// with a letter or digit, then letters, digits, and `._:-`.
pub fn is_model(model: &str) -> bool {
    model.is_empty()
        || (model.len() <= MAX_MODEL_BYTES
            && model.starts_with(|c: char| c.is_ascii_alphanumeric())
            && model
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"._:-".contains(&byte)))
}

/// Whether `effort` is shaped like a reasoning effort level: 1 to
/// [`MAX_EFFORT_BYTES`] lowercase ASCII letters, digits, `_`, and `-`,
/// starting with a letter. Empty (Auto) is not a level. Which levels a
/// model takes only its provider's CLI knows.
pub fn is_effort(effort: &str) -> bool {
    effort.len() <= MAX_EFFORT_BYTES
        && matches!(
            effort.as_bytes(),
            [b'a'..=b'z', rest @ ..]
                if rest.iter().all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'-'))
        )
}

/// 1 to [`MAX_KEY_BYTES`] lowercase hexadecimal characters.
fn is_key(key: &str) -> bool {
    (1..=MAX_KEY_BYTES).contains(&key.len()) && is_hex(key)
}

/// At most [`MAX_CHAT_ATTACHMENTS`] distinct IDs of [`UPLOAD_ID_BYTES`]
/// lowercase hexadecimal characters. An empty list is valid.
pub fn are_upload_ids(ids: &[String]) -> bool {
    ids.len() <= MAX_CHAT_ATTACHMENTS
        && ids
            .iter()
            .enumerate()
            .all(|(i, id)| is_id(id) && !ids[..i].contains(id))
}

/// An upload, account or post ID.
fn is_id(id: &str) -> bool {
    id.len() == UPLOAD_ID_BYTES && is_hex(id)
}

fn is_hex(text: &str) -> bool {
    text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// 1 to [`MAX_NAME_BYTES`] lowercase ASCII letters, digits, and underscores,
/// starting with a letter.
fn is_name(name: &str) -> bool {
    name.len() <= MAX_NAME_BYTES
        && matches!(
            name.as_bytes(),
            [b'a'..=b'z', rest @ ..]
                if rest.iter().all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'_'))
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use v1::{
        Authenticate, ChatMessage, ChatModel, Decide, Error, Event, Hello, Ping, Post, PostFile,
        Ready, SendChat,
    };

    fn chat(text: String) -> Envelope {
        envelope(Payload::ChatMessage(ChatMessage { text }))
    }

    fn envelope(payload: Payload) -> Envelope {
        Envelope {
            payload: Some(payload),
        }
    }

    fn chat_model(provider: &str, model: &str) -> ChatModel {
        ChatModel {
            provider: provider.to_owned(),
            model: model.to_owned(),
            effort: None,
            use_saved_model: false,
            fast: None,
            account_id: None,
        }
    }

    fn send_override(choice: ChatModel) -> Envelope {
        envelope(Payload::SendChat(SendChat {
            session_id: 1,
            text: "hi".to_owned(),
            model_override: Some(choice),
            image_ids: Vec::new(),
            file_ids: Vec::new(),
            reply_to: 0,
        }))
    }

    fn send_images(text: &str, image_ids: Vec<String>) -> Envelope {
        send_files(text, image_ids, Vec::new())
    }

    fn send_files(text: &str, image_ids: Vec<String>, file_ids: Vec<String>) -> Envelope {
        envelope(Payload::SendChat(SendChat {
            session_id: 1,
            text: text.to_owned(),
            model_override: None,
            image_ids,
            file_ids,
            reply_to: 0,
        }))
    }

    /// `count` distinct upload IDs.
    fn upload_ids(count: usize) -> Vec<String> {
        (0..count).map(|i| format!("{i:032x}")).collect()
    }

    fn event_images(kind: &str, image_count: u32) -> Envelope {
        envelope(Payload::Event(Event {
            kind: kind.to_owned(),
            text: String::new(),
            image_count,
            ..event()
        }))
    }

    fn event_files(kind: &str, image_count: u32, file_count: u32) -> Envelope {
        envelope(Payload::Event(Event {
            kind: kind.to_owned(),
            text: String::new(),
            image_count,
            file_count,
            ..event()
        }))
    }

    fn event_call(call_id: i64) -> Envelope {
        envelope(Payload::Event(Event {
            kind: "result".to_owned(),
            call_id,
            ..event()
        }))
    }

    fn send_reply(reply_to: i64) -> Envelope {
        envelope(Payload::SendChat(SendChat {
            session_id: 1,
            text: "hi".to_owned(),
            reply_to,
            ..SendChat::default()
        }))
    }

    fn event_reply(kind: &str, reply_to: i64) -> Envelope {
        envelope(Payload::Event(Event {
            kind: kind.to_owned(),
            reply_to,
            ..event()
        }))
    }

    fn send_with(provider: &str, model: &str) -> Envelope {
        send_override(chat_model(provider, model))
    }

    fn send_effort(provider: &str, effort: &str) -> Envelope {
        send_override(ChatModel {
            effort: Some(effort.to_owned()),
            ..chat_model(provider, "")
        })
    }

    fn send_fast(provider: &str, model: &str, fast: bool) -> Envelope {
        send_override(ChatModel {
            fast: Some(fast),
            ..chat_model(provider, model)
        })
    }

    fn send_saved_model(model: &str, effort: Option<&str>, fast: Option<bool>) -> Envelope {
        send_override(ChatModel {
            effort: effort.map(str::to_owned),
            use_saved_model: true,
            fast,
            ..chat_model("claude", model)
        })
    }

    fn send_account(account_id: i64) -> Envelope {
        send_override(ChatModel {
            account_id: Some(account_id),
            ..chat_model("codex", "")
        })
    }

    fn event() -> Event {
        Event {
            cursor: 1,
            kind: "user".to_owned(),
            bot_id: 1,
            session_id: 1,
            text: "hi".to_owned(),
            approval_id: 0,
            actor_id: 1,
            created_at_ms: 1_797_759_000_000,
            image_count: 0,
            call_id: 0,
            file_count: 0,
            reply_to: 0,
            post: None,
            chat_reactions: None,
        }
    }

    /// The largest post: every ID set and the longest numbers and step.
    fn post() -> Post {
        let id = || "ab".repeat(UPLOAD_ID_BYTES / 2);
        Post {
            room_seq: i64::MAX,
            author: id(),
            author_bot: UNNUMBERED_BOT,
            id: id(),
            step: "a".repeat(MAX_NAME_BYTES),
            to: id(),
            to_bot: UNNUMBERED_BOT,
            answers: id(),
            quote: id(),
            batch: id(),
            files: Vec::new(),
            of: String::new(),
            emoji: String::new(),
            on: false,
            deleted: false,
            edited: false,
            changed: 0,
            reactions: Vec::new(),
        }
    }

    fn reaction(emoji: char) -> v1::PostReaction {
        v1::PostReaction {
            emoji: emoji.to_string().repeat(MAX_EMOJI_BYTES / emoji.len_utf8()),
            by: (0..4).map(|actor| format!("{actor:032x}")).collect(),
        }
    }

    /// The largest structurally valid reaction set: 128 distinct 64-byte
    /// strings and 512 pairs, all with the longest owner/bot actor keys.
    fn max_reactions() -> Vec<v1::PostReaction> {
        (0..MAX_POST_REACTIONS)
            .map(|emoji| v1::PostReaction {
                emoji: format!("{emoji:064x}"),
                by: (0..4)
                    .map(|actor| format!("{:032x}:{}", emoji * 4 + actor, i64::MAX))
                    .collect(),
            })
            .collect()
    }

    fn private_reactions(reactions: Vec<v1::PostReaction>) -> Envelope {
        envelope(Payload::Event(Event {
            chat_reactions: Some(v1::ChatReactions {
                changed: 2,
                reactions,
            }),
            ..event()
        }))
    }

    fn of(c: &str) -> Post {
        Post {
            of: c.repeat(UPLOAD_ID_BYTES),
            ..Post::default()
        }
    }

    fn changed(changed: i64, reactions: Vec<v1::PostReaction>) -> Post {
        Post {
            changed,
            reactions,
            ..Post::default()
        }
    }

    /// The smallest entry of a kind of its own.
    fn entry(kind: &str, post: Post) -> Envelope {
        let id = |c: &str| c.repeat(UPLOAD_ID_BYTES);
        envelope(Payload::Event(Event {
            text: String::new(),
            ..posted(
                kind,
                Post {
                    room_seq: 1,
                    author: id("a"),
                    id: id("b"),
                    step: "message".to_owned(),
                    ..post
                },
            )
        }))
    }

    /// The largest file of a post.
    fn post_file() -> PostFile {
        PostFile {
            id: "ab".repeat(UPLOAD_ID_BYTES / 2),
            name: "\u{1F600}".repeat(MAX_FILE_NAME_CHARS),
            r#type: "a".repeat(MAX_NAME_BYTES),
            size: u32::MAX,
            image: false,
        }
    }

    fn event_with(images: u32, count: u32, files: Vec<PostFile>) -> Envelope {
        envelope(Payload::Event(Event {
            image_count: images,
            file_count: count,
            ..posted("post", Post { files, ..post() })
        }))
    }

    fn event_post(kind: &str, post: Post) -> Envelope {
        envelope(Payload::Event(posted(kind, post)))
    }

    fn posted(kind: &str, post: Post) -> Event {
        Event {
            kind: kind.to_owned(),
            bot_id: 0,
            actor_id: 0,
            post: Some(post.into()),
            ..event()
        }
    }

    #[test]
    fn rejects_oversized_input_before_parsing() {
        // 0xff bytes are not valid protobuf, so only the size check can
        // produce TooLarge.
        let bytes = vec![0xff; MAX_ENVELOPE_BYTES + 1];
        assert_eq!(
            decode_envelope(&bytes),
            Err(WireError::TooLarge {
                len: MAX_ENVELOPE_BYTES + 1
            })
        );
    }

    #[test]
    fn rejects_malformed_protobuf() {
        let truncated = [0x0a, 0x02, 0x08];
        assert!(matches!(
            decode_envelope(&truncated),
            Err(WireError::Malformed(_))
        ));
        let invalid_utf8 = [0x1a, 0x03, 0x0a, 0x01, 0xff];
        assert!(matches!(
            decode_envelope(&invalid_utf8),
            Err(WireError::Malformed(_))
        ));
    }

    #[test]
    fn rejects_missing_payload() {
        assert_eq!(decode_envelope(&[]), Err(WireError::MissingPayload));
        assert_eq!(
            encode_envelope(&Envelope::default()),
            Err(WireError::MissingPayload)
        );
    }

    #[test]
    fn rejects_non_canonical_encodings() {
        let cases: [&[u8]; 7] = [
            // Unknown envelope field 15 (a payload this version does not know).
            &[0x7a, 0x00],
            // Retired Delta payload 10 {session_id: 2, text: "hel"}.
            &[0x52, 0x07, 0x08, 0x02, 0x12, 0x03, 0x68, 0x65, 0x6c],
            // Unknown field 2 inside Hello.
            &[0x0a, 0x04, 0x08, 0x01, 0x10, 0x01],
            // Two payloads; the decoder would keep only the last one.
            &[0x0a, 0x02, 0x08, 0x01, 0x12, 0x00],
            // protocol_version 1 encoded as a padded two-byte varint.
            &[0x0a, 0x03, 0x08, 0x81, 0x00],
            // SendChat with text before session_id: same length as canonical.
            &[0x2a, 0x05, 0x12, 0x01, 0x61, 0x08, 0x01],
            // Decide with approve encoded as 2: same length as canonical.
            &[0x32, 0x04, 0x08, 0x01, 0x10, 0x02],
        ];
        for bytes in cases {
            assert_eq!(
                decode_envelope(bytes),
                Err(WireError::NonCanonical),
                "{bytes:02x?}"
            );
        }
    }

    #[test]
    fn rejects_zero_protocol_version() {
        assert_eq!(
            decode_envelope(&[0x0a, 0x00]),
            Err(WireError::ZeroProtocolVersion)
        );
        let hello = Envelope {
            payload: Some(Payload::Hello(Hello {
                protocol_version: 0,
            })),
        };
        assert_eq!(encode_envelope(&hello), Err(WireError::ZeroProtocolVersion));
    }

    #[test]
    fn rejects_empty_chat_text() {
        assert_eq!(
            decode_envelope(&[0x1a, 0x00]),
            Err(WireError::EmptyChatText)
        );
    }

    #[test]
    fn bounds_chat_text_in_utf8_bytes() {
        let at_limit = chat("a".repeat(MAX_CHAT_TEXT_BYTES));
        let bytes = encode_envelope(&at_limit).expect("text at the limit encodes");
        assert!(bytes.len() <= MAX_ENVELOPE_BYTES);
        assert_eq!(decode_envelope(&bytes), Ok(at_limit));

        // 5462 three-byte characters: under the limit in characters, over it
        // in bytes.
        let multibyte = chat("\u{2615}".repeat(MAX_CHAT_TEXT_BYTES / 3 + 1));
        let len = 3 * (MAX_CHAT_TEXT_BYTES / 3 + 1);
        assert_eq!(
            encode_envelope(&multibyte),
            Err(WireError::ChatTextTooLong { len })
        );
        assert_eq!(
            decode_envelope(&multibyte.encode_to_vec()),
            Err(WireError::ChatTextTooLong { len })
        );
    }

    #[test]
    fn enforces_field_rules_of_socket_payloads() {
        let invalid = |field| Err(WireError::InvalidField(field));
        let key = |key: &str| {
            envelope(Payload::Authenticate(Authenticate {
                key: key.to_owned(),
                cursor: 0,
            }))
        };
        let kind = |kind: &str| {
            envelope(Payload::Event(Event {
                kind: kind.to_owned(),
                ..event()
            }))
        };
        let cases = [
            (key("0123456789abcdef"), Ok(())),
            (key(&"f".repeat(MAX_KEY_BYTES)), Ok(())),
            (key(""), invalid("key")),
            (key(&"f".repeat(MAX_KEY_BYTES + 1)), invalid("key")),
            (key("ABCDEF"), invalid("key")),
            (key("00 ff"), invalid("key")),
            (
                envelope(Payload::Authenticate(Authenticate {
                    key: "00".to_owned(),
                    cursor: -1,
                })),
                invalid("cursor"),
            ),
            (
                envelope(Payload::SendChat(SendChat {
                    session_id: 0,
                    text: "hi".to_owned(),
                    model_override: None,
                    image_ids: Vec::new(),
                    file_ids: Vec::new(),
                    reply_to: 0,
                })),
                invalid("session_id"),
            ),
            (send_images("", Vec::new()), Err(WireError::EmptyChatText)),
            (send_images("", upload_ids(1)), Ok(())),
            (send_images("hi", upload_ids(MAX_CHAT_IMAGES)), Ok(())),
            (
                send_images("hi", upload_ids(MAX_CHAT_IMAGES + 1)),
                invalid("image_ids"),
            ),
            (
                send_images("hi", vec!["a".repeat(UPLOAD_ID_BYTES); 2]),
                invalid("image_ids"),
            ),
            (
                send_images("hi", vec!["a".repeat(UPLOAD_ID_BYTES - 1)]),
                invalid("image_ids"),
            ),
            (
                send_images("hi", vec!["a".repeat(UPLOAD_ID_BYTES + 1)]),
                invalid("image_ids"),
            ),
            (
                send_images("hi", vec!["A".repeat(UPLOAD_ID_BYTES)]),
                invalid("image_ids"),
            ),
            (send_images("hi", vec![String::new()]), invalid("image_ids")),
            (send_files("", Vec::new(), upload_ids(1)), Ok(())),
            (send_files("hi", Vec::new(), upload_ids(6)), Ok(())),
            (send_files("hi", upload_ids(4), upload_ids(2)), Ok(())),
            (
                send_files("hi", upload_ids(4), upload_ids(3)),
                invalid("file_ids"),
            ),
            (
                send_files("hi", Vec::new(), vec!["a".repeat(UPLOAD_ID_BYTES); 2]),
                invalid("file_ids"),
            ),
            (
                send_files("hi", Vec::new(), vec!["A".repeat(UPLOAD_ID_BYTES)]),
                invalid("file_ids"),
            ),
            (
                send_images(&"a".repeat(MAX_CHAT_TEXT_BYTES + 1), upload_ids(1)),
                Err(WireError::ChatTextTooLong {
                    len: MAX_CHAT_TEXT_BYTES + 1,
                }),
            ),
            (send_with("claude", ""), Ok(())),
            (send_with("claude", "sonnet"), Ok(())),
            (send_with("codex", "gpt-5.1-codex:x_y"), Ok(())),
            (send_with("codex", &"m".repeat(MAX_MODEL_BYTES)), Ok(())),
            (send_with("", "sonnet"), invalid("provider")),
            (send_with("gemini", ""), invalid("provider")),
            (send_with("Claude", "sonnet"), invalid("provider")),
            (send_with("claude", "auto "), invalid("model")),
            (send_with("claude", "-x"), invalid("model")),
            (send_with("claude", "a/b"), invalid("model")),
            (send_with("claude", "a b"), invalid("model")),
            (send_with("claude", "\u{e9}"), invalid("model")),
            (
                send_with("codex", &"m".repeat(MAX_MODEL_BYTES + 1)),
                invalid("model"),
            ),
            (send_effort("codex", ""), Ok(())),
            (send_effort("claude", ""), Ok(())),
            (send_effort("codex", "level-2_b"), Ok(())),
            (send_effort("claude", &"e".repeat(MAX_EFFORT_BYTES)), Ok(())),
            (
                send_override(ChatModel {
                    effort: Some("level".to_owned()),
                    fast: Some(true),
                    ..chat_model("codex", "model-a")
                }),
                Ok(()),
            ),
            // Whether a named model offers fast mode is the engine's call.
            (send_fast("claude", "model-b", true), Ok(())),
            (send_fast("codex", "model-a", false), Ok(())),
            (send_fast("claude", "", false), Ok(())),
            (send_fast("codex", "", true), invalid("fast")),
            (send_fast("claude", "", true), invalid("fast")),
            (send_effort("codex", "High"), invalid("effort")),
            (send_effort("codex", " low"), invalid("effort")),
            (send_effort("codex", "low "), invalid("effort")),
            (send_effort("claude", "1x"), invalid("effort")),
            (send_effort("claude", "-x"), invalid("effort")),
            (send_effort("claude", "a.b"), invalid("effort")),
            (
                send_effort("codex", &"e".repeat(MAX_EFFORT_BYTES + 1)),
                invalid("effort"),
            ),
            (send_saved_model("", Some("low"), None), Ok(())),
            (send_saved_model("", Some(""), None), Ok(())),
            (send_saved_model("", None, Some(false)), Ok(())),
            (send_saved_model("", Some("high"), Some(true)), Ok(())),
            (send_saved_model("", None, Some(true)), Ok(())),
            (send_saved_model("", None, None), invalid("use_saved_model")),
            (
                send_saved_model("sonnet", Some("low"), None),
                invalid("use_saved_model"),
            ),
            (send_account(1), Ok(())),
            (send_account(MAX_ACCOUNT_ID), Ok(())),
            (
                send_override(ChatModel {
                    effort: Some("high".to_owned()),
                    fast: Some(true),
                    account_id: Some(12),
                    ..chat_model("claude", "opus")
                }),
                Ok(()),
            ),
            (send_account(0), invalid("account_id")),
            (send_account(-1), invalid("account_id")),
            (send_account(MAX_ACCOUNT_ID + 1), invalid("account_id")),
            (send_account(i64::MAX), invalid("account_id")),
            (send_account(i64::MIN), invalid("account_id")),
            (
                send_override(ChatModel {
                    effort: Some("low".to_owned()),
                    use_saved_model: true,
                    fast: Some(false),
                    account_id: Some(12),
                    ..chat_model("claude", "")
                }),
                invalid("use_saved_model"),
            ),
            (
                send_override(ChatModel {
                    fast: Some(true),
                    account_id: Some(12),
                    ..chat_model("codex", "")
                }),
                invalid("fast"),
            ),
            (
                envelope(Payload::Decide(Decide {
                    approval_id: -1,
                    approve: true,
                })),
                invalid("approval_id"),
            ),
            (envelope(Payload::Event(event())), Ok(())),
            (kind("approval_requested"), Ok(())),
            (kind(&"a".repeat(MAX_NAME_BYTES)), Ok(())),
            (kind(""), invalid("kind")),
            (kind(&"a".repeat(MAX_NAME_BYTES + 1)), invalid("kind")),
            (kind("User"), invalid("kind")),
            (kind("_user"), invalid("kind")),
            (kind("9user"), invalid("kind")),
            (kind("user-event"), invalid("kind")),
            (
                envelope(Payload::Event(Event {
                    bot_id: 0,
                    session_id: 0,
                    text: String::new(),
                    ..event()
                })),
                Ok(()),
            ),
            (
                envelope(Payload::Event(Event {
                    cursor: 0,
                    ..event()
                })),
                invalid("cursor"),
            ),
            (
                envelope(Payload::Event(Event {
                    session_id: -1,
                    ..event()
                })),
                invalid("session_id"),
            ),
            (
                envelope(Payload::Event(Event {
                    actor_id: 0,
                    ..event()
                })),
                invalid("actor_id"),
            ),
            // Zero is an unknown time: events logged before times were kept.
            (
                envelope(Payload::Event(Event {
                    created_at_ms: 0,
                    ..event()
                })),
                Ok(()),
            ),
            (
                envelope(Payload::Event(Event {
                    created_at_ms: MAX_CREATED_AT_MS,
                    ..event()
                })),
                Ok(()),
            ),
            (
                envelope(Payload::Event(Event {
                    created_at_ms: -1,
                    ..event()
                })),
                invalid("created_at_ms"),
            ),
            (
                envelope(Payload::Event(Event {
                    created_at_ms: MAX_CREATED_AT_MS + 1,
                    ..event()
                })),
                invalid("created_at_ms"),
            ),
            (
                envelope(Payload::Event(Event {
                    created_at_ms: i64::MIN,
                    ..event()
                })),
                invalid("created_at_ms"),
            ),
            (event_images("user", 0), Ok(())),
            (event_images("user", 6), Ok(())),
            (event_images("user", 7), invalid("image_count")),
            (event_images("user", u32::MAX), invalid("image_count")),
            (event_images("import_user", 0), Ok(())),
            (event_images("import_user", 6), Ok(())),
            (event_images("import_assistant", 0), Ok(())),
            (event_images("import_assistant", 6), Ok(())),
            (event_images("import_user", 7), invalid("image_count")),
            (event_images("import_assistant", 7), invalid("image_count")),
            (event_images("import_user_part", 1), invalid("image_count")),
            (
                event_images("import_assistant_part", 1),
                invalid("image_count"),
            ),
            (event_images("assistant_images", 1), Ok(())),
            (event_images("assistant_images", 6), Ok(())),
            (event_images("assistant_images", 0), invalid("image_count")),
            (event_images("assistant_images", 7), invalid("image_count")),
            (event_images("assistant", 1), invalid("image_count")),
            (event_images("ai_tool", 1), invalid("image_count")),
            (event_images("ask_resolved", 0), Ok(())),
            (event_images("ask_resolved", 1), invalid("image_count")),
            (event_images("ask_resolved", 6), invalid("image_count")),
            (
                event_images("ask_resolved", u32::MAX),
                invalid("image_count"),
            ),
            (event_files("user", 0, 6), Ok(())),
            (event_files("user", 6, 0), Ok(())),
            (event_files("user", 2, 4), Ok(())),
            (event_files("user", 3, 4), invalid("file_count")),
            (event_files("user", 6, u32::MAX), invalid("file_count")),
            (event_files("import_user", 0, 1), invalid("file_count")),
            (event_files("assistant_images", 1, 1), invalid("file_count")),
            (event_files("assistant", 0, 1), invalid("file_count")),
            (event_call(i64::MAX), Ok(())),
            (event_call(-1), invalid("call_id")),
            (send_reply(i64::MAX), Ok(())),
            (send_reply(-1), invalid("reply_to")),
            (event_reply("user", i64::MAX), Ok(())),
            (event_reply("user", -1), invalid("reply_to")),
            (event_reply("assistant", 1), invalid("reply_to")),
            (event_reply("import_user", 1), invalid("reply_to")),
            (event_with(0, 6, vec![post_file(); 6]), Ok(())),
            (
                event_with(0, 7, vec![post_file(); 7]),
                invalid("file_count"),
            ),
            (event_with(0, 2, vec![post_file()]), invalid("files")),
            (event_with(1, 0, vec![post_file()]), invalid("files")),
            (
                event_with(
                    0,
                    1,
                    vec![PostFile {
                        size: 0,
                        ..post_file()
                    }],
                ),
                invalid("files"),
            ),
            (
                event_with(
                    0,
                    1,
                    vec![PostFile {
                        name: String::new(),
                        ..post_file()
                    }],
                ),
                invalid("files"),
            ),
            (event_post("post", post()), Ok(())),
            (event_post("post_note", post()), Ok(())),
            (entry("post_edit", of("c")), Ok(())),
            (entry("post_delete", of("c")), Ok(())),
            (entry("post_edit", Post::default()), invalid("of")),
            (entry("post_edit", of("C")), invalid("of")),
            (entry("post", of("c")), invalid("of")),
            (entry("post_react", of("c")), invalid("emoji")),
            (
                entry(
                    "post_react",
                    Post {
                        emoji: "\u{1F44D}".to_owned(),
                        on: true,
                        ..of("c")
                    },
                ),
                Ok(()),
            ),
            (
                entry(
                    "post_edit",
                    Post {
                        on: true,
                        ..of("c")
                    },
                ),
                invalid("emoji"),
            ),
            (
                entry(
                    "post",
                    Post {
                        deleted: true,
                        ..Post::default()
                    },
                ),
                Ok(()),
            ),
            (
                event_post(
                    "post",
                    Post {
                        deleted: true,
                        quote: String::new(),
                        ..post()
                    },
                ),
                invalid("deleted"),
            ),
            (
                entry(
                    "post",
                    Post {
                        edited: true,
                        ..Post::default()
                    },
                ),
                invalid("edited"),
            ),
            (entry("post", changed(1, Vec::new())), invalid("changed")),
            (
                entry("post", changed(2, vec![reaction('a'), reaction('b')])),
                Ok(()),
            ),
            (
                entry("post", changed(2, vec![reaction('a'), reaction('a')])),
                invalid("reactions"),
            ),
            (
                entry("post", changed(0, vec![reaction('a')])),
                invalid("reactions"),
            ),
            (
                event_post(
                    "post",
                    Post {
                        author_bot: 0,
                        to: String::new(),
                        to_bot: 0,
                        answers: String::new(),
                        quote: String::new(),
                        batch: String::new(),
                        ..post()
                    },
                ),
                Ok(()),
            ),
            // A friend's words never look like the account's own.
            (event_post("user", post()), invalid("post")),
            (kind("post"), invalid("post")),
            (
                envelope(Payload::Event(Event {
                    actor_id: 1,
                    ..posted("post", post())
                })),
                invalid("actor_id"),
            ),
            (
                envelope(Payload::Event(Event {
                    bot_id: 1,
                    ..posted("post", post())
                })),
                invalid("bot_id"),
            ),
            (
                envelope(Payload::Event(Event {
                    session_id: 0,
                    ..posted("post", post())
                })),
                invalid("session_id"),
            ),
            (
                event_post(
                    "post",
                    Post {
                        room_seq: 0,
                        ..post()
                    },
                ),
                invalid("room_seq"),
            ),
            (
                event_post(
                    "post",
                    Post {
                        author: String::new(),
                        ..post()
                    },
                ),
                invalid("author"),
            ),
            (
                event_post(
                    "post",
                    Post {
                        author_bot: -2,
                        ..post()
                    },
                ),
                invalid("author_bot"),
            ),
            (
                event_post(
                    "post",
                    Post {
                        id: "AB".repeat(16),
                        ..post()
                    },
                ),
                invalid("id"),
            ),
            (
                event_post(
                    "post",
                    Post {
                        step: String::new(),
                        ..post()
                    },
                ),
                invalid("step"),
            ),
            (
                event_post(
                    "post",
                    Post {
                        to: String::new(),
                        ..post()
                    },
                ),
                invalid("to_bot"),
            ),
            (
                event_post(
                    "post",
                    Post {
                        quote: "ab".to_owned(),
                        ..post()
                    },
                ),
                invalid("quote"),
            ),
            (
                envelope(Payload::Error(Error {
                    code: "unauthorized".to_owned(),
                })),
                Ok(()),
            ),
            (
                envelope(Payload::Error(Error {
                    code: "no such thing".to_owned(),
                })),
                invalid("code"),
            ),
            (
                envelope(Payload::Ready(Ready {
                    device_id: 1,
                    cursor: 0,
                    chat_account_override: true,
                    chat_images: true,
                    chat_files: true,
                    chat_replies: true,
                    chat_branches: true,
                    rooms: true,
                })),
                Ok(()),
            ),
            (
                envelope(Payload::Ready(Ready {
                    device_id: 1,
                    cursor: 0,
                    chat_account_override: false,
                    chat_images: false,
                    chat_files: false,
                    chat_replies: false,
                    chat_branches: false,
                    rooms: false,
                })),
                Ok(()),
            ),
            (
                envelope(Payload::Ready(Ready {
                    device_id: 0,
                    cursor: 0,
                    chat_account_override: true,
                    chat_images: true,
                    chat_files: true,
                    chat_replies: true,
                    chat_branches: true,
                    rooms: true,
                })),
                invalid("device_id"),
            ),
            (
                envelope(Payload::Ready(Ready {
                    device_id: 1,
                    cursor: -1,
                    chat_account_override: true,
                    chat_images: true,
                    chat_files: true,
                    chat_replies: true,
                    chat_branches: true,
                    rooms: true,
                })),
                invalid("cursor"),
            ),
        ];
        for (message, expected) in cases {
            assert_eq!(validate(&message), expected, "{message:?}");
            assert_eq!(
                decode_envelope(&message.encode_to_vec()),
                expected.map(|()| message.clone()),
                "{message:?}"
            );
        }
    }

    #[test]
    fn largest_valid_event_fits_the_envelope_limit() {
        let maximum_event = Event {
            cursor: i64::MAX,
            session_id: i64::MAX,
            text: "a".repeat(MAX_CHAT_TEXT_BYTES),
            approval_id: i64::MAX,
            created_at_ms: MAX_CREATED_AT_MS,
            call_id: i64::MAX,
            file_count: MAX_CHAT_ATTACHMENTS as u32,
            ..posted(
                POST,
                Post {
                    room_seq: i64::MAX - 1,
                    files: vec![post_file(); MAX_CHAT_ATTACHMENTS],
                    edited: true,
                    changed: i64::MAX,
                    reactions: max_reactions(),
                    ..post()
                },
            )
        };
        let largest = envelope(Payload::Event(maximum_event.clone()));
        let encoded = encode_envelope(&largest).expect("maximum room event");
        assert!(encoded.len() < MAX_ENVELOPE_BYTES);
        assert_eq!(decode_envelope(&encoded), Ok(largest));
        let rpc = v1::RpcFrame {
            id: u32::MAX,
            payload: Some(v1::rpc_frame::Payload::Event(maximum_event)),
            ..v1::RpcFrame::default()
        };
        let encoded = encode_rpc(&rpc).expect("maximum event in RPC frame");
        assert!(encoded.len() < MAX_RPC_BYTES);
        assert_eq!(decode_rpc(&encoded), Ok(rpc));

        let with_text = |text: String| envelope(Payload::Event(Event { text, ..event() }));
        let at_limit = with_text("a".repeat(MAX_CHAT_TEXT_BYTES));
        let bytes = encode_envelope(&at_limit).expect("event text at the limit encodes");
        assert_eq!(decode_envelope(&bytes), Ok(at_limit));
        assert_eq!(
            encode_envelope(&with_text("a".repeat(MAX_CHAT_TEXT_BYTES + 1))),
            Err(WireError::ChatTextTooLong {
                len: MAX_CHAT_TEXT_BYTES + 1
            })
        );
    }

    #[test]
    fn room_reaction_limits_bound_distinct_emoji_total_pairs_and_each_actor() {
        let accept = |reactions| entry("post", changed(2, reactions));
        let max = max_reactions();
        assert_eq!(validate(&accept(max.clone())), Ok(()));
        let mut too_many_pairs = max.clone();
        too_many_pairs[0]
            .by
            .push(format!("{:032x}:{}", 9999, i64::MAX));
        let mut too_many_emoji = max;
        too_many_emoji.push(reaction('z'));
        let mut too_many_for_actor: Vec<_> = (0..9)
            .map(|n| v1::PostReaction {
                emoji: n.to_string(),
                by: vec!["a".repeat(32)],
            })
            .collect();
        assert_eq!(
            validate(&accept(too_many_for_actor.clone())),
            Err(WireError::InvalidField("reactions"))
        );
        too_many_for_actor.pop();
        assert_eq!(validate(&accept(too_many_for_actor)), Ok(()));
        for invalid in [too_many_pairs, too_many_emoji] {
            assert_eq!(
                validate(&accept(invalid)),
                Err(WireError::InvalidField("reactions"))
            );
        }
        for invalid in [
            v1::PostReaction {
                emoji: "👍".to_owned(),
                by: vec!["a".repeat(32); 2],
            },
            v1::PostReaction {
                emoji: "a".repeat(65),
                by: vec!["a".repeat(32)],
            },
            v1::PostReaction {
                emoji: "👍".to_owned(),
                by: Vec::new(),
            },
        ] {
            assert_eq!(
                validate(&accept(vec![invalid])),
                Err(WireError::InvalidField("reactions"))
            );
        }
    }

    #[test]
    fn room_reaction_actors_keep_owner_and_bot_identity_distinct() {
        for suffix in ["", ":1", ":9223372036854775807"] {
            let message = entry(
                "post",
                changed(
                    2,
                    vec![v1::PostReaction {
                        emoji: "👍🏽".to_owned(),
                        by: vec![format!("{}{suffix}", "a".repeat(32))],
                    }],
                ),
            );
            let bytes = encode_envelope(&message).expect("valid actor");
            assert_eq!(decode_envelope(&bytes), Ok(message));
        }
        for actor in [
            "user".to_owned(),
            "A".repeat(32),
            format!("{}:0", "a".repeat(32)),
            format!("{}:01", "a".repeat(32)),
            format!("{}:-1", "a".repeat(32)),
            format!("{}:9223372036854775808", "a".repeat(32)),
            format!("{}:1:2", "a".repeat(32)),
        ] {
            assert_eq!(
                validate(&entry(
                    "post",
                    changed(
                        2,
                        vec![v1::PostReaction {
                            emoji: "👍".to_owned(),
                            by: vec![actor],
                        }]
                    )
                )),
                Err(WireError::InvalidField("reactions"))
            );
        }
    }

    #[test]
    fn private_reaction_projection_round_trips_empty_and_full_actor_limits() {
        let full: Vec<_> = (0..16)
            .map(|n| v1::PostReaction {
                emoji: format!("{n:064x}"),
                by: vec![if n < 8 { "user" } else { "bot" }.to_owned()],
            })
            .collect();
        for reactions in [Vec::new(), full.clone()] {
            let message = private_reactions(reactions);
            let bytes = encode_envelope(&message).expect("private projection");
            assert_eq!(decode_envelope(&bytes), Ok(message));
        }
        let maximum_event = Event {
            cursor: i64::MAX - 1,
            kind: "assistant_images".to_owned(),
            bot_id: i64::MAX,
            session_id: i64::MAX,
            actor_id: i64::MAX,
            text: "a".repeat(MAX_CHAT_TEXT_BYTES),
            approval_id: i64::MAX,
            created_at_ms: MAX_CREATED_AT_MS,
            call_id: i64::MAX,
            image_count: MAX_CHAT_IMAGES as u32,
            chat_reactions: Some(v1::ChatReactions {
                changed: i64::MAX,
                reactions: full.clone(),
            }),
            ..Event::default()
        };
        let rpc = v1::RpcFrame {
            id: u32::MAX,
            payload: Some(v1::rpc_frame::Payload::Event(maximum_event)),
            ..v1::RpcFrame::default()
        };
        let bytes = encode_rpc(&rpc).expect("maximum private projection");
        assert!(bytes.len() < MAX_RPC_BYTES);
        assert_eq!(decode_rpc(&bytes), Ok(rpc));
        let mut ninth = full;
        ninth[8].by = vec!["user".to_owned()];
        for invalid in [
            ninth,
            vec![v1::PostReaction {
                emoji: "👍".to_owned(),
                by: vec!["user".to_owned(); 2],
            }],
            vec![v1::PostReaction {
                emoji: "👍".to_owned(),
                by: vec!["a".repeat(32)],
            }],
            vec![v1::PostReaction {
                emoji: "👍".to_owned(),
                by: vec!["bot:1".to_owned()],
            }],
            vec![v1::PostReaction {
                emoji: "👍".to_owned(),
                by: Vec::new(),
            }],
            vec![v1::PostReaction {
                emoji: "a".repeat(65),
                by: vec!["user".to_owned()],
            }],
            vec![
                v1::PostReaction {
                    emoji: "👍".to_owned(),
                    by: vec!["user".to_owned()]
                };
                2
            ],
        ] {
            assert_eq!(
                validate(&private_reactions(invalid)),
                Err(WireError::InvalidField("chat_reactions"))
            );
        }
    }

    #[test]
    fn private_reactions_require_a_newer_cursor_and_a_private_message_target() {
        let with = |event: Event| envelope(Payload::Event(event));
        for changed in [i64::MIN, 0, 1] {
            assert_eq!(
                validate(&with(Event {
                    chat_reactions: Some(v1::ChatReactions {
                        changed,
                        reactions: Vec::new(),
                    }),
                    ..event()
                })),
                Err(WireError::InvalidField("chat_reactions"))
            );
        }
        for kind in [
            "user",
            "assistant_images",
            "import_user",
            "import_assistant",
            "ai_started",
            "ai_boundary",
            "ai_delta",
            "ai_steered",
            "ai_fallback",
            "assistant_part",
            "assistant",
            "ai_cancelled",
            "ai_failed",
        ] {
            let target = Event {
                kind: kind.to_owned(),
                image_count: u32::from(kind == "assistant_images"),
                chat_reactions: Some(v1::ChatReactions {
                    changed: 2,
                    reactions: Vec::new(),
                }),
                ..event()
            };
            let message = with(target);
            let bytes = encode_envelope(&message).expect("eligible target");
            assert_eq!(decode_envelope(&bytes), Ok(message));
        }
        for kind in [
            "chat_react",
            "ai_tool",
            "result",
            "post",
            "settings_changed",
        ] {
            let mut target = if kind == "post" {
                posted(kind, post())
            } else {
                event()
            };
            target.kind = kind.to_owned();
            target.chat_reactions = Some(v1::ChatReactions {
                changed: 2,
                reactions: Vec::new(),
            });
            assert_eq!(
                validate(&with(target)),
                Err(WireError::InvalidField("chat_reactions"))
            );
        }
        for target in [
            Event {
                session_id: 0,
                ..event()
            },
            Event {
                bot_id: 0,
                ..event()
            },
        ] {
            assert_eq!(
                validate(&with(Event {
                    chat_reactions: Some(v1::ChatReactions {
                        changed: 2,
                        reactions: Vec::new()
                    }),
                    ..target
                })),
                Err(WireError::InvalidField("chat_reactions"))
            );
        }
    }

    #[test]
    fn largest_valid_send_chat_fits_the_envelope_limit() {
        let largest = envelope(Payload::SendChat(SendChat {
            session_id: i64::MAX,
            text: "\u{2615}".repeat(MAX_CHAT_TEXT_BYTES / 3),
            model_override: Some(ChatModel {
                effort: Some("e".repeat(MAX_EFFORT_BYTES)),
                fast: Some(true),
                account_id: Some(MAX_ACCOUNT_ID),
                ..chat_model("claude", &"m".repeat(MAX_MODEL_BYTES))
            }),
            image_ids: upload_ids(MAX_CHAT_ATTACHMENTS),
            file_ids: Vec::new(),
            reply_to: i64::MAX,
        }));
        let bytes = encode_envelope(&largest).expect("largest send chat encodes");
        assert!(bytes.len() < MAX_ENVELOPE_BYTES);
        assert_eq!(decode_envelope(&bytes), Ok(largest));
    }

    #[test]
    fn keeps_empty_override_fields_apart_from_absent_ones() {
        let none = send_images("hi", Vec::new());
        let pairs = [
            (send_with("codex", ""), none),
            (send_effort("codex", ""), send_with("codex", "")),
            (
                send_override(ChatModel {
                    fast: Some(false),
                    ..chat_model("codex", "")
                }),
                send_with("codex", ""),
            ),
            (send_account(1), send_with("codex", "")),
        ];
        for (present, absent) in pairs {
            let bytes = encode_envelope(&present).expect("present field encodes");
            assert_ne!(
                bytes,
                encode_envelope(&absent).expect("absent field encodes"),
                "{present:?}"
            );
            assert_eq!(decode_envelope(&bytes), Ok(present));
        }
    }

    #[test]
    fn is_effort_accepts_only_level_shaped_names() {
        for effort in [
            "a",
            "low",
            "x2",
            "deep_think",
            "level-9",
            &*"z".repeat(MAX_EFFORT_BYTES),
        ] {
            assert!(is_effort(effort), "{effort:?}");
        }
        for effort in [
            "",
            "High",
            "2x",
            "_low",
            "-low",
            "low ",
            " low",
            "a.b",
            "a/b",
            "a:b",
            "\u{e9}",
            &*"z".repeat(MAX_EFFORT_BYTES + 1),
        ] {
            assert!(!is_effort(effort), "{effort:?}");
        }
    }

    #[test]
    fn accepts_ping_with_default_nonce() {
        let ping = Envelope {
            payload: Some(Payload::Ping(Ping::default())),
        };
        let bytes = encode_envelope(&ping).expect("ping encodes");
        assert_eq!(bytes, [0x12, 0x00]);
        assert_eq!(decode_envelope(&bytes), Ok(ping));
    }
}
