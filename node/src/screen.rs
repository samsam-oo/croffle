//! Screen link: carries one RFB (VNC) byte stream between the engine and
//! this machine's screen.
//!
//! The operator picks the source; the engine never can:
//!
//! - `CROFFLE_VNC_PORT` set to a valid port: the node relays to a VNC server
//!   on that port of the IPv4 loopback address, on every platform.
//! - `CROFFLE_VNC_PORT` set to anything else: every `open` is answered with
//!   `close`; there is no fallback.
//! - Unset on macOS: the node serves the primary display itself, capturing
//!   it with ScreenCaptureKit and replaying the viewer's pointer and keys as
//!   CoreGraphics events. Each authorized `open` checks Screen Recording;
//!   takeover input checks Accessibility. The node asks macOS for each
//!   missing permission at most once per process and closes the stream
//!   if the required permission is absent.
//! - Unset on Windows: ask at this PC for permission to share the primary
//!   display and allow takeover for this stream only. Ctrl+Alt+F8 stops it.
//! - Unset elsewhere: every `open` is answered with `close`.
//!
//! Without the `screen` scope every `open` is answered with `close` too.
//!
//! Protocol (frames from [`crate::wire`]): the engine sends `open` with a
//! stream id, the node answers `opened` once the screen is reachable (the
//! local TCP connection is established, or capture started) or `close` if
//! it is not. Then `rfb` frames carry raw bytes both ways under that id
//! until either side sends `close`. One stream exists at a time; a second
//! `open` is refused with `close`. Dropping a [`Screen`] cancels its stream,
//! which closes the local connection or stops capture and releases held
//! keys and buttons. Nothing here logs: RFB bytes may contain screen
//! contents and keystrokes.

#[cfg(any(target_os = "macos", test))]
mod input;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(any(target_os = "macos", test))]
mod permission;
#[cfg(any(target_os = "macos", windows, test))]
mod pixels;
#[cfg(any(target_os = "macos", windows, test))]
mod rfb;
#[cfg(any(windows, test))]
mod windows;

use std::ffi::OsStr;
use std::net::Ipv4Addr;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use tokio::sync::mpsc::error::TrySendError;
use tokio::task::JoinHandle;

use crate::wire::{Frame, MAX_DATA, SCREEN};

/// Environment variable naming the local VNC server's TCP port.
pub const VNC_PORT_ENV: &str = "CROFFLE_VNC_PORT";
/// Time the local VNC server has to accept the connection.
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
/// Engine-to-server chunks buffered before the stream is closed as stalled.
const INPUT_QUEUE: usize = 64;

/// Serves at most one RFB stream; see the module documentation.
pub struct Screen {
    tx: mpsc::Sender<Frame>,
    backend: Backend,
    link: Option<Link>,
}

/// Where screen streams come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Backend {
    /// The operator's VNC server on this loopback port.
    Vnc(u16),
    /// The node's own primary display, subject to local permission.
    #[cfg(any(target_os = "macos", windows))]
    Native,
    /// No screen: every `open` is refused.
    Off,
}

/// The running stream: its id, the queue towards the screen, and the task
/// that owns the TCP connection or the capture.
struct Link {
    id: u64,
    input: mpsc::Sender<Vec<u8>>,
    task: JoinHandle<()>,
}

impl Drop for Link {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Screen {
    pub(crate) fn busy(&self) -> bool {
        self.link
            .as_ref()
            .is_some_and(|link| !link.task.is_finished())
    }

    /// Screen link that sends its frames to `tx`, serving the source chosen
    /// by [`VNC_PORT_ENV`] and the platform (see the module documentation).
    pub fn new(tx: mpsc::Sender<Frame>) -> Self {
        Self::with_backend(tx, backend(std::env::var_os(VNC_PORT_ENV).as_deref()))
    }

    fn with_backend(tx: mpsc::Sender<Frame>, backend: Backend) -> Self {
        Self {
            tx,
            backend,
            link: None,
        }
    }

    /// Handles one `open`, `rfb`, or `close` frame from the engine under the
    /// effective `scopes`. Other kinds are ignored. Losing the `screen`
    /// scope closes the running stream.
    pub async fn receive(&mut self, frame: Frame, scopes: u32) {
        if self
            .link
            .as_ref()
            .is_some_and(|link| link.input.is_closed())
        {
            // The stream already ended and reported its own `close`.
            self.link = None;
        }
        if scopes & SCREEN == 0 {
            self.shut().await;
            if frame.kind == "open" {
                self.refuse(frame.id).await;
            }
            return;
        }
        match frame.kind.as_str() {
            "open" => self.open(frame.id).await,
            "rfb" => self.forward(frame.id, frame.data).await,
            "close" if self.link.as_ref().is_some_and(|link| link.id == frame.id) => {
                self.link = None;
            }
            _ => {}
        }
    }

