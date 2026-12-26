//! Client of the `croffle-browser` service, the engine's default browser.
//!
//! The service listens on a Unix socket only; the private directory of that
//! socket is what keeps others out. Each connection carries one call: a
//! big-endian `u32` length and that many bytes of a JSON-RPC `tools/call`
//! request with [`ID`]. The service answers with the JSON-RPC response and
//! then one PNG or JPEG image, each after its own length, the image's being
//! 0 when there is none. A connection closed without a call only asks
//! whether the service is there. Contents and failures are never logged.

use std::io;
use std::path::PathBuf;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::UnixStream;
use tokio::sync::{Semaphore, oneshot};
use tokio::time;

use super::SETTLE_TIMEOUT;
use crate::Fault;
use crate::node_wire::MAX_IMAGE;
use crate::nodes::MAX_TASKS;

/// JSON-RPC ID of every call; a connection carries only one.
pub(super) const ID: u64 = 1;
/// Largest JSON-RPC request or response, in bytes.
const MAX_MESSAGE: usize = 131_072;
/// Time the service has to accept a connection.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(1);

/// The default browser of a [`Hub`](crate::nodes::Hub).
pub(in crate::nodes) struct Service {
    /// `None` without a default browser.
    socket: Option<PathBuf>,
    /// Calls in flight, as many as one node takes.
    tasks: Semaphore,
}

impl Default for Service {
    fn default() -> Self {
        Self {
            socket: None,
            tasks: Semaphore::new(MAX_TASKS),
        }
    }
}

impl Service {
    /// The service at the socket `path`.
    pub(super) fn at(path: PathBuf) -> Self {
        Self {
            socket: Some(path),
            ..Self::default()
        }
    }

    /// Whether the service accepts a connection.
    pub(super) async fn available(&self) -> bool {
        self.connect().await.is_ok()
    }

    /// Calls the tool as `params` say and answers the JSON-RPC response with
    /// the image beside it, neither checked beyond its length. `written` is
    /// told once the whole request was written, and closes when that can no
    /// longer happen.
    ///
    /// Faults: `Invalid` for a request over [`MAX_MESSAGE`], `Limited` at
    /// [`MAX_TASKS`], and `Unavailable` when the service is absent, breaks
    /// the protocol, or does not answer within [`SETTLE_TIMEOUT`].
    pub(super) async fn call(
        &self,
        params: &Value,
        written: oneshot::Sender<()>,
    ) -> Result<(String, Vec<u8>), Fault> {
        let request = json!({
            "jsonrpc": "2.0",
            "id": ID,
            "method": "tools/call",
            "params": params,
        })
        .to_string();
        let length = u32::try_from(request.len())
            .ok()
            .filter(|_| request.len() <= MAX_MESSAGE)
            .ok_or(Fault::Invalid)?;
        let _task = self.tasks.try_acquire().map_err(|_| Fault::Limited)?;
        let mut stream = self.connect().await?;
        let exchange = async {
            stream.write_all(&length.to_be_bytes()).await?;
            stream.write_all(request.as_bytes()).await?;
            // Nobody listens once the caller gave up.
            let _ = written.send(());
            let text = receive(&mut stream, MAX_MESSAGE).await?;
            let image = receive(&mut stream, MAX_IMAGE).await?;
            Ok::<_, io::Error>((text, image))
        };
        let (text, image) = time::timeout(SETTLE_TIMEOUT, exchange)
            .await
            .map_err(|_| Fault::Unavailable)?
            .map_err(|_| Fault::Unavailable)?;
        let text = String::from_utf8(text).map_err(|_| Fault::Unavailable)?;
        Ok((text, image))
    }

    async fn connect(&self) -> Result<UnixStream, Fault> {
        let path = self.socket.as_ref().ok_or(Fault::Unavailable)?;
        match time::timeout(CONNECT_TIMEOUT, UnixStream::connect(path)).await {
            Ok(Ok(stream)) => Ok(stream),
            _ => Err(Fault::Unavailable),
        }
    }
}

/// The next length and its bytes, at most `max` of them.
async fn receive(stream: &mut UnixStream, max: usize) -> io::Result<Vec<u8>> {
    let length = stream.read_u32().await? as usize;
    if length > max {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut bytes = vec![0; length];
    stream.read_exact(&mut bytes).await?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use tokio::net::UnixListener;

    use super::*;

    /// Calls a service that answers one request with `reply` and closes;
    /// also whether the request was told to be written.
    async fn ask(reply: Vec<u8>) -> (Result<(String, Vec<u8>), Fault>, bool) {
        let dir = tempfile::tempdir().expect("temporary directory");
        let path = dir.path().join("control.sock");
        let listener = UnixListener::bind(&path).expect("bind");
        let served = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.expect("accept");
            let request = receive(&mut stream, MAX_MESSAGE).await.expect("request");
            stream.write_all(&reply).await.expect("reply");
            serde_json::from_slice::<Value>(&request).expect("JSON request")
        });
        let params = json!({ "name": "browser" });
        let (write, written) = oneshot::channel();
        let answer = Service::at(path).call(&params, write).await;
        assert_eq!(
            served.await.expect("served"),
            json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": params })
        );
        (answer, written.await.is_ok())
    }

    fn part(length: usize, bytes: &[u8]) -> Vec<u8> {
        let length = u32::try_from(length).expect("length");
        [length.to_be_bytes().as_slice(), bytes].concat()
    }

    #[tokio::test]
    async fn takes_only_a_whole_reply_within_bounds() {
        let whole = [part(2, b"{}"), part(3, b"img")].concat();
        assert_eq!(
            ask(whole).await,
            (Ok(("{}".to_owned(), b"img".to_vec())), true)
        );
        for reply in [
            Vec::new(),
            part(MAX_MESSAGE + 1, b""),
            part(3, b"{}"),
            // The image's length is never left out.
            part(2, b"{}"),
            [part(2, b"{}"), part(MAX_IMAGE + 1, b"")].concat(),
            [part(1, b"\xff"), part(0, b"")].concat(),
        ] {
            assert_eq!(ask(reply).await, (Err(Fault::Unavailable), true));
        }
    }

    #[tokio::test]
    async fn an_unsent_call_is_never_told_to_be_written() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let absent = Service::at(dir.path().join("absent.sock"));
        for service in [&Service::default(), &absent] {
            assert!(!service.available().await);
            let (write, written) = oneshot::channel();
            assert_eq!(
                service.call(&json!({}), write).await,
                Err(Fault::Unavailable)
            );
            assert!(written.await.is_err());
        }
        let (write, written) = oneshot::channel();
        let long = json!("a".repeat(MAX_MESSAGE));
        assert_eq!(absent.call(&long, write).await, Err(Fault::Invalid));
        assert!(written.await.is_err());
    }
}
