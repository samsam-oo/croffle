//! Raw, credited file chunks over RPC. Only completed uploads enter storage;
//! the file and its durable retry receipt commit in the same transaction.

use croffle_proto::{RPC_CHUNK_BYTES, v1};
use sha2::{Digest, Sha256};
use tokio::sync::{OwnedSemaphorePermit, Semaphore, SemaphorePermit};

use super::{File, Kind, MAX_TEXT, stage_locked, valid_name, visible_data, visible_files};
use crate::services::Services;
use crate::{Fault, images};

/// At most 132 MiB of original and extracted bytes across all connections.
/// A permit stays with an upload through validation and its storage commit.
static UPLOADS: Semaphore = Semaphore::const_new(12);

pub struct Upload {
    meta: v1::RpcUpload,
    kind: Kind,
    data: Vec<u8>,
    text: Vec<u8>,
    _permit: (OwnedSemaphorePermit, SemaphorePermit<'static>),
}

impl Upload {
    pub fn new(state: &Services, meta: v1::RpcUpload) -> Result<Self, Fault> {
        let kind = Kind::parse(&meta.kind).ok_or(Fault::Invalid)?;
        if meta.token.len() != 16
            || !valid_name(&meta.name)
            || meta.size == 0
            || meta.size as usize > kind.limit()
            || meta.text_size as usize > MAX_TEXT
            || if kind.is_text() {
                meta.text_size != 0 || meta.truncated
            } else {
                meta.text_size == 0
            }
        {
            return Err(Fault::Invalid);
        }
        let workspace = state
            .rpc_uploads
            .clone()
            .try_acquire_owned()
            .map_err(|_| Fault::Limited)?;
        let global = UPLOADS.try_acquire().map_err(|_| Fault::Limited)?;
        Ok(Self {
            data: Vec::with_capacity(meta.size as usize),
            text: Vec::with_capacity(meta.text_size as usize),
            meta,
            kind,
            _permit: (workspace, global),
        })
    }

    /// Accepts exactly the chunk just credited, even across the boundary
    /// between the original and its extracted UTF-8 text.
    pub fn push(&mut self, chunk: v1::RpcChunk) -> Result<Option<u32>, Fault> {
        let offset = self.data.len() + self.text.len();
        let size = self.meta.size as usize + self.meta.text_size as usize;
        if offset == size
            || chunk.offset as usize != offset
            || chunk.data.len() != RPC_CHUNK_BYTES.min(size - offset)
        {
            return Err(Fault::Invalid);
        }
        let original = chunk
            .data
            .len()
            .min(self.meta.size as usize - self.data.len());
        self.data.extend_from_slice(&chunk.data[..original]);
        self.text.extend_from_slice(&chunk.data[original..]);
        let next = offset + chunk.data.len();
        Ok((next < size).then_some(next as u32))
    }

    pub async fn finish(self, state: &Services, device: i64) -> Result<v1::RpcUploaded, Fault> {
        if self.data.len() != self.meta.size as usize
            || self.text.len() != self.meta.text_size as usize
        {
            return Err(Fault::Invalid);
        }
        let Self {
            meta,
            kind,
            data,
            text,
            _permit,
        } = self;
        let token = meta.token;
        // UTF-8 checks and hashing may scan 11 MiB; neither blocks a socket
        // task, and String::from_utf8 reuses the extracted text's allocation.
        let (file, fingerprint, _permit) = tokio::task::spawn_blocking(move || {
            let extracted = if kind.is_text() {
                None
            } else {
                Some(String::from_utf8(text).map_err(|_| Fault::Invalid)?)
            };
            let file = File::new(meta.name, kind, data, extracted, meta.truncated)?;
            let fingerprint = fingerprint(&file);
            Ok::<_, Fault>((file, fingerprint, _permit))
        })
        .await
        .map_err(|_| Fault::Unavailable)??;

        let mut tx = state.pool.begin().await?;
        // This also rechecks revocation. All completions of this device,
        // including concurrent sockets/processes, serialize before lookup.
        images::hold_device(&mut tx, device).await?;
        let previous: Option<(Vec<u8>, String)> = sqlx::query_as(
            "SELECT fingerprint, upload_id FROM croffle.rpc_uploads \
             WHERE device_id = $1 AND token = $2",
        )
        .bind(device)
        .bind(&token)
        .fetch_optional(&mut *tx)
        .await?;
        let id = if let Some((previous, id)) = previous {
            if previous.as_slice() != fingerprint.as_slice() {
                return Err(Fault::Conflict);
            }
            id
        } else {
            // Check for retries before applying the staged-upload quota.
            let id = stage_locked(&mut tx, device, &file).await?;
            sqlx::query(
                "INSERT INTO croffle.rpc_uploads (device_id, token, fingerprint, upload_id) \
                 VALUES ($1, $2, $3, $4)",
            )
            .bind(device)
            .bind(&token)
            .bind(fingerprint.as_slice())
            .bind(&id)
            .execute(&mut *tx)
            .await?;
            id
        };
        tx.commit().await?;
        Ok(v1::RpcUploaded { id })
    }
}

/// Length-prefixed fields make every accepted request's fingerprint
/// unambiguous, without encoding or copying its original or text again.
fn fingerprint(file: &File) -> [u8; 32] {
    let mut hash = Sha256::new();
    hash.update(b"croffle.rpc.upload.v1\0");
    let truncated = [u8::from(file.truncated)];
    for field in [
        file.name.as_bytes(),
        file.kind.as_str().as_bytes(),
        file.data.as_slice(),
        file.extracted.as_deref().unwrap_or("").as_bytes(),
        truncated.as_slice(),
    ] {
        hash.update((field.len() as u64).to_be_bytes());
        hash.update(field);
    }
    hash.finalize().into()
}

/// The gateway authenticates and selects this device's workspace before
/// calling either read operation; both enforce visible-event ownership.
/// `bring` as for [`visible_files`].
pub async fn list(
    state: &Services,
    request: v1::RpcListFiles,
    bring: impl Future<Output = Result<(), Fault>>,
) -> Result<v1::RpcFiles, Fault> {
    let files = visible_files(&state.pool, request.cursor, bring)
        .await?
        .into_iter()
        .map(|file| v1::RpcFile {
            name: file.name,
            kind: file.r#type,
            size: file.bytes as u32,
            truncated: file.truncated,
        })
        .collect();
    Ok(v1::RpcFiles { files })
}

/// `bring` as for [`visible_files`].
pub async fn download(
    state: &Services,
    request: v1::RpcDownload,
    bring: impl Future<Output = Result<(), Fault>>,
) -> Result<v1::RpcData, Fault> {
    let index = i16::try_from(request.index).map_err(|_| Fault::Invalid)?;
    let offset = i32::try_from(request.offset).map_err(|_| Fault::Invalid)?;
    let (size, data) = visible_data(
        &state.pool,
        (request.cursor, index),
        offset,
        RPC_CHUNK_BYTES as i32,
        bring,
    )
    .await?;
    Ok(v1::RpcData {
        offset: request.offset,
        size: size as u32,
        data,
    })
}
