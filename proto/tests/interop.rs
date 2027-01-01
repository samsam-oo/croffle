//! Byte-level interop test against the vectors shared with the TypeScript
//! client (web/src/wire.test.ts).

use croffle_proto::v1::envelope::Payload;
use croffle_proto::v1::{
    Authenticate, ChatMessage, ChatModel, Decide, Envelope, Error, Event, Hello, Ping, Post,
    PostFile, PostReaction, Ready, SendChat,
};
use croffle_proto::{
    MAX_ACCOUNT_ID, MAX_CREATED_AT_MS, UNNUMBERED_BOT, WireError, decode_envelope, encode_envelope,
};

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

/// An event of the streamed AI turn in bot 1, session 2, caused by device 9,
/// logged at an unknown time, as engines before event times send it.
fn turn_event(cursor: i64, kind: &str, text: &str) -> Payload {
    Payload::Event(Event {
        cursor,
        kind: kind.to_owned(),
        bot_id: 1,
        session_id: 2,
        text: text.to_owned(),
        approval_id: 0,
        actor_id: 9,
        created_at_ms: 0,
        image_count: 0,
        call_id: 0,
        file_count: 0,
        reply_to: 0,
        post: None,
        chat_reactions: None,
    })
}

/// [`turn_event`] with `image_count` images.
fn images_event(cursor: i64, kind: &str, text: &str, image_count: u32) -> Payload {
    match turn_event(cursor, kind, text) {
        Payload::Event(event) => Payload::Event(Event {
            image_count,
            ..event
        }),
        other => other,
    }
}

/// [`turn_event`] with `file_count` files.
fn files_event(cursor: i64, kind: &str, text: &str, file_count: u32) -> Payload {
    match turn_event(cursor, kind, text) {
        Payload::Event(event) => Payload::Event(Event {
            file_count,
            ..event
        }),
        other => other,
    }
}

/// [`turn_event`] that answers the call whose event is at `call_id`.
fn call_event(cursor: i64, kind: &str, text: &str, call_id: i64) -> Payload {
    match turn_event(cursor, kind, text) {
        Payload::Event(event) => Payload::Event(Event { call_id, ..event }),
        other => other,
    }
}

/// [`turn_event`] that answers the message at `reply_to`.
fn reply_event(cursor: i64, kind: &str, text: &str, reply_to: i64) -> Payload {
    match turn_event(cursor, kind, text) {
        Payload::Event(event) => Payload::Event(Event { reply_to, ..event }),
        other => other,
    }
}

/// Entry `post` of a room shown in session 2.
fn post_event(cursor: i64, kind: &str, text: &str, post: Post) -> Payload {
    Payload::Event(Event {
        cursor,
        kind: kind.to_owned(),
        session_id: 2,
        text: text.to_owned(),
        post: Some(post.into()),
        ..Event::default()
    })
}

