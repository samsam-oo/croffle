//! Canonical, bounded app RPC codec. Request semantics belong to handlers.

use std::fmt;

use prost::Message;

use crate::v1::rpc_frame::Payload;
use crate::{
    WireError, check, is_name, v1, validate_authenticate, validate_event, validate_send_chat,
};

/// Maximum encoded RPC frame size, including protobuf field overhead.
pub const MAX_RPC_BYTES: usize = 65_536;

/// Original/text upload and original-file download bytes per credited range.
pub const RPC_CHUNK_BYTES: usize = 48 * 1024;

/// Maximum assembled RpcInvoke body, before domain-specific limits.
pub const MAX_RPC_ARGUMENT_BYTES: usize = 64 * 1024 * 1024;

/// Maximum assembled RpcReply body, before domain-specific limits.
pub const MAX_RPC_REPLY_BYTES: usize = 128 * 1024 * 1024;

/// Decodes untrusted RPC bytes, rejecting oversized, malformed, unknown,
/// duplicated, reordered, or otherwise noncanonical encodings.
///
/// Validates stateless id/deadline rules and domain-transfer framing, plus
/// reused authentication, chat, decision, event and error fields. Increasing
/// ids, matching calls, credited ranges and consistent multipart metadata
/// remain connection state; domain authorization belongs to handlers.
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
    let payload = frame.payload.as_ref().ok_or(WireError::MissingPayload)?;
    match payload {
        Payload::Authenticate(_) | Payload::Ready(_) | Payload::Ping(_) => {
            check(frame.id == 0, "id")?;
            check(frame.timeout_ms == 0, "timeout_ms")?;
        }
        Payload::Error(_) => check(frame.timeout_ms == 0, "timeout_ms")?,
        Payload::Subscribe(_)
        | Payload::MarkRead(_)
        | Payload::Upload(_)
        | Payload::ListFiles(_)
        | Payload::Download(_)
        | Payload::Invoke(_)
        | Payload::SendChat(_)
        | Payload::Decide(_) => {
            check(frame.id != 0, "id")?;
            check((1..=180_000).contains(&frame.timeout_ms), "timeout_ms")?;
        }
        _ => {
            check(frame.id != 0, "id")?;
            check(frame.timeout_ms == 0, "timeout_ms")?;
        }
    }
    match payload {
        Payload::Authenticate(auth) => {
            validate_authenticate(auth)?;
            check(auth.cursor == 0, "cursor")
        }
        Payload::Ready(ready) => check(ready.device_id > 0, "device_id"),
        Payload::Subscribe(subscribe) => check(subscribe.after >= 0, "after"),
        Payload::Subscribed(subscribed) => {
            check(subscribed.through >= 0, "through")?;
            if let Some(ready) = &subscribed.ready {
                check(ready.device_id > 0, "device_id")?;
                check(ready.cursor >= 0, "cursor")?;
            }
            Ok(())
        }
        Payload::SendChat(send) => validate_send_chat(send),
        Payload::Decide(decide) => check(decide.approval_id > 0, "approval_id"),
        Payload::Event(event) => validate_event(event),
        Payload::Error(error) => check(is_name(&error.code), "code"),
        Payload::Invoke(invoke) => {
            method(invoke.method)?;
            check(invoke.size as usize <= MAX_RPC_ARGUMENT_BYTES, "size")?;
            let expected = if invoke.size as usize <= RPC_CHUNK_BYTES {
                invoke.size as usize
            } else {
                0
            };
            check(invoke.data.len() == expected, "data")?;
            check(invoke.target >= 0, "target")?;
            check(invoke.port <= u16::MAX.into(), "port")?;
            metadata(&invoke.etag, &invoke.mime, &invoke.cookie)
        }
        Payload::Reply(reply) => {
            check((100..=599).contains(&reply.status), "status")?;
            check(reply.size as usize <= MAX_RPC_REPLY_BYTES, "size")?;
            check(reply.offset <= reply.size, "offset")?;
            check(reply.size == 0 || reply.offset < reply.size, "offset")?;
            check(
                reply.data.len() == ((reply.size - reply.offset) as usize).min(RPC_CHUNK_BYTES),
                "data",
            )?;
            check(
                reply.status != 304 || (reply.size == 0 && reply.offset == 0),
                "size",
            )?;
            metadata(&reply.etag, &reply.mime, &reply.cookie)
        }
        Payload::RoomSignal(signal) => check(!signal.json.is_empty(), "json"),
        Payload::Changed(changed) => {
            check(
                changed.methods.len() <= v1::RpcMethod::SecurityNotificationsSet as usize,
                "methods",
            )?;
            for (index, &value) in changed.methods.iter().enumerate() {
                method(value)?;
                check(!changed.methods[..index].contains(&value), "methods")?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

fn method(value: i32) -> Result<(), WireError> {
    check(
        v1::RpcMethod::try_from(value).is_ok_and(|method| method != v1::RpcMethod::Unspecified),
        "method",
    )
}

fn metadata(etag: &str, mime: &str, cookie: &str) -> Result<(), WireError> {
    // Header-like metadata is explicit and cannot inject another header.
    check(header(etag, 4096), "etag")?;
    check(header(mime, 128), "mime")?;
    check(header(cookie, 4096), "cookie")
}

fn header(value: &str, max: usize) -> bool {
    value.len() <= max && value.bytes().all(|byte| (0x20..=0x7e).contains(&byte))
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
            Payload::Invoke(_) => "invoke",
            Payload::Reply(_) => "reply",
            Payload::SendChat(_) => "send_chat",
            Payload::Decide(_) => "decide",
            Payload::Changed(_) => "changed",
            Payload::RoomSignal(_) => "room_signal",
        });
        f.debug_struct("RpcFrame")
            .field("id", &self.id)
            .field("timeout_ms", &self.timeout_ms)
            .field("kind", &kind)
            .finish()
    }
}

