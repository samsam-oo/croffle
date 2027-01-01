//! Private owner-only Unix IPC between a service parent and its current child.
use std::path::PathBuf;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;
use tokio::time::timeout;

use super::CONTROL_ENV;
pub(crate) const IPC_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Control {
    pub socket: PathBuf,
    pub token: String,
    pub directory: Option<PathBuf>,
    pub target: String,
    pub error: String,
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Message {
    Ready {
        token: String,
        version: String,
    },
    Update {
        token: String,
        version: String,
        candidate: PathBuf,
    },
}

impl Message {
    pub fn token(&self) -> &str {
        match self {
            Self::Ready { token, .. } | Self::Update { token, .. } => token,
        }
    }
}

impl Control {
    pub fn from_env() -> Option<Self> {
        let value = std::env::var(CONTROL_ENV).ok()?;
        let control: Self = serde_json::from_str(&value).ok()?;
        let directory = control.socket.parent()?;
        use std::os::unix::fs::MetadataExt;
        let metadata = std::fs::symlink_metadata(directory).ok()?;
        (metadata.is_dir()
            && metadata.uid() == rustix::process::getuid().as_raw()
            && metadata.mode() & 0o077 == 0
            && control.socket.is_absolute()
            && control.token.len() == 64)
            .then_some(control)
    }

    pub async fn authenticated(&self, version: &str) -> Result<(), String> {
        self.send(Message::Ready {
            token: self.token.clone(),
            version: version.to_owned(),
        })
        .await
    }

    pub async fn restart(&self, version: &str, candidate: PathBuf) -> Result<(), String> {
        self.send(Message::Update {
            token: self.token.clone(),
            version: version.to_owned(),
            candidate,
        })
        .await
    }

    async fn send(&self, message: Message) -> Result<(), String> {
        timeout(IPC_TIMEOUT, async {
            let mut socket = UnixStream::connect(&self.socket).await?;
            let mut bytes = serde_json::to_vec(&message)?;
            bytes.push(b'\n');
            socket.write_all(&bytes).await?;
            let mut reply = [0; 1];
            tokio::io::AsyncReadExt::read_exact(&mut socket, &mut reply).await?;
            if reply != [1] {
                return Err(std::io::Error::other("supervisor refused request").into());
            }
            Ok::<_, Box<dyn std::error::Error + Send + Sync>>(())
        })
        .await
        .map_err(|_| "daemon supervisor did not answer".to_owned())?
        .map_err(|_| "daemon supervisor refused or lost the update request".to_owned())
    }
}

pub(crate) async fn receive(socket: &mut UnixStream) -> std::io::Result<Message> {
    use tokio::io::AsyncReadExt;
    let mut line = Vec::new();
    timeout(
        IPC_TIMEOUT,
        BufReader::new(socket)
            .take(4097)
            .read_until(b'\n', &mut line),
    )
    .await
    .map_err(|_| std::io::Error::other("supervisor IPC timed out"))??;
    if line.len() > 4096 || line.last() != Some(&b'\n') {
        return Err(std::io::Error::other("invalid supervisor IPC"));
    }
    serde_json::from_slice(&line).map_err(std::io::Error::other)
}