/// A "user" event "hi" at cursor 308 in bot 1, session 2, by device 9,
/// appended at `created_at_ms`.
fn timed_event(created_at_ms: i64) -> Payload {
    Payload::Event(Event {
        cursor: 308,
        kind: "user".to_owned(),
        bot_id: 1,
        session_id: 2,
        text: "hi".to_owned(),
        approval_id: 0,
        actor_id: 9,
        created_at_ms,
        image_count: 0,
        call_id: 0,
        file_count: 0,
        reply_to: 0,
        post: None,
        chat_reactions: None,
    })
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

/// A `SendChat` of "hi" in session 7 with `choice` as its model override.
fn send_hi(choice: ChatModel) -> Payload {
    Payload::SendChat(SendChat {
        session_id: 7,
        text: "hi".to_owned(),
        model_override: Some(choice),
        image_ids: Vec::new(),
        file_ids: Vec::new(),
        reply_to: 0,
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
            model_override: None,
            image_ids: Vec::new(),
            file_ids: Vec::new(),
            reply_to: 0,
        }),
        "send-chat-model" => Payload::SendChat(SendChat {
            session_id: 7,
            text: "hi \u{2615}".to_owned(),
            model_override: Some(chat_model("claude", "sonnet")),
            image_ids: Vec::new(),
            file_ids: Vec::new(),
            reply_to: 0,
        }),
        "send-chat-model-auto" => send_hi(chat_model("codex", "")),
        "send-chat-model-effort" => send_hi(ChatModel {
            effort: Some("xhigh".to_owned()),
            fast: Some(true),
            ..chat_model("codex", "gpt-5.5")
        }),
        "send-chat-effort-auto" => send_hi(ChatModel {
            effort: Some(String::new()),
            ..chat_model("claude", "opus")
        }),
        "send-chat-saved-model" => send_hi(ChatModel {
            effort: Some("low".to_owned()),
            use_saved_model: true,
            ..chat_model("claude", "")
        }),
        "send-chat-saved-model-fast" => send_hi(ChatModel {
            use_saved_model: true,
            fast: Some(false),
            ..chat_model("codex", "")
        }),
        "send-chat-account" => send_hi(ChatModel {
            effort: Some("high".to_owned()),
            fast: Some(false),
            account_id: Some(12),
            ..chat_model("codex", "gpt-5.5")
        }),
        "send-chat-account-max" => send_hi(ChatModel {
            account_id: Some(MAX_ACCOUNT_ID),
            ..chat_model("claude", "")
        }),
        "send-chat-images" => Payload::SendChat(SendChat {
            session_id: 7,
            text: "hi".to_owned(),
            model_override: None,
            image_ids: vec!["0123456789abcdef".repeat(2), "f".repeat(32)],
            file_ids: Vec::new(),
            reply_to: 0,
        }),
        "send-chat-image-only" => Payload::SendChat(SendChat {
            session_id: 7,
            text: String::new(),
            model_override: None,
            image_ids: vec!["0123456789abcdef".repeat(2)],
            file_ids: Vec::new(),
            reply_to: 0,
        }),
        "send-chat-file-only" => Payload::SendChat(SendChat {
            session_id: 7,
            text: String::new(),
            model_override: None,
            image_ids: Vec::new(),
            file_ids: vec!["0123456789abcdef".repeat(2)],
            reply_to: 0,
        }),
        "send-chat-reply" => Payload::SendChat(SendChat {
            session_id: 7,
            text: "hi".to_owned(),
            model_override: None,
            image_ids: Vec::new(),
            file_ids: Vec::new(),
            reply_to: 300,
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
            created_at_ms: 0,
            image_count: 0,
            call_id: 0,
            file_count: 0,
            reply_to: 0,
            post: None,
            chat_reactions: None,
        }),
        "event-max-ids" => Payload::Event(Event {
            cursor: i64::MAX,
            kind: "approval_requested".to_owned(),
            bot_id: i64::MAX,
            session_id: i64::MAX,
            text: "/run ls".to_owned(),
            approval_id: i64::MAX,
            actor_id: i64::MAX,
            created_at_ms: 0,
            image_count: 0,
            call_id: 0,
            file_count: 0,
            reply_to: 0,
            post: None,
            chat_reactions: None,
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
            created_at_ms: 0,
            image_count: 0,
            call_id: 0,
            file_count: 0,
            reply_to: 0,
            post: None,
            chat_reactions: None,
        }),
        // 2026-12-20T09:30:00Z.
        "event-created-at" => timed_event(1_797_759_000_000),
        "event-created-at-max" => timed_event(MAX_CREATED_AT_MS),
        "event-user-images" => images_event(309, "user", "", 6),
        "event-assistant-images" => images_event(310, "assistant_images", "hi", 2),
        "event-call" => call_event(312, "result", "ok", 311),
        "event-user-files" => files_event(313, "user", "", 2),
        "event-user-reply" => reply_event(314, "user", "hi", 300),
        "event-post" => post_event(
            315,
            "post",
            "hi",
            Post {
                room_seq: 3,
                author: "a".repeat(32),
                id: "b".repeat(32),
                step: "message".to_owned(),
                to: "c".repeat(32),
                to_bot: 7,
                quote: "d".repeat(32),
                batch: "e".repeat(32),
                ..Post::default()
            },
        ),
        "event-post-bot" => post_event(
            316,
            "post",
            "hi",
            Post {
                room_seq: 4,
                author: "c".repeat(32),
                author_bot: UNNUMBERED_BOT,
                id: "d".repeat(32),
                step: "reply".to_owned(),
                answers: "b".repeat(32),
                ..Post::default()
            },
        ),
        "event-post-note" => post_event(
            317,
            "post_note",
            r#"{"from":"A","to":"B"}"#,
            Post {
                room_seq: 5,
                author: "a".repeat(32),
                id: "e".repeat(32),
                step: "note".to_owned(),
                ..Post::default()
            },
        ),
        "event-chat-react" => turn_event(
            321,
            "chat_react",
            r#"{"of":320,"emoji":"👍","on":true,"by":"user"}"#,
        ),
        "event-chat-reactions" | "event-chat-reactions-empty" => {
            let Payload::Event(mut event) = turn_event(320, "user", "hi") else {
                unreachable!()
            };
            event.chat_reactions = Some(croffle_proto::v1::ChatReactions {
                changed: if name == "event-chat-reactions" {
                    321
                } else {
                    322
                },
                reactions: if name == "event-chat-reactions" {
                    vec![PostReaction {
                        emoji: "👍".to_owned(),
                        by: vec!["user".to_owned(), "bot".to_owned()],
                    }]
                } else {
                    Vec::new()
                },
            });
            Payload::Event(event)
        }
        "event-post-react" => post_event(
            319,
            "post_react",
            "",
            Post {
                room_seq: 7,
                author: "a".repeat(32),
                id: "1".repeat(32),
                step: "react".to_owned(),
                of: "b".repeat(32),
                emoji: "\u{1F44D}".to_owned(),
                on: true,
                ..Post::default()
            },
        ),
        "event-post-changed" => post_event(
            320,
            "post",
            "hey",
            Post {
                room_seq: 3,
                author: "a".repeat(32),
                id: "b".repeat(32),
                step: "message".to_owned(),
                edited: true,
                changed: 8,
                reactions: vec![PostReaction {
                    emoji: "\u{1F44D}".to_owned(),
                    by: vec!["a".repeat(32), "c".repeat(32)],
                }],
                ..Post::default()
            },
        ),
        "event-post-files" => Payload::Event(Event {
            cursor: 318,
            kind: "post".to_owned(),
            session_id: 2,
            image_count: 1,
            file_count: 1,
            post: Some(
                Post {
                    room_seq: 6,
                    author: "a".repeat(32),
                    id: "f".repeat(32),
                    step: "message".to_owned(),
                    files: vec![
                        PostFile {
                            id: "1".repeat(32),
                            r#type: "image/png".to_owned(),
                            size: 70,
                            image: true,
                            ..PostFile::default()
                        },
                        PostFile {
                            id: "2".repeat(32),
                            name: "a.csv".to_owned(),
                            r#type: "csv".to_owned(),
                            size: 12,
                            image: false,
                        },
                    ],
                    ..Post::default()
                }
                .into(),
            ),
            ..Event::default()
        }),
        "error" => Payload::Error(Error {
            code: "unauthorized".to_owned(),
        }),
        // Engines before chat account overrides send Ready without field 3.
        "ready" => Payload::Ready(Ready {
            device_id: 5,
            cursor: 300,
            chat_account_override: false,
            chat_images: false,
            chat_files: false,
            chat_replies: false,
            chat_branches: false,
            rooms: false,
        }),
        "ready-empty-log" => Payload::Ready(Ready {
            device_id: 5,
            cursor: 0,
            chat_account_override: false,
            chat_images: false,
            chat_files: false,
            chat_replies: false,
            chat_branches: false,
            rooms: false,
        }),
        // Engines before chat images send Ready without field 4.
        "ready-chat-account" => Payload::Ready(Ready {
            device_id: 5,
            cursor: 300,
            chat_account_override: true,
            chat_images: false,
            chat_files: false,
            chat_replies: false,
            chat_branches: false,
            rooms: false,
        }),
        "ready-chat-images" => Payload::Ready(Ready {
            device_id: 5,
            cursor: 300,
            chat_account_override: true,
            chat_images: true,
            chat_files: false,
            chat_replies: false,
            chat_branches: false,
            rooms: false,
        }),
        "ready-chat-files" => Payload::Ready(Ready {
            device_id: 5,
            cursor: 300,
            chat_account_override: true,
            chat_images: true,
            chat_files: true,
            chat_replies: false,
            chat_branches: false,
            rooms: false,
        }),
        "ready-chat-replies" => Payload::Ready(Ready {
            device_id: 5,
            cursor: 300,
            chat_account_override: true,
            chat_images: true,
            chat_files: true,
            chat_replies: true,
            chat_branches: false,
            rooms: false,
        }),
        "ready-chat-branches" => Payload::Ready(Ready {
            device_id: 5,
            cursor: 300,
            chat_account_override: true,
            chat_images: true,
            chat_files: true,
            chat_replies: true,
            chat_branches: true,
            rooms: false,
        }),
        "ready-rooms" => Payload::Ready(Ready {
            device_id: 5,
            cursor: 300,
            chat_account_override: true,
            chat_images: true,
            chat_files: true,
            chat_replies: true,
            chat_branches: true,
            rooms: true,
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
fn invalid_vectors_are_rejected_by_field() {
    let invalid: Vec<_> = vectors()
        .into_iter()
        .filter(|v| v.kind == "invalid")
        .collect();
    assert_eq!(invalid.len(), 30);
    for vector in invalid {
        let field = match vector.name {
            "send-chat-model-provider" => "provider",
            "send-chat-model-name" => "model",
            "send-chat-effort-name" => "effort",
            "send-chat-saved-model-name"
            | "send-chat-saved-model-empty"
            | "send-chat-account-saved-model" => "use_saved_model",
            "send-chat-fast-model" => "fast",
            "send-chat-account-zero"
            | "send-chat-account-negative"
            | "send-chat-account-unsafe" => "account_id",
            "event-created-at-negative" | "event-created-at-late" => "created_at_ms",
            "event-user-images-many"
            | "event-assistant-images-none"
            | "event-assistant-image-count" => "image_count",
            "event-user-files-many" | "event-assistant-file-count" => "file_count",
            "event-call-negative" => "call_id",
            "event-user-reply-negative" | "event-assistant-reply" => "reply_to",
            "event-post-actor" => "actor_id",
            "event-post-own-bot" => "bot_id",
            "event-post-missing" | "event-user-post" => "post",
            "event-post-unnumbered" => "room_seq",
            "event-post-edit-nothing" => "of",
            "event-post-deleted-text" => "deleted",
            "event-post-files-count"
            | "event-post-files-unlisted"
            | "event-post-files-picture-name" => "files",
            other => panic!("no expected field for invalid vector {other:?}"),
        };
        assert_eq!(
            decode_envelope(&vector.bytes),
            Err(WireError::InvalidField(field)),
            "{} must be rejected by its {field}",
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
                "valid" | "malformed" | "noncanonical" | "retired" | "invalid"
            ),
            "unknown kind {:?} for {}",
            vector.kind,
            vector.name
        );
    }
}
