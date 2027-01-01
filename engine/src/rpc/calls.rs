//! Independently polled calls. Dropping a call drops its database futures,
//! partial upload and aggregate permit. Accepted chat/approval actions retain
//! their existing domain lifetime independently of the transport wait.

use croffle_proto::RPC_CHUNK_BYTES;
use croffle_proto::v1;
use croffle_proto::v1::rpc_frame::Payload;
use tokio::sync::{Semaphore, mpsc};
use tokio::time::{self, Instant};

use super::{Origin, Outcome, Replies, Session, domain, log};
use crate::Fault;
use crate::auth::Kind;
use crate::http::AppState;
use crate::people::files::bring;

const MAX_ARGUMENT_BYTES: usize = 64 * 1024 * 1024;
const MAX_REPLY_BYTES: usize = 128 * 1024 * 1024;
static ARGUMENTS: Semaphore = Semaphore::const_new(128 * 1024 * 1024);
static REPLIES: Semaphore = Semaphore::const_new(256 * 1024 * 1024);

pub(super) async fn run(
    session: Session,
    payload: Payload,
    deadline: Instant,
    replies: Replies,
    chunks: Option<mpsc::Receiver<v1::RpcChunk>>,
) -> Outcome {
    let Session {
        state,
        device,
        origin,
        actions,
        revocations,
    } = session;
    if let Payload::Subscribe(subscribe) = payload {
        return log::subscribe(&state, device, subscribe, deadline, &replies, &actions).await;
    }
    time::timeout_at(deadline, async {
        // Reserve action order before any asynchronous authentication check;
        // the action runner rechecks authority before releasing domain work.
        if matches!(&payload, Payload::SendChat(_) | Payload::Decide(_)) {
            let _delivery = match &payload {
                Payload::Decide(_) => state.chat.drain().continuation()?,
                _ => state.chat.drain().interactive()?,
            };
            let result = actions.run(&state, device, payload).await;
            let payload = match result {
                Ok(()) => Payload::Ok(v1::RpcOk {}),
                Err(fault) => super::error(fault.code()),
            };
            replies
                .send(payload)
                .await
                .map_err(|_| Fault::Unavailable)?;
            return Ok(None);
        }
        state.auth.check(device, Kind::Device).await?;
        let result = match payload {
            Payload::MarkRead(mark) => {
                crate::chat::read::rpc(&state, device, mark).await?;
                Payload::Ok(v1::RpcOk {})
            }
            Payload::ListFiles(list) => Payload::Files({
                let bring = bring(&state, list.cursor);
                crate::files::rpc::list(&state, list, bring).await?
            }),
            Payload::Download(download) => Payload::Data({
                let bring = bring(&state, download.cursor);
                crate::files::rpc::download(&state, download, bring).await?
            }),
            Payload::Invoke(meta) => {
                invoke(
                    &state,
                    device,
                    &origin,
                    meta,
                    &replies,
                    chunks,
                    &revocations,
                )
                .await?;
                return Ok(None);
            }
            Payload::Upload(meta) => {
                let mut upload = crate::files::rpc::Upload::new(&state, meta)?;
                let mut chunks = chunks.ok_or(Fault::Invalid)?;
                replies
                    .send(Payload::Credit(v1::RpcCredit { offset: 0 }))
                    .await
                    .map_err(|_| Fault::Unavailable)?;
                loop {
                    let chunk = chunks.recv().await.ok_or(Fault::Unavailable)?;
                    match upload.push(chunk)? {
                        Some(offset) => {
                            replies
                                .send(Payload::Credit(v1::RpcCredit { offset }))
                                .await
                                .map_err(|_| Fault::Unavailable)?;
                        }
                        None => break,
                    }
                }
                Payload::Uploaded(upload.finish(&state, device).await?)
            }
            _ => return Err(Fault::Invalid),
        };
        Ok(Some(result))
    })
    .await
    .map_err(|_| "timeout")?
    .map_err(Fault::code)
}