    async fn open(&mut self, id: u64) {
        if id == 0 || self.link.is_some() {
            self.refuse(id).await;
            return;
        }
        let (input, queue) = mpsc::channel(INPUT_QUEUE);
        let task = match self.backend {
            Backend::Vnc(port) => tokio::spawn(relay(id, port, queue, self.tx.clone())),
            #[cfg(any(target_os = "macos", windows))]
            Backend::Native => tokio::spawn(native(id, queue, self.tx.clone())),
            Backend::Off => {
                self.refuse(id).await;
                return;
            }
        };
        self.link = Some(Link { id, input, task });
    }

    /// Queues bytes for the screen. A stream that cannot keep up is closed
    /// rather than blocking the node's other work.
    async fn forward(&mut self, id: u64, data: Vec<u8>) {
        let Some(link) = self.link.as_ref().filter(|link| link.id == id) else {
            return;
        };
        if data.is_empty() || data.len() > MAX_DATA {
            self.shut().await;
            return;
        }
        match link.input.try_send(data) {
            Ok(()) => {}
            Err(TrySendError::Full(_)) => self.shut().await,
            // The stream's task ended and sent `close` itself.
            Err(TrySendError::Closed(_)) => self.link = None,
        }
    }

    /// Cancels the running stream, if any, and tells the engine.
    async fn shut(&mut self) {
        if let Some(link) = self.link.take() {
            let id = link.id;
            drop(link);
            self.refuse(id).await;
        }
    }

    async fn refuse(&self, id: u64) {
        // A closed channel means the connection is gone; nothing to tell.
        let _ = self.tx.send(control("close", id)).await;
    }
}

/// Connects to the VNC server and copies bytes both ways until either side
/// ends; then reports `close`. Cancelled by aborting its task.
async fn relay(id: u64, port: u16, mut input: mpsc::Receiver<Vec<u8>>, tx: mpsc::Sender<Frame>) {
    let connected = tokio::time::timeout(
        CONNECT_TIMEOUT,
        TcpStream::connect((Ipv4Addr::LOCALHOST, port)),
    )
    .await;
    let Ok(Ok(mut stream)) = connected else {
        end(id, &mut input, &tx).await;
        return;
    };
    if tx.send(control("opened", id)).await.is_err() {
        return;
    }
    let (mut reader, mut writer) = stream.split();
    let mut buffer = vec![0; MAX_DATA];
    loop {
        tokio::select! {
            read = reader.read(&mut buffer) => {
                let n = match read {
                    Ok(0) | Err(_) => break,
                    Ok(n) => n,
                };
                let frame = Frame {
                    kind: "rfb".to_owned(),
                    id,
                    data: buffer[..n].to_vec(),
                    ..Frame::default()
                };
                if tx.send(frame).await.is_err() {
                    return;
                }
            }
            chunk = input.recv() => match chunk {
                Some(chunk) => {
                    if writer.write_all(&chunk).await.is_err() {
                        break;
                    }
                }
                None => return,
            },
        }
    }
    end(id, &mut input, &tx).await;
}

/// Serves the node's own screen until the viewer, the capture, or the link
/// ends; then reports `close`. Cancelled by aborting its task.
#[cfg(any(target_os = "macos", windows))]
async fn native(id: u64, mut input: mpsc::Receiver<Vec<u8>>, tx: mpsc::Sender<Frame>) {
    // The reason stays local: the engine only needs `close`, and nothing
    // here logs.
    #[cfg(target_os = "macos")]
    let _ = macos::serve(id, &mut input, &tx).await;
    #[cfg(windows)]
    windows::serve(id, &mut input, &tx).await;
    end(id, &mut input, &tx).await;
}

/// Marks the stream ended before reporting `close`, so that by the time the
/// engine can answer with a new `open`, the slot is free.
async fn end(id: u64, input: &mut mpsc::Receiver<Vec<u8>>, tx: &mpsc::Sender<Frame>) {
    input.close();
    let _ = tx.send(control("close", id)).await;
}

fn control(kind: &str, id: u64) -> Frame {
    Frame {
        kind: kind.to_owned(),
        id,
        ..Frame::default()
    }
}

/// The source for `CROFFLE_VNC_PORT` set to `value`, or unset (`None`). A
/// set but invalid port turns the screen off instead of falling back.
fn backend(value: Option<&OsStr>) -> Backend {
    match value {
        Some(value) => value
            .to_str()
            .and_then(parse_port)
            .map_or(Backend::Off, Backend::Vnc),
        #[cfg(any(target_os = "macos", windows))]
        None => Backend::Native,
        #[cfg(not(any(target_os = "macos", windows)))]
        None => Backend::Off,
    }
}

/// A decimal TCP port from 1 to 65535, digits only.
fn parse_port(value: &str) -> Option<u16> {
    if value.is_empty() || !value.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    value.parse().ok().filter(|port| *port != 0)
}

#[cfg(test)]
mod tests {
    use tokio::net::TcpListener;

