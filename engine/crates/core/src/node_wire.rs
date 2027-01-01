//! Node link frames exchanged with paired nodes over the `/node` WebSocket.
//!
//! The schema is `proto/croffle/v1/node.proto`; [`Frame`] is its generated
//! `NodeFrame`. The Apache-2.0 node implements the same contract
//! independently, and both sides test against identical byte vectors. One
//! binary WebSocket message carries one [`Frame`]. Untrusted bytes go through
//! [`decode`], which bounds the input before parsing, accepts only the
//! canonical encoding, and validates the frame. Outgoing frames go through
//! [`encode`], which applies the same rules so a node never receives a frame
//! it would reject.
//!
//! Kinds and their fields; every field a kind does not list must be zero or
//! empty:
//!
//! - `auth`, node to engine, first frame: `text` is the node key, 64
//!   lowercase hexadecimal characters; `scopes` are the offered scopes;
//!   `hostname` is empty or the computer's host name (see [`is_hostname`]),
//!   sent only when the engine's upgrade response has [`HOSTNAME_HEADER`].
//! - `ready`, engine to node: `scopes` are the granted scopes, zero while the
//!   node waits for approval.
//! - `update` to a node and `update_status` from it: 1 to 4096 bytes
//!   of JSON `text` after `ready` with [`UPDATE_HEADER`].
//! - `task`, engine to node: positive `id` equal to the numeric JSON-RPC id;
//!   `text` is one MCP JSON-RPC request of 1 to [`MAX_TEXT`] UTF-8 bytes.
//! - `result`, node to engine: the task `id`; `text` is the JSON-RPC response
//!   of 1 to [`MAX_TEXT`] UTF-8 bytes; `data` is empty or one PNG or JPEG
//!   image of at most [`MAX_IMAGE`] bytes that [`image_mime`] recognizes, the
//!   capture a screen observation or browser view returns beside its text.
//! - `file_result`, node to engine: a file-read task's JSON-RPC response in
//!   `text` and up to [`MAX_FILE_DATA`] raw bytes in `data`; only the
//!   dedicated file-read tool may use this kind.
//! - `mcp_result`, node to engine: like `result` without an image, `text` of
//!   1 to [`MAX_MCP_RESULT`] UTF-8 bytes. Only the final reply of an MCP
//!   server that is too large for a `result` travels as one.
//! - `vault_catalog`: node to engine on HTTPS links with [`VAULT_HEADER`]
//!   and effective MCP. `data` contains only provider schemas.
//! - `vault`: engine to node, positive `id`, bounded private JSON in `data`.
//! - `vault_result`: the same `id` and one UTF-8 value in `data`, empty on
//!   failure, up to [`croffle_provider::MAX_LOGINS`] bytes. Neither direction uses tool messages or JSON-RPC.
//! - `open` (engine to node), `opened` (node to engine), and `close` (either
//!   way): positive screen stream `id`.
//! - `rfb`, either way: positive stream `id`; `data` is 1 to [`MAX_DATA`]
//!   stream bytes.
//!
//! Scopes are a bitmask of [`SHELL`], [`FILES`], [`SCREEN`], [`BROWSER`], and
//! [`MCP`]. A node offers [`MCP`] only when the engine's upgrade response has
//! [`MCP_HEADER`]. Keepalive uses WebSocket ping and pong, not frames.

use std::fmt;

use prost::Message;

pub use croffle_proto::v1::NodeFrame as Frame;

/// What an agent tool call answered: the tool's text (prefixed with
/// `error: ` when the tool failed) and its images in order. Only an
/// observation's images are screen or browser captures; other images are
/// private tool results, such as answer photos. `Debug` shows sizes only.
#[derive(Clone, PartialEq, Eq)]
pub struct ToolOutput {
    pub text: String,
    pub images: Vec<Image>,
    /// Whether this answers a screen observation or a browser action. Its
    /// text is for the agent only. An image the agent gets is also shown to
    /// the devices that have the chat open at that moment, never stored
    /// (see `screenshots.rs`).
    pub observation: bool,
}

