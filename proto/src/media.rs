//! Canonical credential-bearing opening frame for the separate media socket.

use std::fmt;

use prost::Message;

use crate::v1::rpc_media_open::Stream;
use crate::{WireError, check, is_key, v1};

/// Maximum encoded media opening frame, including all protobuf overhead.
pub const MAX_MEDIA_BYTES: usize = 65_536;

/// Decodes a media opening frame. Unknown/duplicate/reordered fields and
/// noncanonical defaults are rejected; credentials are never logged.
pub fn decode_media(bytes: &[u8]) -> Result<v1::RpcMediaOpen, WireError> {
    if bytes.len() > MAX_MEDIA_BYTES {
        return Err(WireError::TooLarge { len: bytes.len() });
    }
    let open = v1::RpcMediaOpen::decode(bytes).map_err(WireError::Malformed)?;
    if open.encoded_len() != bytes.len() || open.encode_to_vec() != bytes {
        return Err(WireError::NonCanonical);
    }
    validate(&open)?;
    Ok(open)
}

/// Validates and encodes the media opening frame with the same wire rules.
pub fn encode_media(open: &v1::RpcMediaOpen) -> Result<Vec<u8>, WireError> {
    let len = open.encoded_len();
    if len > MAX_MEDIA_BYTES {
        return Err(WireError::TooLarge { len });
    }
    validate(open)?;
    Ok(open.encode_to_vec())
}

fn validate(open: &v1::RpcMediaOpen) -> Result<(), WireError> {
    check(is_key(&open.key), "key")?;
    match open.stream.as_ref().ok_or(WireError::MissingPayload)? {
        Stream::Screen(id) => check(*id > 0, "screen"),
        Stream::Screenshots(id) => check(*id > 0, "screenshots"),
        Stream::Browser(browser) => {
            check(browser.bot > 0, "bot")?;
            check(browser.node >= 0, "node")
        }
    }
}

impl fmt::Debug for v1::RpcMediaOpen {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let kind = self.stream.as_ref().map(|stream| match stream {
            Stream::Screen(_) => "screen",
            Stream::Screenshots(_) => "screenshots",
            Stream::Browser(_) => "browser",
        });
        f.debug_struct("RpcMediaOpen")
            .field("key_len", &self.key.len())
            .field("kind", &kind)
            .finish()
    }
}
