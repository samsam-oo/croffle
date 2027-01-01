//! Phase-two frame routing, domain body framing and metadata safety.

use croffle_proto::v1::rpc_frame::Payload;
use croffle_proto::{
    MAX_RPC_ARGUMENT_BYTES, MAX_RPC_REPLY_BYTES, RPC_CHUNK_BYTES, WireError, decode_rpc,
    encode_rpc, v1,
};
use prost::Message;

fn frame(id: u32, timeout_ms: u32, payload: Payload) -> v1::RpcFrame {
    v1::RpcFrame {
        id,
        timeout_ms,
        payload: Some(payload),
    }
}
fn invoke() -> v1::RpcInvoke {
    v1::RpcInvoke {
        method: v1::RpcMethod::BotsList.into(),
        ..Default::default()
    }
}
fn reply() -> v1::RpcReply {
    v1::RpcReply {
        status: 200,
        ..Default::default()
    }
}
fn reject(frame: &v1::RpcFrame, field: &'static str) {
    assert_eq!(encode_rpc(frame), Err(WireError::InvalidField(field)));
    assert_eq!(
        decode_rpc(&frame.encode_to_vec()),
        Err(WireError::InvalidField(field))
    );
}

#[test]
fn private_reaction_method_uses_its_assigned_noncontiguous_wire_number() {
    let request = frame(
        7,
        5000,
        Payload::Invoke(v1::RpcInvoke {
            method: v1::RpcMethod::ChatReact.into(),
            ..Default::default()
        }),
    );
    let bytes = encode_rpc(&request).expect("private reaction invoke");
    assert_eq!(decode_rpc(&bytes), Ok(request));
    assert_eq!(i32::from(v1::RpcMethod::ChatReact), 200);
}

#[test]
fn connection_frames_cannot_be_disguised_as_calls() {
    for payload in [
        Payload::Authenticate(v1::Authenticate {
            key: "00ff".into(),
            cursor: 0,
        }),
        Payload::Ready(v1::RpcReady { device_id: 1 }),
        Payload::Ping(v1::Ping { nonce: 1 }),
    ] {
        let valid = frame(0, 0, payload);
        assert_eq!(
            decode_rpc(&encode_rpc(&valid).expect("connection")).expect("decode"),
            valid
        );
        reject(&frame(1, 0, valid.payload.clone().expect("payload")), "id");
        reject(&frame(0, 1, valid.payload.expect("payload")), "timeout_ms");
    }
}

#[test]
fn initial_calls_require_nonzero_id_and_bounded_deadline() {
    for payload in [
        Payload::Invoke(invoke()),
        Payload::Subscribe(v1::RpcSubscribe::default()),
        Payload::MarkRead(v1::RpcMarkRead::default()),
        Payload::Upload(v1::RpcUpload::default()),
        Payload::ListFiles(v1::RpcListFiles::default()),
        Payload::Download(v1::RpcDownload::default()),
        Payload::SendChat(v1::SendChat {
            session_id: 1,
            text: "hello".into(),
            ..Default::default()
        }),
        Payload::Decide(v1::Decide {
            approval_id: 1,
            approve: false,
        }),
    ] {
        for timeout_ms in [1, 180_000] {
            let valid = frame(u32::MAX, timeout_ms, payload.clone());
            assert_eq!(
                decode_rpc(&encode_rpc(&valid).expect("request")).expect("decode"),
                valid
            );
        }
        reject(&frame(0, 1, payload.clone()), "id");
        for timeout_ms in [0, 180_001, u32::MAX] {
            reject(&frame(1, timeout_ms, payload.clone()), "timeout_ms");
        }
    }
}

#[test]
fn replies_and_continuations_cannot_create_new_calls() {
    for payload in [
        Payload::Reply(reply()),
        Payload::Changed(v1::RpcChanged::default()),
        Payload::Cancel(v1::RpcCancel {}),
        Payload::Ok(v1::RpcOk {}),
        Payload::Chunk(v1::RpcChunk::default()),
        Payload::Credit(v1::RpcCredit::default()),
        Payload::Subscribed(v1::RpcSubscribed::default()),
    ] {
        let valid = frame(1, 0, payload.clone());
        assert_eq!(
            decode_rpc(&encode_rpc(&valid).expect("continuation")).expect("decode"),
            valid
        );
        reject(&frame(0, 0, payload.clone()), "id");
        reject(&frame(1, 1, payload), "timeout_ms");
    }
    // Both connection failures and call failures use Error, never deadlines.
    for id in [0, 1] {
        reject(
            &frame(
                id,
                1,
                Payload::Error(v1::Error {
                    code: "timeout".into(),
                }),
            ),
            "timeout_ms",
        );
    }
}