async fn invoke(
    state: &AppState,
    device: i64,
    origin: &Origin,
    mut meta: v1::RpcInvoke,
    replies: &Replies,
    chunks: Option<mpsc::Receiver<v1::RpcChunk>>,
    revocations: &std::sync::atomic::AtomicUsize,
) -> Result<(), Fault> {
    validate_arguments(meta.size as usize, &meta.data)?;
    let argument_permit = if meta.size as usize > RPC_CHUNK_BYTES {
        let workspace = state
            .rpc_arguments
            .try_acquire_many(meta.size)
            .map_err(|_| Fault::Limited)?;
        let global = ARGUMENTS
            .try_acquire_many(meta.size)
            .map_err(|_| Fault::Limited)?;
        Some((workspace, global))
    } else {
        None
    };
    let input = if meta.size as usize <= RPC_CHUNK_BYTES {
        std::mem::take(&mut meta.data)
    } else {
        let mut input = Arguments::new(meta.size as usize)?;
        let mut chunks = chunks.ok_or(Fault::Invalid)?;
        loop {
            replies
                .send(Payload::Credit(v1::RpcCredit {
                    offset: input.data.len() as u32,
                }))
                .await
                .map_err(|_| Fault::Unavailable)?;
            let chunk = chunks.recv().await.ok_or(Fault::Unavailable)?;
            if input.push(chunk)? {
                break;
            }
        }
        input.data
    };
    let self_revoke = meta.method == v1::RpcMethod::DeviceRevoke as i32 && meta.target == device;
    let _revocation = self_revoke.then(|| Revocation::new(revocations));
    let reply = domain::invoke(state, device, origin, meta, input).await?;
    drop(argument_permit);
    if self_revoke && (200..300).contains(&reply.status) {
        return replies.revoked().await.map_err(|_| Fault::Unavailable);
    }
    send_reply(reply, replies).await
}

/// Keep only the self-revocation receipt lane alive while that authenticated
/// mutation owns its cancellable deadline. Every other writer still rechecks.
struct Revocation<'a>(&'a std::sync::atomic::AtomicUsize);

impl<'a> Revocation<'a> {
    fn new(pending: &'a std::sync::atomic::AtomicUsize) -> Self {
        pending.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
        Self(pending)
    }
}

impl Drop for Revocation<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, std::sync::atomic::Ordering::AcqRel);
    }
}

fn validate_arguments(size: usize, data: &[u8]) -> Result<(), Fault> {
    if size > MAX_ARGUMENT_BYTES
        || if size <= RPC_CHUNK_BYTES {
            data.len() != size
        } else {
            !data.is_empty()
        }
    {
        return Err(Fault::Invalid);
    }
    Ok(())
}

struct Arguments {
    size: usize,
    data: Vec<u8>,
}

impl Arguments {
    fn new(size: usize) -> Result<Self, Fault> {
        if !(RPC_CHUNK_BYTES + 1..=MAX_ARGUMENT_BYTES).contains(&size) {
            return Err(Fault::Invalid);
        }
        let mut data = Vec::new();
        data.try_reserve_exact(size).map_err(|_| Fault::Limited)?;
        Ok(Self { size, data })
    }

    fn push(&mut self, chunk: v1::RpcChunk) -> Result<bool, Fault> {
        let offset = self.data.len();
        if offset == self.size
            || chunk.offset as usize != offset
            || chunk.data.len() != RPC_CHUNK_BYTES.min(self.size - offset)
        {
            return Err(Fault::Invalid);
        }
        self.data.extend_from_slice(&chunk.data);
        Ok(self.data.len() == self.size)
    }
}

