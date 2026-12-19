//! croffle wire protocol: generated protobuf types and a validated codec.
//!
//! Untrusted bytes must go through [`decode_envelope`], which bounds the input
//! size before parsing, accepts only the canonical encoding, and validates the
//! decoded message before returning it.
//! Outgoing messages go through [`encode_envelope`], which applies the same
//! rules so that a peer never receives a frame it would reject.

use std::error::Error;
use std::fmt;

use prost::Message;

/// Generated types for the `croffle.v1` protobuf package.
pub mod v1 {
    include!(concat!(env!("OUT_DIR"), "/croffle.v1.rs"));

    /// Shows only the lengths of `text` and `data`, which carry node keys,
    /// JSON-RPC payloads, and screen bytes that must not reach logs.
    impl std::fmt::Debug for NodeFrame {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.debug_struct("NodeFrame")
                .field("kind", &self.kind)
                .field("id", &self.id)
                .field("text_len", &self.text.len())
                .field("data_len", &self.data.len())
                .field("scopes", &self.scopes)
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

/// Reason an envelope was rejected.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum WireError {
    /// The input is larger than [`MAX_ENVELOPE_BYTES`]; it was not parsed.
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
    /// A text field that must not be empty is empty.
    EmptyChatText,
    /// A text field is longer than [`MAX_CHAT_TEXT_BYTES`].
    ChatTextTooLong {
        /// Length of the rejected text in UTF-8 bytes.
        len: usize,
    },
    /// The named schema field breaks its rule: a non-positive required ID, a
    /// negative optional ID or cursor, or a malformed key, kind, or code.
    InvalidField(&'static str),
}

impl fmt::Display for WireError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLarge { len } => write!(
                f,
                "envelope of {len} bytes exceeds the limit of {MAX_ENVELOPE_BYTES} bytes"
            ),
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
        Some(Payload::Authenticate(auth)) => {
            check(is_key(&auth.key), "key")?;
            check(auth.cursor >= 0, "cursor")
        }
        Some(Payload::SendChat(send)) => {
            check(send.session_id > 0, "session_id")?;
            required_text(&send.text)
        }
        Some(Payload::Decide(decide)) => check(decide.approval_id > 0, "approval_id"),
        Some(Payload::Event(event)) => {
            check(event.cursor > 0, "cursor")?;
            check(is_name(&event.kind), "kind")?;
            check(event.bot_id >= 0, "bot_id")?;
            check(event.session_id >= 0, "session_id")?;
            check(event.approval_id >= 0, "approval_id")?;
            check(event.actor_id > 0, "actor_id")?;
            bounded_text(&event.text)
        }
        Some(Payload::Error(error)) => check(is_name(&error.code), "code"),
        Some(Payload::Ready(ready)) => {
            check(ready.device_id > 0, "device_id")?;
            check(ready.cursor >= 0, "cursor")
        }
        Some(Payload::Delta(delta)) => {
            check(delta.session_id > 0, "session_id")?;
            required_text(&delta.text)
        }
    }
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

/// 1 to [`MAX_KEY_BYTES`] lowercase hexadecimal characters.
fn is_key(key: &str) -> bool {
    (1..=MAX_KEY_BYTES).contains(&key.len())
        && key.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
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
        Authenticate, ChatMessage, Decide, Delta, Error, Event, Hello, Ping, Ready, SendChat,
    };

    fn chat(text: String) -> Envelope {
        envelope(Payload::ChatMessage(ChatMessage { text }))
    }

    fn envelope(payload: Payload) -> Envelope {
        Envelope {
            payload: Some(payload),
        }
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
        let cases: [&[u8]; 6] = [
            // Unknown envelope field 15 (a payload this version does not know).
            &[0x7a, 0x00],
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
                })),
                invalid("session_id"),
            ),
            (
                envelope(Payload::SendChat(SendChat {
                    session_id: 1,
                    text: String::new(),
                })),
                Err(WireError::EmptyChatText),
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
                })),
                Ok(()),
            ),
            (
                envelope(Payload::Ready(Ready {
                    device_id: 0,
                    cursor: 0,
                })),
                invalid("device_id"),
            ),
            (
                envelope(Payload::Ready(Ready {
                    device_id: 1,
                    cursor: -1,
                })),
                invalid("cursor"),
            ),
            (
                envelope(Payload::Delta(Delta {
                    session_id: 1,
                    text: String::new(),
                })),
                Err(WireError::EmptyChatText),
            ),
            (
                envelope(Payload::Delta(Delta {
                    session_id: -1,
                    text: "a".to_owned(),
                })),
                invalid("session_id"),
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
        let largest = envelope(Payload::Event(Event {
            cursor: -1,
            kind: "a".repeat(MAX_NAME_BYTES),
            bot_id: -1,
            session_id: -1,
            text: "a".repeat(MAX_CHAT_TEXT_BYTES),
            approval_id: -1,
            actor_id: -1,
        }));
        // Negative IDs are invalid but encode to the longest varints, so this
        // bounds the size of every valid event.
        assert!(largest.encoded_len() < MAX_ENVELOPE_BYTES);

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
    fn accepts_ping_with_default_nonce() {
        let ping = Envelope {
            payload: Some(Payload::Ping(Ping::default())),
        };
        let bytes = encode_envelope(&ping).expect("ping encodes");
        assert_eq!(bytes, [0x12, 0x00]);
        assert_eq!(decode_envelope(&bytes), Ok(ping));
    }
}
