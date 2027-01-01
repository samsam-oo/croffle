//! Shared RPC byte fixtures and adversarial codec boundaries.

use croffle_proto::v1::rpc_frame::Payload;
use croffle_proto::{MAX_CHAT_TEXT_BYTES, MAX_RPC_BYTES, RPC_CHUNK_BYTES, WireError, v1};
use croffle_proto::{decode_rpc, encode_rpc};
use prost::Message;

const VECTORS: &str = include_str!("../testdata/rpc-vectors.txt");

fn vectors() -> impl Iterator<Item = (&'static str, &'static str, Vec<u8>)> {
    VECTORS.lines().filter_map(|line| {
        if line.is_empty() || line.starts_with('#') {
            return None;
        }
        let mut columns = line.split_whitespace();
        let kind = columns.next().expect("kind");
        let name = columns.next().expect("name");
        let hex = columns.next().expect("hex");
        assert!(columns.next().is_none(), "extra columns in {name}");
        let (pairs, remainder) = hex.as_bytes().as_chunks::<2>();
        assert!(remainder.is_empty(), "odd hex in {name}");
        let bytes = pairs
            .iter()
            .map(|pair| {
                let pair = std::str::from_utf8(pair).expect("ASCII hex");
                u8::from_str_radix(pair, 16).expect("hex byte")
            })
            .collect();
        Some((kind, name, bytes))
    })
}

fn frame(id: u32, timeout_ms: u32, payload: Payload) -> v1::RpcFrame {
    v1::RpcFrame {
        id,
        timeout_ms,
        payload: Some(payload),
    }
}

fn event(cursor: i64, text: &str) -> v1::Event {
    v1::Event {
        cursor,
        kind: "user".to_owned(),
        bot_id: 1,
        session_id: 2,
        text: text.to_owned(),
        actor_id: 9,
        ..Default::default()
    }
}

