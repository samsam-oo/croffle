//! Node link frames exchanged with the engine over the `/node` WebSocket.
//!
//! This is an independent Apache-2.0 implementation of the node link
//! contract; it does not build from or include the engine's schema files.
//! One binary WebSocket message carries one [`Frame`]. Untrusted bytes go
//! through [`decode`], which bounds the input before parsing, accepts only the
//! canonical encoding, and validates the frame. Outgoing frames go through
//! [`encode`], which applies the same rules so the engine never receives a
//! frame it would reject.
//!
//! Kinds and their fields; every field a kind does not list must be zero or
//! empty:
//!
//! - `auth`, node to engine, first frame: `text` is the node key, 64
//!   lowercase hexadecimal characters; `scopes` are the offered scopes.
//! - `ready`, engine to node: `scopes` are the granted scopes, zero while the
//!   node waits for approval.
//! - `task`, engine to node: positive `id` equal to the numeric JSON-RPC id;
//!   `text` is one MCP JSON-RPC request of 1 to [`MAX_TEXT`] UTF-8 bytes.
//! - `result`, node to engine: the task `id`; `text` is the JSON-RPC response
//!   of 1 to [`MAX_TEXT`] UTF-8 bytes.
//! - `open` (engine to node), `opened` (node to engine), and `close` (either
//!   way): positive screen stream `id`.
//! - `rfb`, either way: positive stream `id`; `data` is 1 to [`MAX_DATA`]
//!   stream bytes.
//!
//! Scopes are a bitmask of [`SHELL`], [`FILES`], and [`SCREEN`]. Keepalive
//! uses WebSocket ping and pong, not frames.

use std::fmt;

use prost::Message;

/// Scope bit: run shell commands in the node root.
pub const SHELL: u32 = 1;
/// Scope bit: read and write files in the node root.
pub const FILES: u32 = 2;
/// Scope bit: screen stream and computer-use actions.
pub const SCREEN: u32 = 4;
/// Every scope bit this version knows.
pub const ALL: u32 = SHELL | FILES | SCREEN;
/// Largest encoded frame accepted, in bytes. Every valid frame is smaller.
pub const MAX_FRAME: usize = 131_072;
/// Largest `task` or `result` text, in UTF-8 bytes.
pub const MAX_TEXT: usize = 32_768;
/// Largest `rfb` payload, in bytes.
pub const MAX_DATA: usize = 65_536;

/// Length of the `auth` node key in hexadecimal characters.
const KEY_LEN: usize = 64;

/// One node link frame. Field numbers are part of the wire contract.
///
/// `Debug` shows only the lengths of `text` and `data`, so node keys,
/// JSON-RPC payloads, and screen bytes never reach logs.
#[derive(prost::Message, Clone, PartialEq, Eq)]
#[prost(skip_debug)]
pub struct Frame {
    /// Frame kind, see the module documentation.
    #[prost(string, tag = "1")]
    pub kind: String,
    /// Task id (the numeric JSON-RPC id) or screen stream id.
    #[prost(uint64, tag = "2")]
    pub id: u64,
    /// Node key (`auth`) or JSON-RPC message (`task`, `result`).
    #[prost(string, tag = "3")]
    pub text: String,
    /// Screen stream bytes (`rfb`).
    #[prost(bytes = "vec", tag = "4")]
    pub data: Vec<u8>,
    /// Scope bitmask (`auth`, `ready`).
    #[prost(uint32, tag = "5")]
    pub scopes: u32,
}

impl fmt::Debug for Frame {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Frame")
            .field("kind", &self.kind)
            .field("id", &self.id)
            .field("text_len", &self.text.len())
            .field("data_len", &self.data.len())
            .field("scopes", &self.scopes)
            .finish()
    }
}