    use super::*;

    const WAIT: Duration = Duration::from_secs(10);
    const GREETING: &[u8] = b"RFB 003.008\n";

    fn frame(kind: &str, id: u64, data: &[u8]) -> Frame {
        Frame {
            kind: kind.to_owned(),
            id,
            data: data.to_vec(),
            ..Frame::default()
        }
    }

    async fn next(rx: &mut mpsc::Receiver<Frame>) -> Frame {
        tokio::time::timeout(WAIT, rx.recv())
            .await
            .expect("frame in time")
            .expect("sender alive")
    }

    /// A loopback mock VNC server and a screen link pointed at it.
    async fn setup() -> (TcpListener, Screen, mpsc::Receiver<Frame>) {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .await
            .expect("bind loopback");
        let port = listener.local_addr().expect("address").port();
        let (tx, rx) = mpsc::channel(16);
        (listener, Screen::with_backend(tx, Backend::Vnc(port)), rx)
    }

    async fn accept(listener: &TcpListener) -> TcpStream {
        tokio::time::timeout(WAIT, listener.accept())
            .await
            .expect("connection in time")
            .expect("accept")
            .0
    }

    /// Reads until the peer closes; fails if it does not within [`WAIT`].
    async fn assert_closed(server: &mut TcpStream) {
        let mut rest = Vec::new();
        tokio::time::timeout(WAIT, server.read_to_end(&mut rest))
            .await
            .expect("link closed in time")
            .expect("read to end");
    }

    /// Opens stream `id` and returns the server side after `opened`.
    async fn opened(
        listener: &TcpListener,
        screen: &mut Screen,
        rx: &mut mpsc::Receiver<Frame>,
        id: u64,
    ) -> TcpStream {
        screen.receive(frame("open", id, &[]), SCREEN).await;
        let server = accept(listener).await;
        assert_eq!(next(rx).await, control("opened", id));
        server
    }

    #[tokio::test]
    async fn relays_bytes_both_ways_and_closes_at_the_end() {
        let (listener, mut screen, mut rx) = setup().await;
        let mut server = opened(&listener, &mut screen, &mut rx, 7).await;

        server.write_all(GREETING).await.expect("greet");
        assert_eq!(next(&mut rx).await, frame("rfb", 7, GREETING));

        screen.receive(frame("rfb", 7, GREETING), SCREEN).await;
        let mut echoed = [0; GREETING.len()];
        tokio::time::timeout(WAIT, server.read_exact(&mut echoed))
            .await
            .expect("bytes in time")
            .expect("read");
        assert_eq!(echoed, GREETING);

        // A frame for another stream never reaches the server.
        screen.receive(frame("rfb", 8, b"stray"), SCREEN).await;
        drop(server);
        assert_eq!(next(&mut rx).await, control("close", 7));

        // The ended stream frees the slot for a new one.
        let _server = opened(&listener, &mut screen, &mut rx, 9).await;
    }

    #[tokio::test]
    async fn large_reads_are_split_into_bounded_chunks() {
        let (listener, mut screen, mut rx) = setup().await;
        let mut server = opened(&listener, &mut screen, &mut rx, 1).await;
        let payload: Vec<u8> = (0..3 * MAX_DATA + 5).map(|i| (i % 251) as u8).collect();
        server.write_all(&payload).await.expect("write");
        drop(server);
        let mut received = Vec::new();
        loop {
            let got = next(&mut rx).await;
            if got.kind == "close" {
                assert_eq!(got.id, 1);
                break;
            }
            assert_eq!((got.kind.as_str(), got.id), ("rfb", 1));
            assert!((1..=MAX_DATA).contains(&got.data.len()));
            received.extend_from_slice(&got.data);
        }
        assert_eq!(received, payload);
    }

