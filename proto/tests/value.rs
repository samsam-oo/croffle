//! Exact domain JSON conversion and hostile structured protobuf boundaries.

use croffle_proto::v1::rpc_value::Kind;
use croffle_proto::{MAX_VALUE_DEPTH, MAX_VALUE_NODES, WireError, decode_value, encode_value, v1};
use prost::Message;

fn value(kind: Kind) -> v1::RpcValue {
    v1::RpcValue { kind: Some(kind) }
}
fn decode(value: &v1::RpcValue) -> Result<Vec<u8>, WireError> {
    decode_value(&value.encode_to_vec())
}

#[test]
fn scalar_and_container_golden_bytes_match_the_schema() {
    let vectors: &[(&[u8], &[u8])] = &[
        (b"null", &[8, 1]),
        (b"false", &[16, 0]),
        (b"true", &[16, 1]),
        (b"-1", &[24, 1]),
        (b"0", &[32, 0]),
        (b"0.0", &[41, 0, 0, 0, 0, 0, 0, 0, 0]),
        (b"-0.0", &[41, 0, 0, 0, 0, 0, 0, 0, 128]),
        (b"1.0", &[41, 0, 0, 0, 0, 0, 0, 240, 63]),
        (br#""hi""#, &[50, 2, b'h', b'i']),
        (b"[null,false]", &[58, 8, 10, 2, 8, 1, 10, 2, 16, 0]),
        (
            br#"{"10":1,"2":2}"#,
            &[
                66, 19, 10, 8, 10, 2, b'1', b'0', 18, 2, 32, 1, 10, 7, 10, 1, b'2', 18, 2, 32, 2,
            ],
        ),
    ];
    for &(json, bytes) in vectors {
        assert_eq!(encode_value(json).expect("golden encode"), bytes);
        assert_eq!(decode_value(bytes).expect("golden decode"), json);
    }
}

#[test]
fn exact_integer_extremes_and_object_order_survive_roundtrip() {
    let json = br#"{"10":18446744073709551615,"2":-9223372036854775808,"zero":0,"safe":9007199254740993,"items":[null,false,true,"hello"]}"#;
    let bytes = encode_value(json).expect("domain JSON");
    assert_eq!(decode_value(&bytes).expect("JSON"), json);
    let value = v1::RpcValue::decode(bytes.as_slice()).expect("value");
    let Some(Kind::Object(object)) = value.kind else {
        panic!("object")
    };
    assert_eq!(
        object.fields[0]
            .value
            .as_ref()
            .and_then(|v| v.kind.as_ref()),
        Some(&Kind::Unsigned(u64::MAX))
    );
    assert_eq!(
        object.fields[1]
            .value
            .as_ref()
            .and_then(|v| v.kind.as_ref()),
        Some(&Kind::Integer(i64::MIN))
    );
    assert_eq!(
        object.fields[2]
            .value
            .as_ref()
            .and_then(|v| v.kind.as_ref()),
        Some(&Kind::Unsigned(0))
    );
}

#[test]
fn real_bits_and_kind_survive_json_boundary() {
    for bits in [
        0,
        (-0.0_f64).to_bits(),
        1.0_f64.to_bits(),
        (-1.0_f64).to_bits(),
        f64::MIN_POSITIVE.to_bits(),
        f64::MAX.to_bits(),
        f64::MIN.to_bits(),
        1,
        0x3fd5_5555_5555_5555,
        0x3fefffffffffffff,
    ] {
        let original = value(Kind::Real(f64::from_bits(bits)));
        let json = decode(&original).expect("finite real JSON");
        let encoded = encode_value(&json).expect("real JSON");
        let roundtrip = v1::RpcValue::decode(encoded.as_slice()).expect("value");
        let Some(Kind::Real(real)) = roundtrip.kind else {
            panic!("lost real kind")
        };
        assert_eq!(real.to_bits(), bits);
    }
    let zero = encode_value(b"-0").expect("negative zero");
    assert_eq!(decode_value(&zero).expect("JSON"), b"-0.0");
}

#[test]
fn duplicate_keys_and_invalid_or_out_of_range_json_are_rejected() {
    for json in [
        r#"{"a":1,"a":2}"#,
        r#"{"a":1,"\u0061":2}"#,
        "18446744073709551616",
        "-9223372036854775809",
        "1e999",
        "NaN",
        "01",
        "[1,]",
        "null false",
        "",
        "\"\u{0001}\"",
    ] {
        assert!(
            encode_value(json.as_bytes()).is_err(),
            "must reject {json:?}"
        );
    }
    assert!(encode_value(&[b'"', 0xff, b'"']).is_err());
    // Large numeric strings remain text, not guessed numbers.
    let text = br#""18446744073709551616""#;
    assert_eq!(
        decode_value(&encode_value(text).expect("text")).expect("JSON"),
        text
    );
}

#[test]
fn invalid_value_variants_and_duplicate_fields_fail_closed() {
    for invalid in [
        v1::RpcValue::default(),
        value(Kind::NullValue(false)),
        value(Kind::Integer(0)),
        value(Kind::Integer(1)),
        value(Kind::Real(f64::NAN)),
        value(Kind::Real(f64::INFINITY)),
        value(Kind::Real(f64::NEG_INFINITY)),
        value(Kind::Object(v1::RpcObject {
            fields: vec![v1::RpcField {
                name: "missing".into(),
                value: None,
            }],
        })),
        value(Kind::Object(v1::RpcObject {
            fields: vec![
                v1::RpcField {
                    name: "duplicate".into(),
                    value: Some(value(Kind::Unsigned(1))),
                },
                v1::RpcField {
                    name: "duplicate".into(),
                    value: Some(value(Kind::Unsigned(2))),
                },
            ],
        })),
    ] {
        assert!(decode(&invalid).is_err());
    }
}

#[test]
fn noncanonical_nested_fields_and_malformed_lengths_are_rejected() {
    for bytes in [
        vec![8, 2],                         // null bool must be canonically encoded and true
        vec![8, 1, 8, 1],                   // duplicate kind
        vec![8, 1, 0x48, 1],                // unknown kind
        vec![0x20, 0x80, 0],                // padded unsigned zero
        vec![0x3a, 6, 0x0a, 4, 8, 1, 8, 1], // duplicate child kind
        vec![0x42, 2, 0x0a, 5],             // truncated field
        vec![
            0x3a, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 2,
        ],
    ] {
        assert!(decode_value(&bytes).is_err(), "{bytes:?}");
    }
}

#[test]
fn json_and_protobuf_depth_limits_agree_for_arrays_and_objects() {
    for object in [false, true] {
        let mut json = "null".to_owned();
        let mut proto = value(Kind::NullValue(true));
        for _ in 0..MAX_VALUE_DEPTH {
            if object {
                json = format!("{{\"child\":{json}}}");
                proto = value(Kind::Object(v1::RpcObject {
                    fields: vec![v1::RpcField {
                        name: "child".into(),
                        value: Some(proto),
                    }],
                }));
            } else {
                json = format!("[{json}]");
                proto = value(Kind::Array(v1::RpcArray { items: vec![proto] }));
            }
        }
        assert_eq!(decode(&proto).expect("maximum depth"), json.as_bytes());
        assert_eq!(
            encode_value(json.as_bytes()).expect("maximum depth"),
            proto.encode_to_vec()
        );
        let too_deep_json = format!("[{json}]");
        let too_deep_proto = value(Kind::Array(v1::RpcArray { items: vec![proto] }));
        assert!(encode_value(too_deep_json.as_bytes()).is_err());
        assert_eq!(
            decode(&too_deep_proto),
            Err(WireError::InvalidField("value_depth"))
        );
    }
}

#[test]
fn protobuf_node_budget_is_checked_before_generated_allocations() {
    // Every child is only four wire bytes; the root is also a value.
    let mut bytes = vec![0x3a];
    let length = MAX_VALUE_NODES * 4;
    let mut remaining = length as u64;
    while remaining >= 128 {
        bytes.push((remaining as u8 & 127) | 128);
        remaining >>= 7;
    }
    bytes.push(remaining as u8);
    for _ in 0..MAX_VALUE_NODES {
        bytes.extend_from_slice(&[0x0a, 2, 8, 1]);
    }
    assert_eq!(
        decode_value(&bytes),
        Err(WireError::InvalidField("value_nodes"))
    );
}

#[test]
fn debug_and_errors_do_not_include_domain_secrets() {
    let secret = "private-domain-secret";
    let value = value(Kind::Text(secret.to_owned()));
    let field = v1::RpcField {
        name: secret.to_owned(),
        value: Some(value.clone()),
    };
    assert!(!format!("{value:?} {field:?} {:?}", value.kind).contains(secret));
    let error = encode_value(format!("{{\"{secret}\":}}").as_bytes()).expect_err("invalid JSON");
    assert!(!format!("{error:?} {error}").contains(secret));
}