/// Decodes and validates a frame received from the engine.
///
/// The size limit is checked before parsing. Only the canonical encoding is
/// accepted, so unknown, repeated, or reordered fields, padded varints, and
/// explicit defaults are rejected rather than silently normalized.
pub fn decode(raw: &[u8]) -> Result<Frame, &'static str> {
    if raw.len() > MAX_FRAME {
        return Err("frame too large");
    }
    let frame = Frame::decode(raw).map_err(|_| "malformed frame")?;
    if frame.encoded_len() != raw.len() || frame.encode_to_vec() != raw {
        return Err("non-canonical frame");
    }
    validate(&frame)?;
    Ok(frame)
}

/// Validates a frame and encodes it canonically.
pub fn encode(frame: &Frame) -> Result<Vec<u8>, &'static str> {
    validate(frame)?;
    Ok(frame.encode_to_vec())
}

/// Checks the per-kind field rules in the order id, text, data, scopes.
fn validate(frame: &Frame) -> Result<(), &'static str> {
    let text = frame.text.len();
    let data = frame.data.len();
    let (id, text, data, scopes) = match frame.kind.as_str() {
        "auth" => (
            frame.id == 0,
            is_key(&frame.text),
            data == 0,
            is_mask(frame.scopes),
        ),
        "ready" => (frame.id == 0, text == 0, data == 0, is_mask(frame.scopes)),
        "task" | "result" => (
            frame.id > 0,
            (1..=MAX_TEXT).contains(&text),
            data == 0,
            frame.scopes == 0,
        ),
        "open" | "opened" | "close" => (frame.id > 0, text == 0, data == 0, frame.scopes == 0),
        "rfb" => (
            frame.id > 0,
            text == 0,
            (1..=MAX_DATA).contains(&data),
            frame.scopes == 0,
        ),
        _ => return Err("unknown frame kind"),
    };
    check(id, "invalid frame id")?;
    check(text, "invalid frame text")?;
    check(data, "invalid frame data")?;
    check(scopes, "invalid frame scopes")
}