#[test]
fn invoke_inline_and_credited_boundary_are_exact() {
    for size in [
        0,
        RPC_CHUNK_BYTES,
        RPC_CHUNK_BYTES + 1,
        MAX_RPC_ARGUMENT_BYTES,
    ] {
        let data = if size <= RPC_CHUNK_BYTES {
            vec![0xff; size]
        } else {
            Vec::new()
        };
        let invoke = v1::RpcInvoke {
            size: size as u32,
            data,
            ..invoke()
        };
        let valid = frame(1, 1, Payload::Invoke(invoke.clone()));
        assert_eq!(
            decode_rpc(&encode_rpc(&valid).expect("body framing")).expect("decode"),
            valid
        );
        let mut invalid = invoke;
        if invalid.data.is_empty() {
            invalid.data.push(0);
        } else {
            invalid.data.pop();
        }
        reject(&frame(1, 1, Payload::Invoke(invalid)), "data");
    }
    reject(
        &frame(
            1,
            1,
            Payload::Invoke(v1::RpcInvoke {
                size: MAX_RPC_ARGUMENT_BYTES as u32 + 1,
                ..invoke()
            }),
        ),
        "size",
    );
    for method in [0, -1, 109] {
        reject(
            &frame(1, 1, Payload::Invoke(v1::RpcInvoke { method, ..invoke() })),
            "method",
        );
    }
    reject(
        &frame(
            1,
            1,
            Payload::Invoke(v1::RpcInvoke {
                target: -1,
                ..invoke()
            }),
        ),
        "target",
    );
    reject(
        &frame(
            1,
            1,
            Payload::Invoke(v1::RpcInvoke {
                port: 65_536,
                ..invoke()
            }),
        ),
        "port",
    );
}

#[test]
fn reply_ranges_and_empty_or_unchanged_results_are_exact() {
    for (size, offset) in [
        (0, 0),
        (1, 0),
        (49_152, 0),
        (49_153, 0),
        (49_153, 49_152),
        (MAX_RPC_REPLY_BYTES as u32, 0),
    ] {
        let reply = v1::RpcReply {
            size,
            offset,
            data: vec![1; ((size - offset) as usize).min(RPC_CHUNK_BYTES)],
            ..reply()
        };
        let valid = frame(1, 0, Payload::Reply(reply.clone()));
        assert_eq!(
            decode_rpc(&encode_rpc(&valid).expect("reply framing")).expect("decode"),
            valid
        );
        let mut invalid = reply;
        if invalid.data.is_empty() {
            invalid.data.push(0);
        } else {
            invalid.data.pop();
        }
        reject(&frame(1, 0, Payload::Reply(invalid)), "data");
    }
    for (size, offset) in [(0, 1), (1, 1), (1, 2)] {
        reject(
            &frame(
                1,
                0,
                Payload::Reply(v1::RpcReply {
                    size,
                    offset,
                    ..reply()
                }),
            ),
            "offset",
        );
    }
    reject(
        &frame(
            1,
            0,
            Payload::Reply(v1::RpcReply {
                size: MAX_RPC_REPLY_BYTES as u32 + 1,
                ..reply()
            }),
        ),
        "size",
    );
    for status in [0, 99, 600] {
        reject(
            &frame(1, 0, Payload::Reply(v1::RpcReply { status, ..reply() })),
            "status",
        );
    }
    let unchanged = frame(
        1,
        0,
        Payload::Reply(v1::RpcReply {
            status: 304,
            etag: "\"example\"".into(),
            ..reply()
        }),
    );
    assert!(encode_rpc(&unchanged).is_ok());
    reject(
        &frame(
            1,
            0,
            Payload::Reply(v1::RpcReply {
                status: 304,
                size: 1,
                data: vec![1],
                ..reply()
            }),
        ),
        "size",
    );
}

#[test]
fn explicit_header_metadata_cannot_inject_headers_or_escape_budgets() {
    for (value, field) in [
        ("x\r\nInjected: yes".to_owned(), "etag"),
        ("x\n".to_owned(), "mime"),
        ("x\0".to_owned(), "cookie"),
        ("é".to_owned(), "etag"),
        ("x".repeat(129), "mime"),
        ("x".repeat(4097), "etag"),
        ("x".repeat(4097), "cookie"),
    ] {
        let mut invoke = invoke();
        let mut reply = reply();
        match field {
            "etag" => {
                invoke.etag = value.clone();
                reply.etag = value;
            }
            "mime" => {
                invoke.mime = value.clone();
                reply.mime = value;
            }
            "cookie" => {
                invoke.cookie = value.clone();
                reply.cookie = value;
            }
            _ => unreachable!(),
        }
        reject(&frame(1, 1, Payload::Invoke(invoke)), field);
        reject(&frame(1, 0, Payload::Reply(reply)), field);
    }
}

#[test]
fn nested_chat_and_decision_rules_are_not_bypassed_by_rpc() {
    reject(
        &frame(
            1,
            1,
            Payload::SendChat(v1::SendChat {
                text: "hello".into(),
                ..Default::default()
            }),
        ),
        "session_id",
    );
    reject(
        &frame(1, 1, Payload::Decide(v1::Decide::default())),
        "approval_id",
    );
    let snapshot = v1::RpcSubscribed {
        ready: Some(v1::Ready {
            device_id: 0,
            ..Default::default()
        }),
        ..Default::default()
    };
    reject(&frame(1, 0, Payload::Subscribed(snapshot)), "device_id");
}

#[test]
fn new_debug_implementations_never_print_private_metadata_or_bodies() {
    let secret = "private-secret";
    let invoke = v1::RpcInvoke {
        cookie: secret.into(),
        etag: secret.into(),
        mime: secret.into(),
        data: secret.as_bytes().to_vec(),
        ..invoke()
    };
    let reply = v1::RpcReply {
        cookie: secret.into(),
        etag: secret.into(),
        mime: secret.into(),
        data: secret.as_bytes().to_vec(),
        ..reply()
    };
    assert!(!format!("{invoke:?} {reply:?}").contains(secret));
    assert!(!format!("{invoke:?} {reply:?}").contains(&format!("{:?}", secret.as_bytes())));
}