fn expected(name: &str) -> v1::RpcFrame {
    match name {
        "authenticate" => frame(
            0,
            0,
            Payload::Authenticate(v1::Authenticate {
                key: "00ff".to_owned(),
                cursor: 0,
            }),
        ),
        "ready" => frame(0, 0, Payload::Ready(v1::RpcReady { device_id: 5 })),
        "ping-default" => frame(0, 0, Payload::Ping(v1::Ping { nonce: 0 })),
        "ping-max-nonce" => frame(0, 0, Payload::Ping(v1::Ping { nonce: u64::MAX })),
        "cancel" => frame(7, 0, Payload::Cancel(v1::RpcCancel {})),
        "terminal-error" => frame(
            0,
            0,
            Payload::Error(v1::Error {
                code: "unauthorized".to_owned(),
            }),
        ),
        "call-error" => frame(
            7,
            0,
            Payload::Error(v1::Error {
                code: "timeout".to_owned(),
            }),
        ),
        "subscribe" => frame(
            1,
            180_000,
            Payload::Subscribe(v1::RpcSubscribe {
                after: 300,
                ..Default::default()
            }),
        ),
        "subscribe-from-start" => frame(1, 5000, Payload::Subscribe(v1::RpcSubscribe::default())),
        "event" => frame(1, 0, Payload::Event(event(301, "hi ☕"))),
        "event-max-cursor" => frame(
            1,
            0,
            Payload::Event(v1::Event {
                cursor: i64::MAX,
                kind: "user".to_owned(),
                actor_id: 9,
                ..Default::default()
            }),
        ),
        "subscribed" => frame(
            1,
            0,
            Payload::Subscribed(v1::RpcSubscribed {
                through: 302,
                ..Default::default()
            }),
        ),
        "mark-read-chat" => frame(
            2,
            5000,
            Payload::MarkRead(v1::RpcMarkRead {
                chat: 7,
                cursor: 300,
                ..Default::default()
            }),
        ),
        "mark-read-room" => frame(
            3,
            5000,
            Payload::MarkRead(v1::RpcMarkRead {
                room: "room-example".to_owned(),
                count: 3,
                ..Default::default()
            }),
        ),
        "ok" => frame(2, 0, Payload::Ok(v1::RpcOk {})),
        "upload" => frame(
            4,
            5000,
            Payload::Upload(v1::RpcUpload {
                token: (0_u8..16).collect(),
                name: "notes.txt".to_owned(),
                kind: "text/plain".to_owned(),
                size: 4,
                text_size: 3,
                truncated: true,
            }),
        ),
        "chunk" => frame(
            4,
            0,
            Payload::Chunk(v1::RpcChunk {
                offset: 49_152,
                data: vec![0, 255, 1, 128],
            }),
        ),
        "credit-zero" => frame(4, 0, Payload::Credit(v1::RpcCredit { offset: 0 })),
        "credit-next" => frame(4, 0, Payload::Credit(v1::RpcCredit { offset: 49_152 })),
        "uploaded" => frame(
            4,
            0,
            Payload::Uploaded(v1::RpcUploaded {
                id: "0123456789abcdef0123456789abcdef".to_owned(),
            }),
        ),
        "list-files" => frame(
            5,
            5000,
            Payload::ListFiles(v1::RpcListFiles { cursor: 300 }),
        ),
        "files" => frame(
            5,
            0,
            Payload::Files(v1::RpcFiles {
                files: vec![
                    v1::RpcFile {
                        name: "notes.txt".to_owned(),
                        kind: "text/plain".to_owned(),
                        size: 4,
                        truncated: true,
                    },
                    v1::RpcFile {
                        name: "empty.bin".to_owned(),
                        kind: "application/octet-stream".to_owned(),
                        size: 0,
                        truncated: false,
                    },
                ],
            }),
        ),
        "download" => frame(
            6,
            5000,
            Payload::Download(v1::RpcDownload {
                cursor: 300,
                index: 1,
                offset: 49_152,
            }),
        ),
        "data" => frame(
            6,
            0,
            Payload::Data(v1::RpcData {
                offset: 49_152,
                size: 49_156,
                data: vec![0, 255, 1, 128],
            }),
        ),
        "max-id-offset" => frame(
            u32::MAX,
            180_000,
            Payload::Download(v1::RpcDownload {
                cursor: i64::MAX,
                index: u32::MAX,
                offset: u32::MAX,
            }),
        ),
        "subscribe-recent" => frame(
            1,
            5000,
            Payload::Subscribe(v1::RpcSubscribe {
                recent: true,
                ..Default::default()
            }),
        ),
        "subscribe-rooms" => frame(
            1,
            5000,
            Payload::Subscribe(v1::RpcSubscribe {
                recent: true,
                rooms: true,
                ..Default::default()
            }),
        ),
        "subscribed-snapshot" => frame(
            1,
            0,
            Payload::Subscribed(v1::RpcSubscribed {
                through: 302,
                ready: Some(v1::Ready {
                    device_id: 5,
                    cursor: 302,
                    chat_images: true,
                    ..Default::default()
                }),
            }),
        ),
        "invoke" => frame(
            7,
            5000,
            Payload::Invoke(v1::RpcInvoke {
                method: v1::RpcMethod::BotsList.into(),
                ..Default::default()
            }),
        ),
        "invoke-body" => frame(
            7,
            5000,
            Payload::Invoke(v1::RpcInvoke {
                method: v1::RpcMethod::BotCreate.into(),
                size: 2,
                data: vec![8, 1],
                ..Default::default()
            }),
        ),
        "invoke-credited" => frame(
            7,
            5000,
            Payload::Invoke(v1::RpcInvoke {
                method: v1::RpcMethod::BotImport.into(),
                size: 49_153,
                ..Default::default()
            }),
        ),
        "invoke-notification-test" => {
            let data = croffle_proto::encode_value(br#"{"web":true}"#).expect("value");
            frame(
                7,
                5000,
                Payload::Invoke(v1::RpcInvoke {
                    method: v1::RpcMethod::NotificationTest.into(),
                    size: data.len() as u32,
                    data,
                    ..Default::default()
                }),
            )
        }
        "reply" => frame(
            7,
            0,
            Payload::Reply(v1::RpcReply {
                status: 200,
                size: 2,
                data: vec![8, 1],
                ..Default::default()
            }),
        ),
        "send-chat" => frame(
            8,
            5000,
            Payload::SendChat(v1::SendChat {
                session_id: 2,
                text: "hi".to_owned(),
                ..Default::default()
            }),
        ),
        "decide" => frame(
            9,
            5000,
            Payload::Decide(v1::Decide {
                approval_id: 3,
                approve: true,
            }),
        ),
        "changed" => frame(
            1,
            0,
            Payload::Changed(v1::RpcChanged {
                methods: vec![
                    v1::RpcMethod::BotsList.into(),
                    v1::RpcMethod::NodesList.into(),
                ],
            }),
        ),
        "room-signal" => frame(
            1,
            0,
            Payload::RoomSignal(v1::RoomSignal {
                json: r#"{"kind":"typing","room":"r","author":"a"}"#.to_owned(),
            }),
        ),
        _ => panic!("unrecognized valid fixture {name}"),
    }
}

#[test]
fn shared_vectors_encode_and_decode_exactly() {
    for (kind, name, bytes) in vectors() {
        match kind {
            "valid" => {
                let expected = expected(name);
                assert_eq!(decode_rpc(&bytes).expect(name), expected, "{name}");
                assert_eq!(encode_rpc(&expected).expect(name), bytes, "{name}");
            }
            "malformed" => assert!(
                matches!(decode_rpc(&bytes), Err(WireError::Malformed(_))),
                "{name}"
            ),
            "noncanonical" => {
                assert_eq!(decode_rpc(&bytes), Err(WireError::NonCanonical), "{name}")
            }
            "invalid" => {
                let raw = v1::RpcFrame::decode(bytes.as_slice()).expect(name);
                assert_eq!(raw.encode_to_vec(), bytes, "{name} must be canonical");
                let field = match name {
                    "authenticate-empty-key" | "authenticate-key-shape" => "key",
                    "authenticate-negative-cursor"
                    | "authenticate-resume"
                    | "event-zero-cursor" => "cursor",
                    "ready-zero-device" => "device_id",
                    "request-zero-id" => "id",
                    "request-zero-timeout" | "reply-timeout" => "timeout_ms",
                    "invoke-unknown-method" => "method",
                    "invoke-short-inline" | "reply-short-data" => "data",
                    "changed-duplicate" => "methods",
                    "room-signal-empty" => "json",
                    "event-zero-actor" => "actor_id",
                    "event-image-count" => "image_count",
                    "error-code" => "code",
                    _ => panic!("unrecognized invalid fixture {name}"),
                };
                assert_eq!(
                    decode_rpc(&bytes),
                    Err(WireError::InvalidField(field)),
                    "{name}"
                );
                assert_eq!(
                    encode_rpc(&raw),
                    Err(WireError::InvalidField(field)),
                    "{name}"
                );
            }
            _ => panic!("unrecognized fixture kind {kind}"),
        }
    }
}

#[test]
fn missing_payload_is_rejected_in_both_directions() {
    assert_eq!(decode_rpc(&[]), Err(WireError::MissingPayload));
    let frame = v1::RpcFrame {
        id: 42,
        timeout_ms: 1000,
        payload: None,
    };
    assert_eq!(encode_rpc(&frame), Err(WireError::MissingPayload));
    assert_eq!(
        decode_rpc(&frame.encode_to_vec()),
        Err(WireError::MissingPayload)
    );
}

#[test]
fn size_limit_includes_all_protobuf_overhead() {
    // Chunk tags/lengths take eight bytes, and the nonzero call id takes two.
    let mut chunk = v1::RpcChunk {
        offset: 0,
        data: vec![0xff; MAX_RPC_BYTES - 10],
    };
    let boundary = frame(1, 0, Payload::Chunk(chunk.clone()));
    let encoded = encode_rpc(&boundary).expect("exactly at limit");
    assert_eq!(encoded.len(), MAX_RPC_BYTES);
    assert_eq!(decode_rpc(&encoded).expect("decode boundary"), boundary);

    chunk.data.push(0xff);
    let too_large = frame(1, 0, Payload::Chunk(chunk));
    assert_eq!(
        encode_rpc(&too_large),
        Err(WireError::TooLarge {
            len: MAX_RPC_BYTES + 1
        })
    );
    assert_eq!(
        decode_rpc(&too_large.encode_to_vec()),
        Err(WireError::TooLarge {
            len: MAX_RPC_BYTES + 1
        })
    );
    assert_eq!(
        decode_rpc(&vec![0xff; MAX_RPC_BYTES + 1]),
        Err(WireError::TooLarge {
            len: MAX_RPC_BYTES + 1
        })
    );
    // Adding routing/deadline overhead to an otherwise fitting payload must
    // also be bounded, not just the chunk bytes themselves.
    let routed = frame(u32::MAX, 180_000, boundary.payload.expect("chunk"));
    assert!(matches!(
        encode_rpc(&routed),
        Err(WireError::TooLarge { .. })
    ));
}

#[test]
fn standard_transfer_chunks_fit_with_maximum_routing_overhead() {
    for payload in [
        Payload::Chunk(v1::RpcChunk {
            offset: u32::MAX,
            data: vec![0xff; RPC_CHUNK_BYTES],
        }),
        Payload::Data(v1::RpcData {
            offset: u32::MAX,
            size: u32::MAX,
            data: vec![0xff; RPC_CHUNK_BYTES],
        }),
    ] {
        let frame = frame(u32::MAX, 0, payload);
        let encoded = encode_rpc(&frame).expect("48 KiB plus overhead fits");
        assert_eq!(decode_rpc(&encoded).expect("decode transfer"), frame);
    }
}

#[test]
fn reused_event_text_bounds_apply_to_rpc() {
    let frame = frame(
        1,
        0,
        Payload::Event(event(1, &"x".repeat(MAX_CHAT_TEXT_BYTES + 1))),
    );
    let expected = WireError::ChatTextTooLong {
        len: MAX_CHAT_TEXT_BYTES + 1,
    };
    assert_eq!(encode_rpc(&frame), Err(expected.clone()));
    assert_eq!(decode_rpc(&frame.encode_to_vec()), Err(expected));
}

#[test]
fn question_photo_counts_use_resolution_json_without_new_wire_fields() {
    let text =
        r#"{"request_id":"card","status":"answered","title":"","summary":"","image_count":6}"#;
    let resolution = v1::Event {
        kind: "ask_resolved".to_owned(),
        ..event(301, text)
    };
    let replay = frame(1, 0, Payload::Event(resolution.clone()));
    let encoded = encode_rpc(&replay).expect("legacy-compatible photo resolution");
    assert_eq!(decode_rpc(&encoded), Ok(replay));

    let envelope = v1::Envelope {
        payload: Some(v1::envelope::Payload::Event(resolution.clone())),
    };
    let encoded = croffle_proto::encode_envelope(&envelope).expect("photo resolution envelope");
    assert_eq!(croffle_proto::decode_envelope(&encoded), Ok(envelope));

    for count in [1, 6, 7, u32::MAX] {
        let invalid = frame(
            1,
            0,
            Payload::Event(v1::Event {
                image_count: count,
                ..resolution.clone()
            }),
        );
        let expected = WireError::InvalidField("image_count");
        assert_eq!(encode_rpc(&invalid), Err(expected.clone()));
        assert_eq!(decode_rpc(&invalid.encode_to_vec()), Err(expected));
    }
}

#[test]
fn codec_leaves_existing_file_and_read_semantics_to_handlers() {
    for payload in [
        Payload::MarkRead(v1::RpcMarkRead {
            chat: -1,
            room: "both-pairs-set".to_owned(),
            ..Default::default()
        }),
        Payload::Upload(v1::RpcUpload::default()),
    ] {
        let frame = frame(1, 5000, payload);
        let encoded = encode_rpc(&frame).expect("structurally valid");
        assert_eq!(
            decode_rpc(&encoded).expect("decode structural frame"),
            frame
        );
    }
}

#[test]
fn debug_never_prints_credentials_tokens_or_transfer_contents() {
    let key = "0123456789abcdef0123456789abcdef";
    let auth = v1::Authenticate {
        key: key.to_owned(),
        cursor: 0,
    };
    assert!(!format!("{auth:?}").contains(key));
    assert!(!format!("{:?}", frame(0, 0, Payload::Authenticate(auth))).contains(key));

    let token: Vec<u8> = (0_u8..16).collect();
    let upload = v1::RpcUpload {
        token: token.clone(),
        name: "private-name.txt".to_owned(),
        kind: "private-kind".to_owned(),
        ..Default::default()
    };
    let upload_debug = format!("{upload:?}");
    assert!(!upload_debug.contains(&format!("{token:?}")));
    assert!(!upload_debug.contains("private-name"));
    assert!(!upload_debug.contains("private-kind"));
    assert!(!format!("{:?}", frame(4, 5000, Payload::Upload(upload))).contains("private"));

    let bytes = vec![0, 255, 1, 128];
    let raw_debug = format!("{bytes:?}");
    let chunk = v1::RpcChunk {
        offset: 0,
        data: bytes.clone(),
    };
    let data = v1::RpcData {
        offset: 0,
        size: 4,
        data: bytes,
    };
    assert!(!format!("{chunk:?}").contains(&raw_debug));
    assert!(!format!("{data:?}").contains(&raw_debug));
    assert!(!format!("{:?}", frame(4, 0, Payload::Chunk(chunk))).contains(&raw_debug));
    assert!(!format!("{:?}", frame(6, 0, Payload::Data(data))).contains(&raw_debug));
    assert!(
        !format!(
            "{:?}",
            frame(1, 0, Payload::Event(event(1, "private-event-text")))
        )
        .contains("private-event-text")
    );
}