/// A PNG or JPEG image returned to the agent by a tool.
#[derive(Clone, PartialEq, Eq)]
pub struct Image {
    /// `image/png` or `image/jpeg`, from the image bytes.
    pub mime: &'static str,
    /// The image bytes in standard base64.
    pub data: String,
}

impl From<String> for ToolOutput {
    fn from(text: String) -> Self {
        Self {
            text,
            images: Vec::new(),
            observation: false,
        }
    }
}

impl fmt::Debug for ToolOutput {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ToolOutput")
            .field("text_len", &self.text.len())
            .field("images", &self.images)
            .field("observation", &self.observation)
            .finish()
    }
}

impl fmt::Debug for Image {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Image")
            .field("mime", &self.mime)
            .field("data_len", &self.data.len())
            .finish()
    }
}

/// Scope bit: run shell commands in the node root.
pub const SHELL: u32 = 1;
/// Scope bit: read and write files in the node root.
pub const FILES: u32 = 2;
/// Scope bit: screen stream and computer-use actions.
pub const SCREEN: u32 = 4;
/// Scope bit: the bots' own browsers.
pub const BROWSER: u32 = 8;
/// Scope bit: the MCP servers the node reaches for the engine.
pub const MCP: u32 = 16;
/// Every scope bit this version knows.
pub const ALL: u32 = SHELL | FILES | SCREEN | BROWSER | MCP;
/// Largest `result` image, in bytes.
pub const MAX_IMAGE: usize = 4 * 1024 * 1024;
/// Largest file chunk carried by a dedicated `file_result` frame.
pub const MAX_FILE_DATA: usize = 512 * 1024;
/// Largest encoded frame accepted, in bytes. Every valid frame is smaller.
pub const MAX_FRAME: usize = MAX_IMAGE + 131_072;
/// Largest `task` or `result` text, in UTF-8 bytes.
pub const MAX_TEXT: usize = 32_768;
/// Largest private provider request, including its serialized credentials.
pub const MAX_VAULT_REQUEST: usize = 120 * 1024;
/// Largest `mcp_result` text, in UTF-8 bytes: 1 MiB of the MCP server's
/// result and its JSON-RPC envelope.
pub const MAX_MCP_RESULT: usize = 1024 * 1024 + 1024;
/// Largest `rfb` payload, in bytes.
pub const MAX_DATA: usize = 65_536;
/// Largest `auth` host name, in UTF-8 bytes.
pub const MAX_HOSTNAME: usize = 255;
/// Header of the engine's upgrade response, with any value, that says it
/// takes a `hostname` in `auth`. Nodes leave the field out without it, since
/// engines from before it refuse the frame.
pub const HOSTNAME_HEADER: &str = "x-croffle-node-hostname";
/// Header of the engine's upgrade response, with any value, that says it
/// knows [`MCP`]. Nodes leave the bit out of `auth` without it, since
/// engines from before it refuse the frame.
pub const MCP_HEADER: &str = "x-croffle-node-mcp";
/// Enables provider discovery after `ready` over a trusted HTTPS proxy.
pub const VAULT_HEADER: &str = "x-croffle-node-vault";
/// Enables dedicated update/status frames after authenticated `ready`.
pub const UPDATE_HEADER: &str = "x-croffle-node-update";

/// Length of the `auth` node key in hexadecimal characters.
const KEY_LEN: usize = 64;

/// The PNG file signature.
const PNG_SIGNATURE: [u8; 8] = *b"\x89PNG\r\n\x1a\n";
/// Length and type of the `IHDR` chunk that opens every PNG.
const PNG_IHDR: [u8; 8] = *b"\0\0\0\x0dIHDR";
/// Bytes of the `IHDR` chunk: length, type, 13 bytes of data, CRC.
const PNG_IHDR_LEN: usize = 25;
/// The `IEND` chunk that closes every PNG: length, type, and its fixed CRC.
const PNG_IEND: [u8; 12] = *b"\0\0\0\0IEND\xae\x42\x60\x82";
/// JPEG start of image followed by the first marker's prefix.
const JPEG_SOI: [u8; 3] = [0xff, 0xd8, 0xff];
/// JPEG end of image.
const JPEG_EOI: [u8; 2] = [0xff, 0xd9];