impl fmt::Debug for Payload {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Authenticate(_) => "Authenticate { .. }",
            Self::Ready(_) => "RpcReady { .. }",
            Self::Ping(_) => "Ping { .. }",
            Self::Cancel(_) => "RpcCancel { .. }",
            Self::Error(_) => "Error { .. }",
            Self::Subscribe(_) => "RpcSubscribe { .. }",
            Self::Event(_) => "Event { .. }",
            Self::Subscribed(_) => "RpcSubscribed { .. }",
            Self::MarkRead(_) => "RpcMarkRead { .. }",
            Self::Ok(_) => "RpcOk { .. }",
            Self::Upload(_) => "RpcUpload { .. }",
            Self::Chunk(_) => "RpcChunk { .. }",
            Self::Credit(_) => "RpcCredit { .. }",
            Self::Uploaded(_) => "RpcUploaded { .. }",
            Self::ListFiles(_) => "RpcListFiles { .. }",
            Self::Files(_) => "RpcFiles { .. }",
            Self::Download(_) => "RpcDownload { .. }",
            Self::Data(_) => "RpcData { .. }",
            Self::Invoke(_) => "RpcInvoke { .. }",
            Self::Reply(_) => "RpcReply { .. }",
            Self::SendChat(_) => "SendChat { .. }",
            Self::Decide(_) => "Decide { .. }",
            Self::Changed(_) => "RpcChanged { .. }",
            Self::RoomSignal(_) => "RoomSignal { .. }",
        })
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

impl fmt::Debug for v1::RpcInvoke {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RpcInvoke")
            .field("method", &self.method)
            .field("size", &self.size)
            .field("data_len", &self.data.len())
            .finish()
    }
}

impl fmt::Debug for v1::RpcReply {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RpcReply")
            .field("status", &self.status)
            .field("size", &self.size)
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