async fn send_reply(mut reply: v1::RpcReply, replies: &Replies) -> Result<(), Fault> {
    let data = std::mem::take(&mut reply.data);
    if data.len() > MAX_REPLY_BYTES || reply.size as usize != data.len() || reply.offset != 0 {
        return Err(Fault::Unavailable);
    }
    let _permit = REPLIES
        .try_acquire_many(reply.size)
        .map_err(|_| Fault::Limited)?;
    if data.len() <= RPC_CHUNK_BYTES {
        reply.data = data;
        return replies
            .send(Payload::Reply(reply))
            .await
            .map_err(|_| Fault::Unavailable);
    }
    for (index, chunk) in data.chunks(RPC_CHUNK_BYTES).enumerate() {
        let mut frame = reply.clone();
        frame.offset = (index * RPC_CHUNK_BYTES) as u32;
        frame.data = chunk.to_vec();
        replies
            .send(Payload::Reply(frame))
            .await
            .map_err(|_| Fault::Unavailable)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inline_arguments_have_exact_size_and_chunked_arguments_have_no_inline_data() {
        assert!(validate_arguments(0, &[]).is_ok());
        assert!(validate_arguments(1, &[]).is_err());
        assert!(validate_arguments(RPC_CHUNK_BYTES, &vec![0; RPC_CHUNK_BYTES]).is_ok());
        assert!(validate_arguments(RPC_CHUNK_BYTES + 1, &[]).is_ok());
        assert!(validate_arguments(RPC_CHUNK_BYTES + 1, &[1]).is_err());
        assert!(validate_arguments(MAX_ARGUMENT_BYTES + 1, &[]).is_err());
    }

    #[test]
    fn argument_chunks_require_exact_offsets_and_lengths_including_final_chunk() {
        let mut input = Arguments::new(RPC_CHUNK_BYTES + 3).expect("bounded input");
        assert!(
            input
                .push(v1::RpcChunk {
                    offset: 1,
                    data: vec![0; RPC_CHUNK_BYTES]
                })
                .is_err()
        );
        assert!(
            input
                .push(v1::RpcChunk {
                    offset: 0,
                    data: vec![0; RPC_CHUNK_BYTES - 1]
                })
                .is_err()
        );
        assert!(
            !input
                .push(v1::RpcChunk {
                    offset: 0,
                    data: vec![1; RPC_CHUNK_BYTES]
                })
                .expect("first chunk")
        );
        assert!(
            input
                .push(v1::RpcChunk {
                    offset: RPC_CHUNK_BYTES as u32,
                    data: vec![2; 4]
                })
                .is_err()
        );
        assert!(
            input
                .push(v1::RpcChunk {
                    offset: RPC_CHUNK_BYTES as u32,
                    data: vec![2; 3]
                })
                .expect("final chunk")
        );
        assert!(
            input
                .push(v1::RpcChunk {
                    offset: input.size as u32,
                    data: Vec::new()
                })
                .is_err()
        );
        assert!(input.data[..RPC_CHUNK_BYTES].iter().all(|byte| *byte == 1));
        assert_eq!(&input.data[RPC_CHUNK_BYTES..], &[2, 2, 2]);
    }

    #[tokio::test]
    async fn replies_preserve_metadata_and_wait_for_each_writer_ack() {
        for size in [
            0,
            RPC_CHUNK_BYTES,
            RPC_CHUNK_BYTES + 1,
            RPC_CHUNK_BYTES * 2 + 7,
        ] {
            let data = (0..size)
                .map(|index| (index % 251) as u8)
                .collect::<Vec<_>>();
            let expected = data.clone();
            let (output, mut received) = mpsc::channel(16);
            let replies = Replies {
                id: 7,
                life: std::sync::Arc::new(super::super::Life::default()),
                output,
            };
            let sending = tokio::spawn(async move {
                send_reply(
                    v1::RpcReply {
                        status: 200,
                        etag: "version".into(),
                        browser: true,
                        mime: "application/octet-stream".into(),
                        cookie: "flow=value".into(),
                        size: size as u32,
                        offset: 0,
                        data,
                    },
                    &replies,
                )
                .await
            });
            let mut actual = Vec::new();
            loop {
                let output = received.recv().await.expect("reply frame");
                let super::super::Outgoing::Rpc(frame) = output.message else {
                    panic!("unexpected notification probe");
                };
                assert_eq!(frame.id, 7);
                let Some(Payload::Reply(reply)) = frame.payload else {
                    panic!("unexpected reply payload");
                };
                assert_eq!(reply.status, 200);
                assert_eq!(reply.etag, "version");
                assert!(reply.browser);
                assert_eq!(reply.mime, "application/octet-stream");
                assert_eq!(reply.cookie, "flow=value");
                assert_eq!(reply.size as usize, size);
                assert_eq!(reply.offset as usize, actual.len());
                assert_eq!(reply.data.len(), RPC_CHUNK_BYTES.min(size - actual.len()));
                actual.extend(reply.data);
                assert!(
                    !sending.is_finished(),
                    "completion requires writer acknowledgement"
                );
                assert!(matches!(
                    received.try_recv(),
                    Err(mpsc::error::TryRecvError::Empty)
                ));
                output
                    .sent
                    .expect("writer acknowledgement")
                    .send(())
                    .expect("live caller");
                if actual.len() == size {
                    break;
                }
            }
            sending.await.expect("sender task").expect("complete reply");
            assert_eq!(actual, expected);
            assert!(received.recv().await.is_none());
        }
    }

    #[tokio::test]
    async fn malformed_complete_reply_is_not_streamed() {
        let (output, mut received) = mpsc::channel(1);
        let replies = Replies {
            id: 1,
            life: std::sync::Arc::new(super::super::Life::default()),
            output,
        };
        for reply in [
            v1::RpcReply {
                size: 1,
                ..Default::default()
            },
            v1::RpcReply {
                offset: 1,
                ..Default::default()
            },
        ] {
            assert!(matches!(
                send_reply(reply, &replies).await,
                Err(Fault::Unavailable)
            ));
            assert!(matches!(
                received.try_recv(),
                Err(mpsc::error::TryRecvError::Empty)
            ));
        }
    }
}
