//! The engine's default browser: the `browser` tool of [`crate::mcp`] and
//! private form submissions, served on a Unix socket instead of a node link. There is no
//! pairing and no key; whoever can reach the socket may use every bot's
//! browser, so the directory holding it is what keeps others out.
//!
//! A connection carries one exchange. All lengths are big-endian `u32`:
//!
//! - request: the length, 1 to [`MAX_MESSAGE`], and that many bytes holding
//!   one JSON-RPC 2.0 `tools/call` request with the `id` 1;
//! - response: the length and bytes of the JSON-RPC response, then the
//!   length and bytes of the image, 0 unless a capture succeeded.
//!
//! A peer that closes without a request, as an availability check does, and
//! one that sends a bad length or is too slow is dropped without an answer.
//! Nothing about requests is logged.

use std::fs::{self, File, OpenOptions, Permissions, TryLockError};
use std::io::ErrorKind;
use std::os::unix::fs::{FileTypeExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{UnixListener, UnixStream};
use tokio::task::JoinSet;
use tokio::time::{sleep, timeout};

use crate::mcp::{self, Response};

/// Where the engine expects the service.
pub const SOCKET: &str = "/cache/croffle-browser/control.sock";
/// Room for 128 KiB of private inputs even with six-byte JSON escapes.
/// Ordinary browser requests still stop at 131072 bytes.
pub const MAX_MESSAGE: usize = 800 * 1024;

/// Most connections served at once; later ones wait in the backlog.
const MAX_CONNECTIONS: usize = 32;
/// Time for a peer to send its request.
const RECEIVE_LIMIT: Duration = Duration::from_secs(5);
/// Time for a peer to take its response.
const SEND_LIMIT: Duration = Duration::from_secs(10);
/// Pause after a failed accept, such as when out of file descriptors.
const ACCEPT_PAUSE: Duration = Duration::from_millis(100);

/// The bound socket of the only service using it.
pub struct Endpoint {
    listener: UnixListener,
    path: PathBuf,
    /// Held until the browsers are closed, so that no second service uses
    /// their profiles meanwhile.
    lock: File,
}

impl Endpoint {
    /// Binds `path`, whose directory must exist. A socket left there by an
    /// earlier run of the same user is replaced; anything else is kept and
    /// fails the start. Needs a Tokio runtime.
    pub fn bind(path: &Path) -> Result<Self, &'static str> {
        let dir = path.parent().ok_or("the socket path has no directory")?;
        if !fs::symlink_metadata(dir).is_ok_and(|dir| dir.is_dir()) {
            return Err("the socket directory is missing or not a directory");
        }
        let lock = lock(&path.with_extension("lock"))?;
        match fs::symlink_metadata(path) {
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            // With the lock held, no service listens on it any more.
            Ok(old) if old.file_type().is_socket() && old.uid() == owner(&lock)? => {
                fs::remove_file(path).map_err(|_| "could not remove the old socket")?;
            }
            Ok(_) => return Err("something else is in the socket's place; move it away"),
            Err(_) => return Err("could not inspect the socket path"),
        }
        let listener = UnixListener::bind(path).map_err(|_| "could not create the socket")?;
        // The engine may run as another user; the directory limits access.
        fs::set_permissions(path, Permissions::from_mode(0o666))
            .map_err(|_| "could not set the mode of the socket")?;
        Ok(Self {
            listener,
            path: path.to_owned(),
            lock,
        })
    }

    /// Answers requests until `stop` resolves, then drops the open ones and
    /// removes the socket. Returns the lock.
    async fn answer(self, stop: impl Future<Output = ()>) -> File {
        let mut stop = std::pin::pin!(stop);
        let mut exchanges = JoinSet::new();
        loop {
            tokio::select! {
                () = &mut stop => break,
                Some(_) = exchanges.join_next() => {}
                accepted = self.listener.accept(), if exchanges.len() < MAX_CONNECTIONS => {
                    match accepted {
                        Ok((stream, _)) => {
                            exchanges.spawn(exchange(stream));
                        }
                        Err(_) => sleep(ACCEPT_PAUSE).await,
                    }
                }
            }
        }
        drop(self.listener);
        // The next start replaces a socket that could not be removed.
        let _removed = fs::remove_file(&self.path);
        exchanges.shutdown().await;
        self.lock
    }
}