/// Decodes and validates a frame received from a node.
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

/// The MIME type of an image a `result` frame may carry: `image/png` or
/// `image/jpeg`, inferred from the bytes alone.
///
/// The image must be 1 to [`MAX_IMAGE`] bytes and start and end as its
/// format requires: a PNG opens with the signature and an `IHDR` chunk of
/// nonzero width and height and closes with `IEND`; a JPEG opens with start
/// of image and a marker and closes with end of image. Chunk CRCs and the
/// image content are not checked. Anything else is `None`.
pub fn image_mime(data: &[u8]) -> Option<&'static str> {
    if data.len() > MAX_IMAGE {
        return None;
    }
    if let Some(body) = data.strip_prefix(&PNG_SIGNATURE) {
        let ihdr = body.get(..PNG_IHDR_LEN)?;
        let (width, height) = (ihdr.get(8..12)?, ihdr.get(12..16)?);
        let valid = ihdr.starts_with(&PNG_IHDR)
            && width != [0; 4]
            && height != [0; 4]
            && body.len() >= PNG_IHDR_LEN + PNG_IEND.len()
            && body.ends_with(&PNG_IEND);
        return valid.then_some("image/png");
    }
    if let Some(body) = data.strip_prefix(&JPEG_SOI) {
        // A marker code, neither fill, a second start, nor the end, must
        // follow start of image.
        let valid = matches!(body.first(), Some(0xc0..=0xd7 | 0xda..=0xfe))
            && body.len() > JPEG_EOI.len()
            && body.ends_with(&JPEG_EOI);
        return valid.then_some("image/jpeg");
    }
    None
}