fn check(valid: bool, error: &'static str) -> Result<(), &'static str> {
    if valid { Ok(()) } else { Err(error) }
}

fn is_mask(scopes: u32) -> bool {
    scopes & !ALL == 0
}

fn is_key(key: &str) -> bool {
    key.len() == KEY_LEN && key.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

#[cfg(test)]
mod tests {
    use super::*;

    // Cross-implementation vectors. The engine's node link codec keeps an
    // identical, independently maintained copy of these tables; both sides
    // must encode the named frames to exactly these bytes and reject the
    // rejected vectors with exactly these errors.

    const KEY: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    const TASK: &str = r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#;
    const RESULT: &str = r#"{"jsonrpc":"2.0","id":1,"result":{"tools":[]}}"#;

    const VALID: [(&str, &str); 10] = [
        (
            "auth",
            "0a04617574681a40303132333435363738396162636465663031323334353637383961626364656630313233343536373839616263646566303132333435363738396162636465662807",
        ),
        (
            "auth-no-scopes",
            "0a04617574681a4030313233343536373839616263646566303132333435363738396162636465663031323334353637383961626364656630313233343536373839616263646566",
        ),
        ("ready", "0a0572656164792803"),
        ("ready-pending", "0a057265616479"),
        (
            "task",
            "0a047461736b10011a2e7b226a736f6e727063223a22322e30222c226964223a312c226d6574686f64223a22746f6f6c732f6c697374227d",
        ),
        (
            "result",
            "0a06726573756c7410011a2e7b226a736f6e727063223a22322e30222c226964223a312c22726573756c74223a7b22746f6f6c73223a5b5d7d7d",
        ),
        ("open", "0a046f70656e10ac02"),
        ("opened", "0a066f70656e656410ac02"),
        ("close-max-id", "0a05636c6f736510ffffffffffffffffff01"),
        ("rfb", "0a0372666210ac02220c524642203030332e3030380a"),
    ];

    const REJECTED: [(&str, &str, &str); 26] = [
        ("truncated", "0a046175", "malformed frame"),
        ("invalid-utf8", "0a01ff", "malformed frame"),
        ("wrong-wire-type", "0a046f70656e120100", "malformed frame"),
        ("reordered", "10ac020a046f70656e", "non-canonical frame"),
        (
            "padded-varint",
            "0a046f70656e10ac8200",
            "non-canonical frame",
        ),
        (
            "explicit-default",
            "0a0572656164792800",
            "non-canonical frame",
        ),
        (
            "unknown-field",
            "0a046f70656e10ac023000",
            "non-canonical frame",
        ),
        (
            "repeated-field",
            "0a046f70656e100110ac02",
            "non-canonical frame",
        ),
        ("empty", "", "unknown frame kind"),
        ("unknown-kind", "0a0470696e671001", "unknown frame kind"),
        ("missing-kind", "1001", "unknown frame kind"),
        (
            "task-zero-id",
            "0a047461736b1a2e7b226a736f6e727063223a22322e30222c226964223a312c226d6574686f64223a22746f6f6c732f6c697374227d",
            "invalid frame id",
        ),
        ("task-empty-text", "0a047461736b1001", "invalid frame text"),
        (
            "result-scopes",
            "0a06726573756c7410011a2e7b226a736f6e727063223a22322e30222c226964223a312c22726573756c74223a7b22746f6f6c73223a5b5d7d7d2801",
            "invalid frame scopes",
        ),
        (
            "auth-uppercase-key",
            "0a04617574681a40303132333435363738394142434445463031323334353637383941424344454630313233343536373839414243444546303132333435363738394142434445462801",
            "invalid frame text",
        ),
        (
            "auth-short-key",
            "0a04617574681a3e30313233343536373839616263646566303132333435363738396162636465663031323334353637383961626364656630313233343536373839616263642801",
            "invalid frame text",
        ),
        (
            "auth-id",
            "0a046175746810011a4030313233343536373839616263646566303132333435363738396162636465663031323334353637383961626364656630313233343536373839616263646566",
            "invalid frame id",
        ),
        (
            "auth-unknown-scope",
            "0a04617574681a40303132333435363738396162636465663031323334353637383961626364656630313233343536373839616263646566303132333435363738396162636465662808",
            "invalid frame scopes",
        ),
        (
            "ready-unknown-scope",
            "0a0572656164792808",
            "invalid frame scopes",
        ),
        ("ready-text", "0a0572656164791a0178", "invalid frame text"),
        ("open-zero-id", "0a046f70656e", "invalid frame id"),
        ("open-text", "0a046f70656e10011a0178", "invalid frame text"),
        (
            "opened-data",
            "0a066f70656e65641001220178",
            "invalid frame data",
        ),
        (
            "close-scopes",
            "0a05636c6f736510012804",
            "invalid frame scopes",
        ),
        ("rfb-empty", "0a037266621001", "invalid frame data"),
        ("rfb-zero-id", "0a03726662220178", "invalid frame id"),
    ];

    fn frame(kind: &str, id: u64, text: &str, data: &[u8], scopes: u32) -> Frame {
        Frame {
            kind: kind.to_owned(),
            id,
            text: text.to_owned(),
            data: data.to_vec(),
            scopes,
        }
    }

    fn expected(name: &str) -> Frame {
        match name {
            "auth" => frame("auth", 0, KEY, &[], SHELL | FILES | SCREEN),
            "auth-no-scopes" => frame("auth", 0, KEY, &[], 0),
            "ready" => frame("ready", 0, "", &[], SHELL | FILES),
            "ready-pending" => frame("ready", 0, "", &[], 0),
            "task" => frame("task", 1, TASK, &[], 0),
            "result" => frame("result", 1, RESULT, &[], 0),
            "open" => frame("open", 300, "", &[], 0),
            "opened" => frame("opened", 300, "", &[], 0),
            "close-max-id" => frame("close", u64::MAX, "", &[], 0),
            "rfb" => frame("rfb", 300, "", b"RFB 003.008\n", 0),
            _ => panic!("no expected frame for vector {name}"),
        }
    }

    fn hex(text: &str) -> Vec<u8> {
        assert!(text.len().is_multiple_of(2), "odd hex length: {text}");
        (0..text.len())
            .step_by(2)
            .map(|i| {
                text.get(i..i + 2)
                    .and_then(|pair| u8::from_str_radix(pair, 16).ok())
                    .unwrap_or_else(|| panic!("invalid hex: {text}"))
            })
            .collect()
    }

    #[test]
    fn valid_vectors_round_trip_byte_for_byte() {
        for (name, bytes) in VALID {
            let bytes = hex(bytes);
            let frame = expected(name);
            assert_eq!(encode(&frame).as_deref(), Ok(bytes.as_slice()), "{name}");
            assert_eq!(decode(&bytes), Ok(frame), "{name}");
        }
    }

    #[test]
    fn rejected_vectors_fail_with_the_agreed_error() {
        for (name, bytes, error) in REJECTED {
            assert_eq!(decode(&hex(bytes)), Err(error), "{name}");
        }
    }

    #[test]
    fn encode_refuses_frames_decode_would_reject() {
        let cases = [
            (frame("ping", 1, "", &[], 0), "unknown frame kind"),
            (frame("task", 0, TASK, &[], 0), "invalid frame id"),
            (
                frame("auth", 0, &KEY.to_uppercase(), &[], 1),
                "invalid frame text",
            ),
            (frame("ready", 0, "", &[], 8), "invalid frame scopes"),
            (frame("rfb", 1, "", &[], 0), "invalid frame data"),
            (frame("close", 1, "", &[1], 0), "invalid frame data"),
        ];
        for (frame, error) in cases {
            assert_eq!(encode(&frame), Err(error), "{frame:?}");
        }
    }

    #[test]
    fn rejects_oversized_input_before_parsing() {
        // 0xff bytes are not valid protobuf, so only the size check can
        // produce this error.
        assert_eq!(decode(&vec![0xff; MAX_FRAME + 1]), Err("frame too large"));
    }

    #[test]
    fn bounds_text_in_utf8_bytes_and_data_in_bytes() {
        let at_limit = frame("task", 1, &"a".repeat(MAX_TEXT), &[], 0);
        let bytes = encode(&at_limit).expect("text at the limit encodes");
        assert_eq!(decode(&bytes), Ok(at_limit));
        // Under the limit in characters, over it in bytes.
        let multibyte = frame("result", 1, &"\u{2615}".repeat(MAX_TEXT / 3 + 1), &[], 0);
        assert_eq!(encode(&multibyte), Err("invalid frame text"));
        assert_eq!(
            decode(&multibyte.encode_to_vec()),
            Err("invalid frame text")
        );

        let at_limit = frame("rfb", 1, "", &[0; MAX_DATA], 0);
        let bytes = encode(&at_limit).expect("data at the limit encodes");
        assert_eq!(decode(&bytes), Ok(at_limit));
        let over = frame("rfb", 1, "", &[0; MAX_DATA + 1], 0);
        assert_eq!(encode(&over), Err("invalid frame data"));
        assert_eq!(decode(&over.encode_to_vec()), Err("invalid frame data"));
    }

    #[test]
    fn largest_frames_fit_the_frame_limit() {
        // Fields no kind combines, each at its bound, with the longest kind
        // and varints: a strict upper bound on every valid frame.
        let largest = frame(
            "opened",
            u64::MAX,
            &"a".repeat(MAX_TEXT),
            &[0; MAX_DATA],
            u32::MAX,
        );
        assert!(largest.encoded_len() < MAX_FRAME);
    }

    #[test]
    fn debug_never_shows_keys_or_stream_bytes() {
        let shown = format!("{:?}", frame("auth", 0, KEY, b"secret", ALL));
        assert!(!shown.contains(KEY) && !shown.contains("secret"), "{shown}");
        assert!(shown.contains("text_len: 64"), "{shown}");
    }
}