/// Serves `endpoint` until `stop` resolves, then closes every browser so
/// that it saves its profile.
pub async fn serve(endpoint: Endpoint, stop: impl Future<Output = ()>) {
    let _lock = endpoint.answer(stop).await;
    mcp::close_browsers().await;
}

/// Takes the lock file at `path`, which the system releases when the process
/// ends, however it does.
fn lock(path: &Path) -> Result<File, &'static str> {
    const UNUSABLE: &str = "could not open the lock file beside the socket";
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(rustix::fs::OFlags::NOFOLLOW.bits() as i32)
        .open(path)
        .map_err(|_| UNUSABLE)?;
    if !file.metadata().is_ok_and(|file| file.is_file()) {
        return Err(UNUSABLE);
    }
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(TryLockError::WouldBlock) => Err("another browser service is using the socket"),
        Err(TryLockError::Error(_)) => Err("could not lock the lock file beside the socket"),
    }
}

fn owner(file: &File) -> Result<u32, &'static str> {
    file.metadata()
        .map(|file| file.uid())
        .map_err(|_| "could not inspect the lock file beside the socket")
}

async fn exchange(mut stream: UnixStream) {
    let Ok(Some(request)) = timeout(RECEIVE_LIMIT, receive(&mut stream)).await else {
        return;
    };
    // Limits its own time.
    let response = mcp::handle_browser(&request).await;
    // A peer that left has nobody to tell.
    let _sent = timeout(SEND_LIMIT, send(&mut stream, &response)).await;
}

/// The request, or `None` when the peer left or sent a bad length.
async fn receive(stream: &mut UnixStream) -> Option<Vec<u8>> {
    let length = usize::try_from(stream.read_u32().await.ok()?).ok()?;
    if !(1..=MAX_MESSAGE).contains(&length) {
        return None;
    }
    let mut request = vec![0; length];
    stream.read_exact(&mut request).await.ok()?;
    Some(request)
}

