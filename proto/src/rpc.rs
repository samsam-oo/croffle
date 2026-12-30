//! Canonical, bounded app RPC codec. Request semantics belong to handlers.

use std::fmt;

use prost::Message;

use crate::v1::rpc_frame::Payload;
use crate::{WireError, check, is_name, v1, validate_authenticate, validate_event};

/// Maximum encoded RPC frame size, including protobuf field overhead.
pub const MAX_RPC_BYTES: usize = 65_536;

/// Original/text upload and original-file download bytes per credited range.
pub const RPC_CHUNK_BYTES: usize = 48 * 1024;

/// Decodes untrusted RPC bytes, rejecting oversized, malformed, unknown,
/// duplicated, reordered, or otherwise noncanonical encodings.
///
/// Validates reused authentication, event, and error fields, but not call ids,
/// deadlines, upload metadata, range lengths, or other handler semantics.
pub fn decode_rpc(bytes: &[u8]) -> Result<v1::RpcFrame, WireError> {
    if bytes.len() > MAX_RPC_BYTES {
        return Err(WireError::TooLarge { len: bytes.len() });
    }
    let frame = v1::RpcFrame::decode(bytes).map_err(WireError::Malformed)?;
    if frame.encoded_len() != bytes.len() || frame.encode_to_vec() != bytes {
        return Err(WireError::NonCanonical);
    }
    validate_rpc(&frame)?;
    Ok(frame)
}

/// Validates and encodes an RPC frame, enforcing the same size limit before
/// allocating the output buffer. See [`decode_rpc`] for validation scope.
pub fn encode_rpc(frame: &v1::RpcFrame) -> Result<Vec<u8>, WireError> {
    let len = frame.encoded_len();
    if len > MAX_RPC_BYTES {
        return Err(WireError::TooLarge { len });
    }
    validate_rpc(frame)?;
    Ok(frame.encode_to_vec())
}

fn validate_rpc(frame: &v1::RpcFrame) -> Result<(), WireError> {
    match &frame.payload {
        None => Err(WireError::MissingPayload),
        Some(Payload::Authenticate(auth)) => validate_authenticate(auth),
        Some(Payload::Event(event)) => validate_event(event),
        Some(Payload::Error(error)) => check(is_name(&error.code), "code"),
        Some(_) => Ok(()),
    }
}

// Never recurse into a payload: events contain private text, file metadata
// contains private names, and authentication/transfer messages contain secrets.
impl fmt::Debug for v1::RpcFrame {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let kind = self.payload.as_ref().map(|payload| match payload {
            Payload::Authenticate(_) => "authenticate",
            Payload::Ready(_) => "ready",
            Payload::Ping(_) => "ping",
            Payload::Cancel(_) => "cancel",
            Payload::Error(_) => "error",
            Payload::Subscribe(_) => "subscribe",
            Payload::Event(_) => "event",
            Payload::Subscribed(_) => "subscribed",
            Payload::MarkRead(_) => "mark_read",
            Payload::Ok(_) => "ok",
            Payload::Upload(_) => "upload",
            Payload::Chunk(_) => "chunk",
            Payload::Credit(_) => "credit",
            Payload::Uploaded(_) => "uploaded",
            Payload::ListFiles(_) => "list_files",
            Payload::Files(_) => "files",
            Payload::Download(_) => "download",
            Payload::Data(_) => "data",
        });
        f.debug_struct("RpcFrame")
            .field("id", &self.id)
            .field("timeout_ms", &self.timeout_ms)
            .field("kind", &kind)
            .finish()
    }
}

impl fmt::Debug for v1::Authenticate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Authenticate")
            .field("key_len", &self.key.len())
            .field("cursor", &self.cursor)
            .finish()
    }
}

impl fmt::Debug for v1::RpcUpload {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RpcUpload")
            .field("token_len", &self.token.len())
            .field("name_len", &self.name.len())
            .field("kind_len", &self.kind.len())
            .field("size", &self.size)
            .field("text_size", &self.text_size)
            .field("truncated", &self.truncated)
            .finish()
    }
}

impl fmt::Debug for v1::RpcChunk {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RpcChunk")
            .field("offset", &self.offset)
            .field("data_len", &self.data.len())
            .finish()
    }
}

impl fmt::Debug for v1::RpcData {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RpcData")
            .field("offset", &self.offset)
            .field("size", &self.size)
            .field("data_len", &self.data.len())
            .finish()
    }
}