/// Whether `name` is a host name an `auth` frame may carry: 1 to
/// [`MAX_HOSTNAME`] bytes of letters and digits of any script, `-`, `_`, and
/// `.`.
pub fn is_hostname(name: &str) -> bool {
    (1..=MAX_HOSTNAME).contains(&name.len())
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

/// Checks the per-kind field rules in the order id, text, data, scopes,
/// hostname.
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
        "task" => (
            frame.id > 0,
            (1..=MAX_TEXT).contains(&text),
            data == 0,
            frame.scopes == 0,
        ),
        "result" => (
            frame.id > 0,
            (1..=MAX_TEXT).contains(&text),
            data == 0 || image_mime(&frame.data).is_some(),
            frame.scopes == 0,
        ),
        "file_result" => (
            frame.id > 0,
            (1..=MAX_TEXT).contains(&text),
            data <= MAX_FILE_DATA,
            frame.scopes == 0,
        ),
        "mcp_result" => (
            frame.id > 0,
            (1..=MAX_MCP_RESULT).contains(&text),
            data == 0,
            frame.scopes == 0,
        ),
        "vault_catalog" => (
            frame.id == 0,
            text == 0,
            (1..=MAX_TEXT).contains(&data),
            frame.scopes == 0,
        ),
        "vault" => (
            frame.id > 0,
            text == 0,
            (1..=MAX_VAULT_REQUEST).contains(&data),
            frame.scopes == 0,
        ),
        "vault_result" => (
            frame.id > 0,
            text == 0,
            data <= croffle_provider::MAX_LOGINS,
            frame.scopes == 0,
        ),
        "update" | "update_status" => (
            frame.id == 0,
            (1..=4096).contains(&text),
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
    check(scopes, "invalid frame scopes")?;
    check(
        frame.hostname.is_empty() || (frame.kind == "auth" && is_hostname(&frame.hostname)),
        "invalid frame hostname",
    )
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

    // Cross-implementation vectors. The node's link codec keeps an identical,
    // independently maintained copy of these tables; both sides
    // must encode the named frames to exactly these bytes and reject the
    // rejected vectors with exactly these errors.

    const KEY: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    const TASK: &str = r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#;
    const RESULT: &str = r#"{"jsonrpc":"2.0","id":1,"result":{"tools":[]}}"#;
    // A 1x1 grayscale PNG.
    const PNG: &str = "89504e470d0a1a0a0000000d49484452000000010000000108000000003a7e9b550000000a4944415478da6360000000020001e527defc0000000049454e44ae426082";

    const VALID: [(&str, &str); 18] = [
        ("vault_catalog", "0a0d7661756c745f636174616c6f6722025b5d"),
        ("vault", "0a057661756c74100122027b7d"),
        ("vault_result", "0a0c7661756c745f726573756c741001220178"),
        (
            "auth",
            "0a04617574681a40303132333435363738396162636465663031323334353637383961626364656630313233343536373839616263646566303132333435363738396162636465662807",
        ),
        (
            "auth-no-scopes",
            "0a04617574681a4030313233343536373839616263646566303132333435363738396162636465663031323334353637383961626364656630313233343536373839616263646566",
        ),
        (
            "auth-hostname",
            "0a04617574681a40303132333435363738396162636465663031323334353637383961626364656630313233343536373839616263646566303132333435363738396162636465662807321073747564696f2d6d61632e6c6f63616c",
        ),
        ("ready", "0a0572656164792803"),
        ("ready-browser", "0a0572656164792808"),
        ("ready-mcp", "0a0572656164792810"),
        ("ready-pending", "0a057265616479"),
        (
            "task",
            "0a047461736b10011a2e7b226a736f6e727063223a22322e30222c226964223a312c226d6574686f64223a22746f6f6c732f6c697374227d",
        ),
        (
            "result",
            "0a06726573756c7410011a2e7b226a736f6e727063223a22322e30222c226964223a312c22726573756c74223a7b22746f6f6c73223a5b5d7d7d",
        ),
        (
            "result-image",
            "0a06726573756c7410011a2e7b226a736f6e727063223a22322e30222c226964223a312c22726573756c74223a7b22746f6f6c73223a5b5d7d7d224389504e470d0a1a0a0000000d49484452000000010000000108000000003a7e9b550000000a4944415478da6360000000020001e527defc0000000049454e44ae426082",
        ),
        (
            "mcp-result",
            "0a0a6d63705f726573756c7410011a2e7b226a736f6e727063223a22322e30222c226964223a312c22726573756c74223a7b22746f6f6c73223a5b5d7d7d",
        ),
        ("open", "0a046f70656e10ac02"),
        ("opened", "0a066f70656e656410ac02"),
        ("close-max-id", "0a05636c6f736510ffffffffffffffffff01"),
        ("rfb", "0a0372666210ac02220c524642203030332e3030380a"),
    ];

    const REJECTED: [(&str, &str, &str); 36] = [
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
            "0a046f70656e10ac023800",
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
            "result-not-image",
            "0a06726573756c7410011a2e7b226a736f6e727063223a22322e30222c226964223a312c22726573756c74223a7b22746f6f6c73223a5b5d7d7d220178",
            "invalid frame data",
        ),
        (
            "result-image-no-iend",
            "0a06726573756c7410011a2e7b226a736f6e727063223a22322e30222c226964223a312c22726573756c74223a7b22746f6f6c73223a5b5d7d7d223789504e470d0a1a0a0000000d49484452000000010000000108000000003a7e9b550000000a4944415478da6360000000020001e527defc",
            "invalid frame data",
        ),
        (
            "result-image-no-text",
            "0a06726573756c741001224389504e470d0a1a0a0000000d49484452000000010000000108000000003a7e9b550000000a4944415478da6360000000020001e527defc0000000049454e44ae426082",
            "invalid frame text",
        ),
        (
            "task-image",
            "0a047461736b10011a2e7b226a736f6e727063223a22322e30222c226964223a312c226d6574686f64223a22746f6f6c732f6c697374227d224389504e470d0a1a0a0000000d49484452000000010000000108000000003a7e9b550000000a4944415478da6360000000020001e527defc0000000049454e44ae426082",
            "invalid frame data",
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
            "0a04617574681a40303132333435363738396162636465663031323334353637383961626364656630313233343536373839616263646566303132333435363738396162636465662820",
            "invalid frame scopes",
        ),
        (
            "auth-hostname-space",
            "0a04617574681a403031323334353637383961626364656630313233343536373839616263646566303132333435363738396162636465663031323334353637383961626364656628073203612062",
            "invalid frame hostname",
        ),
        (
            "ready-hostname",
            "0a057265616479320161",
            "invalid frame hostname",
        ),
        (
            "ready-unknown-scope",
            "0a0572656164792820",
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
        (
            "mcp-result-zero-id",
            "0a0a6d63705f726573756c741a2e7b226a736f6e727063223a22322e30222c226964223a312c22726573756c74223a7b22746f6f6c73223a5b5d7d7d",
            "invalid frame id",
        ),
        (
            "mcp-result-empty-text",
            "0a0a6d63705f726573756c741001",
            "invalid frame text",
        ),
        (
            "mcp-result-image",
            "0a0a6d63705f726573756c7410011a2e7b226a736f6e727063223a22322e30222c226964223a312c22726573756c74223a7b22746f6f6c73223a5b5d7d7d224389504e470d0a1a0a0000000d49484452000000010000000108000000003a7e9b550000000a4944415478da6360000000020001e527defc0000000049454e44ae426082",
            "invalid frame data",
        ),
        (
            "mcp-result-scopes",
            "0a0a6d63705f726573756c7410011a2e7b226a736f6e727063223a22322e30222c226964223a312c22726573756c74223a7b22746f6f6c73223a5b5d7d7d2810",
            "invalid frame scopes",
        ),
        ("rfb-empty", "0a037266621001", "invalid frame data"),
        ("rfb-zero-id", "0a03726662220178", "invalid frame id"),
    ];

    const IMAGES: [(&str, &str, Option<&str>); 13] = [
        ("png", PNG, Some("image/png")),
        (
            "jpeg",
            "ffd8ffe000104a46494600010100000100010000ffd9",
            Some("image/jpeg"),
        ),
        ("jpeg-shortest", "ffd8ffe0ffd9", Some("image/jpeg")),
        ("empty", "", None),
        ("png-signature-only", "89504e470d0a1a0a", None),
        (
            "png-no-ihdr",
            "89504e470d0a1a0a0000000049454e44ae426082",
            None,
        ),
        (
            "png-zero-width",
            "89504e470d0a1a0a0000000d49484452000000000000000108000000003a7e9b550000000a4944415478da6360000000020001e527defc0000000049454e44ae426082",
            None,
        ),
        (
            "png-no-iend",
            "89504e470d0a1a0a0000000d49484452000000010000000108000000003a7e9b550000000a4944415478da6360000000020001e527defc",
            None,
        ),
        (
            "png-trailing-byte",
            "89504e470d0a1a0a0000000d49484452000000010000000108000000003a7e9b550000000a4944415478da6360000000020001e527defc0000000049454e44ae42608200",
            None,
        ),
        ("jpeg-soi-eoi", "ffd8ffd9", None),
        ("jpeg-fill-after-soi", "ffd8ff00ffd9", None),
        ("jpeg-no-eoi", "ffd8ffe000104a464946000101", None),
        ("gif", "4749463839610100010000003b", None),
    ];

    #[test]
    fn file_result_bounds_binary_data_without_image_validation() {
        let text = r#"{"jsonrpc":"2.0","id":1,"result":{"content":[],"isError":false}}"#;
        let file_frame = frame("file_result", 1, text, &vec![0xff; MAX_FILE_DATA], 0);
        assert_eq!(
            decode(&encode(&file_frame).expect("encode")).expect("decode"),
            file_frame
        );
        let oversized = frame("file_result", 1, text, &vec![0; MAX_FILE_DATA + 1], 0);
        assert_eq!(encode(&oversized), Err("invalid frame data"));
    }

    fn frame(kind: &str, id: u64, text: &str, data: &[u8], scopes: u32) -> Frame {
        Frame {
            kind: kind.to_owned(),
            id,
            text: text.to_owned(),
            data: data.to_vec(),
            scopes,
            hostname: String::new(),
        }
    }

    fn expected(name: &str) -> Frame {
        match name {
            "auth" => frame("auth", 0, KEY, &[], SHELL | FILES | SCREEN),
            "auth-no-scopes" => frame("auth", 0, KEY, &[], 0),
            "auth-hostname" => Frame {
                hostname: "studio-mac.local".to_owned(),
                ..frame("auth", 0, KEY, &[], SHELL | FILES | SCREEN)
            },
            "ready" => frame("ready", 0, "", &[], SHELL | FILES),
            "ready-pending" => frame("ready", 0, "", &[], 0),
            "ready-browser" => frame("ready", 0, "", &[], BROWSER),
            "ready-mcp" => frame("ready", 0, "", &[], MCP),
            "task" => frame("task", 1, TASK, &[], 0),
            "result" => frame("result", 1, RESULT, &[], 0),
            "result-image" => frame("result", 1, RESULT, &hex(PNG), 0),
            "mcp-result" => frame("mcp_result", 1, RESULT, &[], 0),
            "open" => frame("open", 300, "", &[], 0),
            "opened" => frame("opened", 300, "", &[], 0),
            "close-max-id" => frame("close", u64::MAX, "", &[], 0),
            "rfb" => frame("rfb", 300, "", b"RFB 003.008\n", 0),
            "vault_catalog" => frame("vault_catalog", 0, "", b"[]", 0),
            "vault" => frame("vault", 1, "", b"{}", 0),
            "vault_result" => frame("vault_result", 1, "", b"x", 0),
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

    /// A PNG of `len` bytes: the fixture's signature and `IHDR`, zeros,
    /// then `IEND`.
    fn png(len: usize) -> Vec<u8> {
        let mut png = hex(PNG);
        png.truncate(8 + 25);
        png.resize(len - 12, 0);
        png.extend_from_slice(b"\0\0\0\0IEND\xae\x42\x60\x82");
        png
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
    fn image_vectors_have_the_agreed_mime() {
        for (name, bytes, mime) in IMAGES {
            assert_eq!(image_mime(&hex(bytes)), mime, "{name}");
        }
    }

    #[test]
    fn update_control_frames_are_bounded_and_cannot_carry_tasks_or_bytes() {
        for kind in ["update", "update_status"] {
            let valid = frame(kind, 0, &"x".repeat(4096), &[], 0);
            assert_eq!(
                decode(&encode(&valid).expect("encode")).expect("decode"),
                valid
            );
            for bad in [
                frame(kind, 0, "", &[], 0),
                frame(kind, 0, &"x".repeat(4097), &[], 0),
                frame(kind, 1, "{}", &[], 0),
                frame(kind, 0, "{}", &[1], 0),
                frame(kind, 0, "{}", &[], SHELL),
            ] {
                assert!(encode(&bad).is_err());
            }
        }
    }

    #[test]
    fn bounds_result_images_in_bytes() {
        let at_limit = frame("result", 1, &"a".repeat(MAX_TEXT), &png(MAX_IMAGE), 0);
        let bytes = encode(&at_limit).expect("image at the limit encodes");
        assert!(bytes.len() <= MAX_FRAME);
        assert_eq!(decode(&bytes), Ok(at_limit));
        let over = frame("result", 1, RESULT, &png(MAX_IMAGE + 1), 0);
        assert_eq!(image_mime(&over.data), None);
        assert_eq!(encode(&over), Err("invalid frame data"));
        assert_eq!(decode(&over.encode_to_vec()), Err("invalid frame data"));
    }

    #[test]
    fn encode_refuses_frames_decode_would_reject() {
        let cases = [
            (frame("ping", 1, "", &[], 0), "unknown frame kind"),
            (frame("task", 0, TASK, &[], 0), "invalid frame id"),
            (frame("task", 1, TASK, b"{}", 0), "invalid frame data"),
            (frame("vault", 1, TASK, b"{}", 0), "invalid frame text"),
            (
                frame("vault_result", 1, RESULT, b"x", 0),
                "invalid frame text",
            ),
            (frame("vault_catalog", 1, "", b"[]", 0), "invalid frame id"),
            (
                frame("auth", 0, &KEY.to_uppercase(), &[], 1),
                "invalid frame text",
            ),
            (frame("ready", 0, "", &[], ALL + 1), "invalid frame scopes"),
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

        let at_limit = frame("mcp_result", 1, &"a".repeat(MAX_MCP_RESULT), &[], 0);
        let bytes = encode(&at_limit).expect("MCP result at the limit encodes");
        assert_eq!(decode(&bytes), Ok(at_limit));
        let multibyte = "\u{2615}".repeat(MAX_MCP_RESULT / 3 + 1);
        let over = frame("mcp_result", 1, &multibyte, &[], 0);
        assert_eq!(encode(&over), Err("invalid frame text"));
        assert_eq!(decode(&over.encode_to_vec()), Err("invalid frame text"));

        let at_limit = frame("rfb", 1, "", &[0; MAX_DATA], 0);
        let bytes = encode(&at_limit).expect("data at the limit encodes");
        assert_eq!(decode(&bytes), Ok(at_limit));
        let over = frame("rfb", 1, "", &[0; MAX_DATA + 1], 0);
        assert_eq!(encode(&over), Err("invalid frame data"));
        assert_eq!(decode(&over.encode_to_vec()), Err("invalid frame data"));
    }

    #[test]
    fn host_names_are_bounded_and_plain() {
        let longest = "a".repeat(MAX_HOSTNAME);
        for name in [
            "studio-mac.local",
            "build1.example.com",
            "DESKTOP_7",
            "거실-pc",
            longest.as_str(),
        ] {
            assert!(is_hostname(name), "{name}");
        }
        let long = "a".repeat(MAX_HOSTNAME + 1);
        // Under the limit in characters, over it in bytes.
        let multibyte = "가".repeat(MAX_HOSTNAME / 3 + 1);
        for name in ["", "my mac", "a\nb", "a\u{202e}b", &long, &multibyte] {
            assert!(!is_hostname(name), "{name:?}");
        }
    }

    #[test]
    fn largest_frames_fit_the_frame_limit() {
        // Fields no kind combines, each at its bound (data at MAX_IMAGE, the
        // larger data bound), with the longest kind and varints: a strict
        // upper bound on every valid frame. Only `mcp_result` has a longer
        // text, and it carries no data.
        for (text, data) in [(MAX_TEXT, MAX_IMAGE), (MAX_MCP_RESULT, 0)] {
            let largest = Frame {
                hostname: "a".repeat(MAX_HOSTNAME),
                ..frame(
                    "mcp_result",
                    u64::MAX,
                    &"a".repeat(text),
                    &vec![0; data],
                    u32::MAX,
                )
            };
            assert!(largest.encoded_len() < MAX_FRAME);
        }
    }

    #[test]
    fn debug_never_shows_keys_or_stream_bytes() {
        let shown = format!("{:?}", frame("auth", 0, KEY, b"secret", ALL));
        assert!(!shown.contains(KEY) && !shown.contains("secret"), "{shown}");
        assert!(shown.contains("text_len: 64"), "{shown}");
    }
}