async fn send(stream: &mut UnixStream, response: &Response) -> std::io::Result<()> {
    for part in [response.text.as_bytes(), &response.image] {
        let length = u32::try_from(part.len()).map_err(|_| ErrorKind::InvalidData)?;
        stream.write_u32(length).await?;
        stream.write_all(part).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;

    use serde_json::{Value, json};
    use tokio::sync::oneshot;

    use super::*;

    const WAIT: Duration = Duration::from_secs(10);

    /// Sends `bytes` and returns everything the service answers.
    async fn send_raw(path: &Path, bytes: &[u8]) -> Vec<u8> {
        let mut stream = UnixStream::connect(path).await.expect("connect");
        stream.write_all(bytes).await.expect("send");
        // Both may fail once the service has refused and closed.
        let _ended = stream.shutdown().await;
        let mut answer = Vec::new();
        let _read = timeout(WAIT, stream.read_to_end(&mut answer))
            .await
            .expect("the service ends the exchange");
        answer
    }

    fn framed(request: &[u8]) -> Vec<u8> {
        let length = u32::try_from(request.len()).expect("length");
        [&length.to_be_bytes(), request].concat()
    }

    fn call(id: u64, name: &str, arguments: Value) -> Vec<u8> {
        json!({"jsonrpc": "2.0", "id": id, "method": "tools/call",
            "params": {"name": name, "arguments": arguments}})
        .to_string()
        .into_bytes()
    }

    #[tokio::test]
    async fn only_a_dead_services_socket_is_replaced() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let path = dir.path().join("control.sock");

        let first = Endpoint::bind(&path).expect("bind");
        let mode = fs::metadata(&path).expect("socket").permissions().mode();
        assert_eq!(mode & 0o777, 0o666);
        assert!(Endpoint::bind(&path).is_err());
        assert!(UnixStream::connect(&path).await.is_ok());

        // As after a kill: the socket stays, but nobody listens.
        drop(first);
        assert!(UnixStream::connect(&path).await.is_err());
        let second = Endpoint::bind(&path).expect("bind again");
        assert!(UnixStream::connect(&path).await.is_ok());
        drop(second);

        fs::remove_file(&path).expect("remove");
        fs::write(&path, "kept").expect("write");
        assert!(Endpoint::bind(&path).is_err());
        assert_eq!(fs::read(&path).expect("read"), b"kept");
    }

    #[tokio::test]
    async fn links_are_not_followed() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let real = dir.path().join("real");
        fs::create_dir(&real).expect("directory");
        let link = dir.path().join("link");
        symlink(&real, &link).expect("link");
        assert!(Endpoint::bind(&link.join("control.sock")).is_err());

        let target = dir.path().join("target");
        symlink(&target, real.join("control.lock")).expect("link");
        assert!(Endpoint::bind(&real.join("control.sock")).is_err());
        assert!(!target.exists());
    }

    #[tokio::test]
    async fn bad_peers_and_other_tools_get_nowhere() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let path = dir.path().join("control.sock");
        let (stop, stopped) = oneshot::channel::<()>();
        let service = tokio::spawn(Endpoint::bind(&path).expect("bind").answer(async {
            let _ = stopped.await;
        }));

        let too_long = u32::try_from(MAX_MESSAGE + 1).expect("length");
        for bytes in [
            &[][..],
            &[0, 0],
            &0_u32.to_be_bytes(),
            &too_long.to_be_bytes(),
            &u32::MAX.to_be_bytes(),
            &[0, 0, 0, 9, b'{'],
        ] {
            assert_eq!(send_raw(&path, bytes).await, b"", "{bytes:?}");
        }

        let read = json!({"type": "read"});
        // Larger than a node task may be, but still a valid request.
        let long = json!({"bot_id": 0, "action": {"type": "type", "text": "\"".repeat(16_384)}});
        for (request, code) in [
            (b"{\"\xff\"}".to_vec(), -32700),
            (
                call(2, "browser", json!({"bot_id": 1, "action": read})),
                -32600,
            ),
            (
                br#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#.to_vec(),
                -32601,
            ),
            (call(1, "shell", json!({"command": "true"})), -32602),
            (call(1, "read_file", json!({"path": "a"})), -32602),
            (
                call(1, "browser", json!({"bot_id": 0, "action": read})),
                -32602,
            ),
            (call(1, "browser", long), -32602),
        ] {
            let answer = send_raw(&path, &framed(&request)).await;
            let (length, rest) = answer.split_first_chunk::<4>().expect("length");
            let length = usize::try_from(u32::from_be_bytes(*length)).expect("length");
            let (text, image) = rest.split_at(length);
            let response: Value = serde_json::from_slice(text).expect("JSON");
            assert_eq!(response["id"], 1);
            assert_eq!(response["error"]["code"], code);
            assert_eq!(image, [0; 4]);
        }

        // An open connection does not hold up the stop.
        let _idle = UnixStream::connect(&path).await.expect("connect");
        stop.send(()).expect("running");
        timeout(WAIT, service).await.expect("stops").expect("lock");
        assert!(!path.exists());
    }

    #[tokio::test]
    async fn an_image_follows_the_response() {
        let (mut ours, mut theirs) = UnixStream::pair().expect("pair");
        let response = Response {
            text: "{}".to_owned(),
            image: vec![0xff, 0xd8, 0xff],
            file: false,
        };
        send(&mut ours, &response).await.expect("send");
        drop(ours);
        let mut answer = Vec::new();
        theirs.read_to_end(&mut answer).await.expect("read");
        assert_eq!(answer, b"\0\0\0\x02{}\0\0\0\x03\xff\xd8\xff");
    }
}