    #[tokio::test]
    async fn engine_close_and_drop_cancel_the_stream() {
        let (listener, mut screen, mut rx) = setup().await;
        let mut server = opened(&listener, &mut screen, &mut rx, 3).await;
        screen.receive(control("close", 3), SCREEN).await;
        assert_closed(&mut server).await;

        let mut server = opened(&listener, &mut screen, &mut rx, 4).await;
        drop(screen);
        assert_closed(&mut server).await;
        // The engine already knows: it closed the stream or the connection.
        assert!(rx.recv().await.is_none(), "no frame after drop");
    }

    #[tokio::test]
    async fn only_one_stream_at_a_time() {
        let (listener, mut screen, mut rx) = setup().await;
        let _server = opened(&listener, &mut screen, &mut rx, 1).await;
        screen.receive(frame("open", 2, &[]), SCREEN).await;
        assert_eq!(next(&mut rx).await, control("close", 2));
        assert!(
            tokio::time::timeout(Duration::from_millis(200), listener.accept())
                .await
                .is_err(),
            "no second connection"
        );
    }

    #[tokio::test]
    async fn screen_scope_is_required() {
        let (listener, mut screen, mut rx) = setup().await;
        screen.receive(frame("open", 1, &[]), 0b011).await;
        assert_eq!(next(&mut rx).await, control("close", 1));
        assert!(
            tokio::time::timeout(Duration::from_millis(200), listener.accept())
                .await
                .is_err(),
            "nothing connected without the scope"
        );

        // Losing the scope mid-stream closes it on both sides.
        let mut server = opened(&listener, &mut screen, &mut rx, 2).await;
        screen.receive(frame("rfb", 2, b"keys"), 0).await;
        assert_eq!(next(&mut rx).await, control("close", 2));
        assert_closed(&mut server).await;
    }

    #[tokio::test]
    async fn unconfigured_or_unreachable_servers_are_refused() {
        let (tx, mut rx) = mpsc::channel(4);
        let mut screen = Screen::with_backend(tx, Backend::Off);
        screen.receive(frame("open", 5, &[]), SCREEN).await;
        assert_eq!(next(&mut rx).await, control("close", 5));

        // Bound without listening: it refuses, and no other test gets its port.
        let unreachable = tokio::net::TcpSocket::new_v4().expect("socket");
        unreachable
            .bind((Ipv4Addr::LOCALHOST, 0).into())
            .expect("bind loopback");
        let port = unreachable.local_addr().expect("address").port();
        let (tx, mut rx) = mpsc::channel(4);
        let mut screen = Screen::with_backend(tx, Backend::Vnc(port));
        screen.receive(frame("open", 6, &[]), SCREEN).await;
        assert_eq!(next(&mut rx).await, control("close", 6), "never opened");
    }

    #[test]
    fn only_plain_nonzero_ports_are_accepted() {
        assert_eq!(parse_port("5900"), Some(5900));
        assert_eq!(parse_port("65535"), Some(65535));
        for bad in ["", "0", "+5900", " 5900", "65536", "5900x", "-1"] {
            assert_eq!(parse_port(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn an_explicit_port_overrides_and_an_invalid_one_fails_closed() {
        assert_eq!(backend(Some(OsStr::new("5900"))), Backend::Vnc(5900));
        for bad in ["", "0", "65536", "vnc", " 5900"] {
            assert_eq!(backend(Some(OsStr::new(bad))), Backend::Off, "{bad:?}");
        }
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStrExt;
            let invalid = OsStr::from_bytes(b"59\xff0");
            assert_eq!(backend(Some(invalid)), Backend::Off);
        }
        #[cfg(windows)]
        {
            use std::os::windows::ffi::OsStringExt;
            let invalid = std::ffi::OsString::from_wide(&[0xd800]);
            assert_eq!(backend(Some(&invalid)), Backend::Off);
        }
        #[cfg(any(target_os = "macos", windows))]
        assert_eq!(backend(None), Backend::Native);
        #[cfg(not(any(target_os = "macos", windows)))]
        assert_eq!(backend(None), Backend::Off);
    }
}
