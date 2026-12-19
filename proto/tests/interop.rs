//! Byte-level interop test against the vectors shared with the TypeScript
//! client (web/src/wire.test.ts).

use croffle_proto::v1::envelope::Payload;
use croffle_proto::v1::{
    Authenticate, ChatMessage, Decide, Envelope, Error, Event, Hello, Ping, Ready, SendChat,
};
use croffle_proto::{WireError, decode_envelope, encode_envelope};

const VECTORS: &str = include_str!("../testdata/envelope-vectors.txt");

struct Vector<'a> {
    kind: &'a str,
    name: &'a str,
    bytes: Vec<u8>,
}

fn vectors() -> Vec<Vector<'static>> {
    VECTORS
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(|line| {
            let mut fields = line.split(' ');
            let (Some(kind), Some(name), Some(hex), None) =
                (fields.next(), fields.next(), fields.next(), fields.next())
            else {
                panic!("vector line must have three fields: {line:?}");
            };
            Vector {
                kind,
                name,
                bytes: decode_hex(hex),
            }
        })
        .collect()
}

fn decode_hex(hex: &str) -> Vec<u8> {
    assert!(hex.len().is_multiple_of(2), "odd hex length: {hex:?}");
    (0..hex.len())
        .step_by(2)
        .map(|i| {
            hex.get(i..i + 2)
                .and_then(|pair| u8::from_str_radix(pair, 16).ok())
                .unwrap_or_else(|| panic!("invalid hex: {hex:?}"))
        })
        .collect()
}

/// An event of the streamed AI turn in bot 1, session 2, caused by device 9.
fn turn_event(cursor: i64, kind: &str, text: &str) -> Payload {
    Payload::Event(Event {
        cursor,
        kind: kind.to_owned(),
        bot_id: 1,
        session_id: 2,
        text: text.to_owned(),
        approval_id: 0,
        actor_id: 9,
    })
}

fn expected(name: &str) -> Envelope {
    let payload = match name {
        "hello" => Payload::Hello(Hello {
            protocol_version: 1,
        }),
        "ping-default" => Payload::Ping(Ping { nonce: 0 }),
        "ping" => Payload::Ping(Ping { nonce: 300 }),
        "ping-max-nonce" => Payload::Ping(Ping { nonce: u64::MAX }),
        "chat-message" => Payload::ChatMessage(ChatMessage {
            text: "hello, croffle".to_owned(),
        }),
        "chat-message-utf8" => Payload::ChatMessage(ChatMessage {
            text: "croffle \u{2615}".to_owned(),
        }),
        "authenticate" => Payload::Authenticate(Authenticate {
            key: "00ff".to_owned(),
            cursor: 42,
        }),
        "authenticate-from-start" => Payload::Authenticate(Authenticate {
            key: "abc123".to_owned(),
            cursor: 0,
        }),
        "send-chat" => Payload::SendChat(SendChat {
            session_id: 7,
            text: "hi \u{2615}".to_owned(),
        }),
        "decide-approve" => Payload::Decide(Decide {
            approval_id: 3,
            approve: true,
        }),
        "decide-deny" => Payload::Decide(Decide {
            approval_id: 3,
            approve: false,
        }),
        "event" => Payload::Event(Event {
            cursor: 300,
            kind: "assistant".to_owned(),
            bot_id: 1,
            session_id: 2,
            text: "hello".to_owned(),
            approval_id: 0,
            actor_id: 9,
        }),
        "event-max-ids" => Payload::Event(Event {
            cursor: i64::MAX,
            kind: "approval_requested".to_owned(),
            bot_id: i64::MAX,
            session_id: i64::MAX,
            text: "/run ls".to_owned(),
            approval_id: i64::MAX,
            actor_id: i64::MAX,
        }),
        "event-ai-started" => turn_event(301, "ai_started", ""),
        "event-ai-delta" => turn_event(302, "ai_delta", "hel"),
        "event-assistant-part" => turn_event(303, "assistant_part", "hel"),
        "event-ai-cancelled" => turn_event(304, "ai_cancelled", ""),
        "event-ai-failed" => turn_event(305, "ai_failed", "unavailable"),
        "event-ai-fallback" => turn_event(306, "ai_fallback", "codex:12"),
        "event-settings-changed" => Payload::Event(Event {
            cursor: 307,
            kind: "settings_changed".to_owned(),
            bot_id: 1,
            session_id: 0,
            text: "bot.1.ai".to_owned(),
            approval_id: 0,
            actor_id: 9,
        }),
        "error" => Payload::Error(Error {
            code: "unauthorized".to_owned(),
        }),
        "ready" => Payload::Ready(Ready {
            device_id: 5,
            cursor: 300,
        }),
        "ready-empty-log" => Payload::Ready(Ready {
            device_id: 5,
            cursor: 0,
        }),
        other => panic!("no expected message for vector {other:?}"),
    };
    Envelope {
        payload: Some(payload),
    }
}

#[test]
fn valid_vectors_round_trip_byte_for_byte() {
    let valid: Vec<_> = vectors()
        .into_iter()
        .filter(|v| v.kind == "valid")
        .collect();
    assert_eq!(valid.len(), 23, "every expected message has a vector");
    for vector in valid {
        let message = expected(vector.name);
        assert_eq!(
            encode_envelope(&message).as_deref(),
            Ok(vector.bytes.as_slice()),
            "encode {}",
            vector.name
        );
        assert_eq!(
            decode_envelope(&vector.bytes),
            Ok(message),
            "decode {}",
            vector.name
        );
    }
}

#[test]
fn malformed_vectors_are_rejected() {
    let malformed: Vec<_> = vectors()
        .into_iter()
        .filter(|v| v.kind == "malformed")
        .collect();
    assert_eq!(malformed.len(), 2);
    for vector in malformed {
        assert!(
            matches!(decode_envelope(&vector.bytes), Err(WireError::Malformed(_))),
            "{} must be rejected as malformed",
            vector.name
        );
    }
}

#[test]
fn noncanonical_vectors_are_rejected_despite_equal_length() {
    let noncanonical: Vec<_> = vectors()
        .into_iter()
        .filter(|v| v.kind == "noncanonical")
        .collect();
    assert_eq!(noncanonical.len(), 2);
    for vector in noncanonical {
        assert_eq!(
            decode_envelope(&vector.bytes),
            Err(WireError::NonCanonical),
            "{} must be rejected as non-canonical",
            vector.name
        );
    }
}

#[test]
fn retired_vectors_are_rejected() {
    let retired: Vec<_> = vectors()
        .into_iter()
        .filter(|v| v.kind == "retired")
        .collect();
    assert_eq!(retired.len(), 1);
    for vector in retired {
        assert_eq!(
            decode_envelope(&vector.bytes),
            Err(WireError::NonCanonical),
            "{} must be rejected as an unknown payload",
            vector.name
        );
    }
}

#[test]
fn vector_kinds_are_known() {
    for vector in vectors() {
        assert!(
            matches!(
                vector.kind,
                "valid" | "malformed" | "noncanonical" | "retired"
            ),
            "unknown kind {:?} for {}",
            vector.kind,
            vector.name
        );
    }
}
