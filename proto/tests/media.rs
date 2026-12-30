//! The media opening frame is canonical, bounded and secret-redacted.

use croffle_proto::v1::rpc_media_open::Stream;
use croffle_proto::{MAX_MEDIA_BYTES, WireError, decode_media, encode_media, v1};
use prost::Message;

fn open(stream: Stream) -> v1::RpcMediaOpen {
    v1::RpcMediaOpen {
        key: "00ff".into(),
        stream: Some(stream),
    }
}

#[test]
fn all_media_streams_roundtrip_with_full_width_ids() {
    for stream in [
        Stream::Screen(i64::MAX),
        Stream::Screenshots(i64::MAX),
        Stream::Browser(v1::RpcBrowserOpen {
            bot: i64::MAX,
            node: 0,
        }),
        Stream::Browser(v1::RpcBrowserOpen {
            bot: 1,
            node: i64::MAX,
        }),
    ] {
        let open = open(stream);
        let bytes = encode_media(&open).expect("opening");
        assert_eq!(decode_media(&bytes).expect("decode"), open);
    }
    assert_eq!(
        encode_media(&open(Stream::Screen(7))).expect("screen fixture"),
        [10, 4, b'0', b'0', b'f', b'f', 16, 7]
    );
}

#[test]
fn credentials_and_stream_ids_are_validated_in_both_directions() {
    for (stream, field) in [
        (Stream::Screen(0), "screen"),
        (Stream::Screen(-1), "screen"),
        (Stream::Screenshots(0), "screenshots"),
        (
            Stream::Browser(v1::RpcBrowserOpen { bot: 0, node: 0 }),
            "bot",
        ),
        (
            Stream::Browser(v1::RpcBrowserOpen { bot: 1, node: -1 }),
            "node",
        ),
    ] {
        let open = open(stream);
        assert_eq!(encode_media(&open), Err(WireError::InvalidField(field)));
        assert_eq!(
            decode_media(&open.encode_to_vec()),
            Err(WireError::InvalidField(field))
        );
    }
    for key in ["", "NOT_A_KEY", "00 ff", &"a".repeat(129)] {
        let mut open = open(Stream::Screen(1));
        open.key = key.into();
        assert_eq!(encode_media(&open), Err(WireError::InvalidField("key")));
        assert_eq!(
            decode_media(&open.encode_to_vec()),
            Err(WireError::InvalidField("key"))
        );
    }
    let missing = v1::RpcMediaOpen {
        key: "00ff".into(),
        stream: None,
    };
    assert_eq!(encode_media(&missing), Err(WireError::MissingPayload));
    assert_eq!(
        decode_media(&missing.encode_to_vec()),
        Err(WireError::MissingPayload)
    );
}

#[test]
fn noncanonical_and_malformed_openings_are_not_accepted() {
    let valid = encode_media(&open(Stream::Screen(7))).expect("open");
    let mut unknown = valid.clone();
    unknown.extend_from_slice(&[0x28, 1]);
    let mut duplicate_stream = valid.clone();
    duplicate_stream.extend_from_slice(&[0x20, 1]);
    let mut duplicate_key = valid.clone();
    duplicate_key.extend_from_slice(&[10, 4, b'0', b'0', b'f', b'f']);
    for bytes in [
        unknown,
        duplicate_stream,
        duplicate_key,
        vec![16, 7, 10, 4, b'0', b'0', b'f', b'f'],
        vec![10, 4, b'0', b'0', b'f', b'f', 0x1a, 4, 8, 1, 16, 0],
    ] {
        assert_eq!(decode_media(&bytes), Err(WireError::NonCanonical));
    }
    assert!(matches!(
        decode_media(&[10, 1, 255]),
        Err(WireError::Malformed(_))
    ));
    assert!(matches!(
        decode_media(&[10, 9]),
        Err(WireError::Malformed(_))
    ));
}

#[test]
fn oversized_media_is_rejected_before_parsing_and_debug_redacts_keys() {
    let oversized = vec![0xff; MAX_MEDIA_BYTES + 1];
    assert_eq!(
        decode_media(&oversized),
        Err(WireError::TooLarge {
            len: oversized.len()
        })
    );
    let mut open = open(Stream::Screen(1));
    open.key = "private-media-secret".into();
    assert!(!format!("{open:?}").contains("private-media-secret"));
    open.key = "a".repeat(MAX_MEDIA_BYTES);
    assert!(matches!(
        encode_media(&open),
        Err(WireError::TooLarge { .. })
    ));
}
