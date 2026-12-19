//! croffle wire protocol: generated protobuf types and a validated codec.
//!
//! Untrusted bytes must go through [`decode_envelope`], which bounds the input
//! size before parsing and validates the decoded message before returning it.
//! Outgoing messages go through [`encode_envelope`], which applies the same
//! rules so that a peer never receives a frame it would reject.

use std::error::Error;
use std::fmt;

use prost::Message;

/// Generated types for the `croffle.v1` protobuf package.
pub mod v1 {
    include!(concat!(env!("OUT_DIR"), "/croffle.v1.rs"));
}

use v1::Envelope;
use v1::envelope::Payload;

/// Largest encoded envelope accepted by [`decode_envelope`], in bytes.
pub const MAX_ENVELOPE_BYTES: usize = 64 * 1024;

/// Largest [`v1::ChatMessage::text`] accepted, in UTF-8 bytes.
pub const MAX_CHAT_TEXT_BYTES: usize = 16 * 1024;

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
    /// The input carries bytes beyond the canonical encoding of the decoded
    /// message: unknown fields, repeated fields, or padded varints.
    NonCanonical,
    /// The envelope has no payload, or a payload this version does not know.
    MissingPayload,
    /// [`v1::Hello::protocol_version`] is zero.
    ZeroProtocolVersion,
    /// [`v1::ChatMessage::text`] is empty.
    EmptyChatText,
    /// [`v1::ChatMessage::text`] is longer than [`MAX_CHAT_TEXT_BYTES`].
    ChatTextTooLong {
        /// Length of the rejected text in UTF-8 bytes.
        len: usize,
    },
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
            Self::EmptyChatText => f.write_str("chat message text is empty"),
            Self::ChatTextTooLong { len } => write!(
                f,
                "chat message text of {len} bytes exceeds the limit of {MAX_CHAT_TEXT_BYTES} bytes"
            ),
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
    // Every non-canonical form the decoder tolerates (unknown or repeated
    // fields, padded varints, explicit defaults) is longer than the canonical
    // encoding of the decoded value.
    if envelope.encoded_len() != bytes.len() {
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
        Some(Payload::ChatMessage(message)) => match message.text.len() {
            0 => Err(WireError::EmptyChatText),
            len if len > MAX_CHAT_TEXT_BYTES => Err(WireError::ChatTextTooLong { len }),
            _ => Ok(()),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use v1::{ChatMessage, Hello, Ping};

    fn chat(text: String) -> Envelope {
        Envelope {
            payload: Some(Payload::ChatMessage(ChatMessage { text })),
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
        let cases: [&[u8]; 4] = [
            // Unknown envelope field 4 (a payload this version does not know).
            &[0x22, 0x00],
            // Unknown field 2 inside Hello.
            &[0x0a, 0x04, 0x08, 0x01, 0x10, 0x01],
            // Two payloads; the decoder would keep only the last one.
            &[0x0a, 0x02, 0x08, 0x01, 0x12, 0x00],
            // protocol_version 1 encoded as a padded two-byte varint.
            &[0x0a, 0x03, 0x08, 0x81, 0x00],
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
    fn accepts_ping_with_default_nonce() {
        let ping = Envelope {
            payload: Some(Payload::Ping(Ping::default())),
        };
        let bytes = encode_envelope(&ping).expect("ping encodes");
        assert_eq!(bytes, [0x12, 0x00]);
        assert_eq!(decode_envelope(&bytes), Ok(ping));
    }
}
