//! Byte-level interop test against the vectors shared with the TypeScript
//! client (web/src/wire.test.ts).

use croffle_proto::v1::envelope::Payload;
use croffle_proto::v1::{ChatMessage, Envelope, Hello, Ping};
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
    assert_eq!(valid.len(), 6, "every expected message has a vector");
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
fn vector_kinds_are_known() {
    for vector in vectors() {
        assert!(
            matches!(vector.kind, "valid" | "malformed"),
            "unknown kind {:?} for {}",
            vector.kind,
            vector.name
        );
    }
}
