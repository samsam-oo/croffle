//! Built-in RFB 3.8 server for one viewer of the local screen.
//!
//! The engine relays the stream only to an authenticated viewer of a node
//! that granted the `screen` scope, so the server offers the security type
//! None alone. It speaks the subset noVNC uses: version 3.8, the client's
//! pixel format if the [`Encoder`] supports it, the Raw and Zlib encodings,
//! framebuffer update requests, key and pointer events. Clipboard text from
//! the client is read and discarded; any other client message, a request
//! outside the framebuffer, or an unsupported format ends the stream.
//!
//! Input arrives in arbitrary chunks; messages may be split across chunks or
//! share one. Only an incomplete message is buffered, so the buffer never
//! exceeds the largest message (`SetEncodings` with 65535 entries) plus one
//! chunk, and clipboard text is skipped without being buffered. At most one
//! encoded update is queued at a time; it leaves in `rfb` frames of at most
//! [`MAX_DATA`] bytes while client messages keep being handled. Nothing here
//! logs: the stream carries screen contents and keystrokes.

use std::collections::VecDeque;
use std::io;
use std::sync::Arc;

use tokio::sync::{mpsc, watch};

use super::pixels::Encoder;
use crate::wire::{Frame, MAX_DATA};

/// One input event from the viewer, in framebuffer coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Input {
    /// Pointer position and RFB button mask (bit 0 left, 1 middle, 2 right,
    /// 3 and 4 wheel up and down, 5 and 6 wheel left and right).
    Pointer { mask: u8, x: u16, y: u16 },
    /// An X11 keysym pressed or released.
    Key { down: bool, keysym: u32 },
}

/// The only protocol version spoken, sent and expected verbatim.
const VERSION: &[u8; 12] = b"RFB 003.008\n";
/// Security type None.
const NO_AUTH: u8 = 1;
/// `ServerInit` pixel format: 32 bits per pixel, depth 24, little-endian,
/// true colour with 8-bit channels, red at bit 16, green at 8, blue at 0.
const FORMAT: [u8; 16] = [32, 24, 0, 1, 0, 255, 0, 255, 0, 255, 16, 8, 0, 0, 0, 0];
/// Fixed desktop name; never derived from the machine or its user.
const NAME: &[u8] = if cfg!(windows) {
    b"croffle Windows"
} else {
    b"croffle macOS"
};
/// Encoding numbers the [`Encoder`] produces.
const RAW: i32 = 0;
const ZLIB: i32 = 6;

/// Client message types.
const SET_PIXEL_FORMAT: u8 = 0;
const SET_ENCODINGS: u8 = 2;
const UPDATE_REQUEST: u8 = 3;
const KEY_EVENT: u8 = 4;
const POINTER_EVENT: u8 = 5;
const CLIENT_CUT_TEXT: u8 = 6;

/// Serves one RFB session of a `width` by `height` framebuffer until the
/// engine closes `input` or `tx`, which returns `Ok`, or until the client
/// breaks the protocol, `frames` closes (capture stopped), a frame has the
/// wrong size, or `on_input` fails, which returns the error.
///
/// `input` carries the client's bytes; `tx` receives `rfb` frames under
/// `id`. `frames` holds the latest screen as tightly packed BGRA rows (alpha
/// ignored), `None` until the first capture. Sends the greeting itself but
/// neither `opened` nor `close`. Dropping the future cancels the session.
pub(super) async fn serve(
    id: u64,
    input: &mut mpsc::Receiver<Vec<u8>>,
    tx: &mpsc::Sender<Frame>,
    width: u16,
    height: u16,
    mut frames: watch::Receiver<Option<Arc<[u8]>>>,
    on_input: impl FnMut(Input) -> io::Result<()> + Send,
) -> io::Result<()> {
    if width == 0 || height == 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "empty framebuffer",
        ));
    }
    let mut session = Session::new(width, height, on_input);
    session.push(VERSION);
    // Whether `frames` may hold a value the encoder has not seen yet.
    let mut fresh = true;
    loop {
        if session.out.is_empty()
            && let Some(incremental) = session.request
            && (fresh || !incremental)
        {
            fresh = false;
            let frame = frames.borrow_and_update().clone();
            if let Some(frame) = frame {
                session.update(frame, incremental)?;
            }
        }
        tokio::select! {
            permit = tx.reserve(), if !session.out.is_empty() => {
                let Ok(permit) = permit else {
                    return Ok(());
                };
                if let Some(data) = session.out.pop_front() {
                    permit.send(Frame {
                        kind: "rfb".to_owned(),
                        id,
                        data,
                        ..Frame::default()
                    });
                }
            }
            chunk = input.recv() => match chunk {
                Some(chunk) => session.receive(chunk)?,
                None => return Ok(()),
            },
            changed = frames.changed() => {
                if changed.is_err() {
                    return Err(io::Error::other("screen capture stopped"));
                }
                fresh = true;
            }
        }
    }
}

/// Where the handshake stands; client messages are read only when `Ready`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Version,
    Security,
    Init,
    Ready,
}

struct Session<F> {
    width: u16,
    height: u16,
    phase: Phase,
    /// Start of an incomplete client message.
    buffer: Vec<u8>,
    /// Clipboard bytes still to discard.
    skip: u32,
    /// Pending update request: `Some(incremental)`. Requests that arrive
    /// before it is answered merge into it; a full one wins.
    request: Option<bool>,
    encoder: Encoder,
    /// Outgoing bytes, each at most [`MAX_DATA`] long.
    out: VecDeque<Vec<u8>>,
    on_input: F,
}

impl<F: FnMut(Input) -> io::Result<()>> Session<F> {
    fn new(width: u16, height: u16, on_input: F) -> Self {
        Self {
            width,
            height,
            phase: Phase::Version,
            buffer: Vec::new(),
            skip: 0,
            request: None,
            encoder: Encoder::new(width, height),
            out: VecDeque::new(),
            on_input,
        }
    }

    fn push(&mut self, bytes: &[u8]) {
        self.out.extend(bytes.chunks(MAX_DATA).map(<[u8]>::to_vec));
    }

    /// Encodes `frame` for the pending request; an unchanged incremental
    /// update leaves the request pending until the next frame.
    fn update(&mut self, frame: Arc<[u8]>, incremental: bool) -> io::Result<()> {
        let bytes = self.encoder.update(frame, incremental)?;
        if !bytes.is_empty() {
            self.out.extend(bytes.chunks(MAX_DATA).map(<[u8]>::to_vec));
            self.request = None;
        }
        Ok(())
    }

    /// Handles every complete message in the buffered bytes plus `chunk`
    /// and keeps the incomplete rest.
    fn receive(&mut self, chunk: Vec<u8>) -> io::Result<()> {
        let mut data = if self.buffer.is_empty() {
            chunk
        } else {
            let mut data = std::mem::take(&mut self.buffer);
            data.extend_from_slice(&chunk);
            data
        };
        let mut used = 0;
        while used < data.len() {
            if self.skip > 0 {
                let n = (self.skip as usize).min(data.len() - used);
                self.skip -= n as u32;
                used += n;
                continue;
            }
            match self.message(&data[used..])? {
                Some(n) => used += n,
                None => break,
            }
        }
        data.drain(..used);
        self.buffer = data;
        Ok(())
    }

    /// Handles the message at the start of `data` and returns its length, or
    /// `None` if it is incomplete.
    fn message(&mut self, data: &[u8]) -> io::Result<Option<usize>> {
        match self.phase {
            Phase::Version => {
                let Some(version) = data.get(..VERSION.len()) else {
                    return Ok(None);
                };
                if version != VERSION {
                    return Err(invalid("unsupported RFB version"));
                }
                self.push(&[1, NO_AUTH]);
                self.phase = Phase::Security;
                Ok(Some(VERSION.len()))
            }
            Phase::Security => {
                if data[0] != NO_AUTH {
                    return Err(invalid("security type not offered"));
                }
                self.push(&0u32.to_be_bytes());
                self.phase = Phase::Init;
                Ok(Some(1))
            }
            Phase::Init => {
                // The shared flag does not matter: there is one viewer.
                let mut init = Vec::with_capacity(24 + NAME.len());
                init.extend_from_slice(&self.width.to_be_bytes());
                init.extend_from_slice(&self.height.to_be_bytes());
                init.extend_from_slice(&FORMAT);
                init.extend_from_slice(&(NAME.len() as u32).to_be_bytes());
                init.extend_from_slice(NAME);
                self.push(&init);
                self.phase = Phase::Ready;
                Ok(Some(1))
            }
            Phase::Ready => self.client_message(data),
        }
    }

    fn client_message(&mut self, data: &[u8]) -> io::Result<Option<usize>> {
        match data[0] {
            SET_PIXEL_FORMAT => {
                let Some(message) = data.get(..20) else {
                    return Ok(None);
                };
                let mut format = [0; 16];
                format.copy_from_slice(&message[4..]);
                self.encoder.set_format(format)?;
                Ok(Some(20))
            }
            SET_ENCODINGS => {
                let Some(header) = data.get(..4) else {
                    return Ok(None);
                };
                let len = 4 + 4 * usize::from(u16_at(header, 2));
                let Some(message) = data.get(4..len) else {
                    return Ok(None);
                };
                // The client lists encodings in order of preference; Raw is
                // always allowed and the default.
                let zlib = message
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|e| i32::from_be_bytes(*e))
                    .find(|&e| e == RAW || e == ZLIB)
                    == Some(ZLIB);
                self.encoder.set_zlib(zlib);
                Ok(Some(len))
            }
            UPDATE_REQUEST => {
                let Some(message) = data.get(..10) else {
                    return Ok(None);
                };
                let incremental = message[1] != 0;
                let (x, y) = (u16_at(message, 2), u16_at(message, 4));
                let (w, h) = (u16_at(message, 6), u16_at(message, 8));
                if u32::from(x) + u32::from(w) > u32::from(self.width)
                    || u32::from(y) + u32::from(h) > u32::from(self.height)
                {
                    return Err(invalid("update request outside the framebuffer"));
                }
                // Every update covers the whole screen.
                self.request = Some(self.request.unwrap_or(true) && incremental);
                Ok(Some(10))
            }
            KEY_EVENT => {
                let Some(message) = data.get(..8) else {
                    return Ok(None);
                };
                (self.on_input)(Input::Key {
                    down: message[1] != 0,
                    keysym: u32_at(message, 4),
                })?;
                Ok(Some(8))
            }
            POINTER_EVENT => {
                let Some(message) = data.get(..6) else {
                    return Ok(None);
                };
                // Scaled viewers may round just past the last pixel.
                (self.on_input)(Input::Pointer {
                    mask: message[1],
                    x: u16_at(message, 2).min(self.width - 1),
                    y: u16_at(message, 4).min(self.height - 1),
                })?;
                Ok(Some(6))
            }
            CLIENT_CUT_TEXT => {
                let Some(message) = data.get(..8) else {
                    return Ok(None);
                };
                let len = u32_at(message, 4);
                // A negative length is the extended clipboard format, which
                // this server never offers.
                if len > i32::MAX as u32 {
                    return Err(invalid("extended clipboard not offered"));
                }
                self.skip = len;
                Ok(Some(8))
            }
            _ => Err(invalid("unsupported client message")),
        }
    }
}

fn u16_at(bytes: &[u8], at: usize) -> u16 {
    u16::from_be_bytes([bytes[at], bytes[at + 1]])
}

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_be_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use flate2::{Decompress, FlushDecompress};
    use tokio::sync::mpsc::error::TryRecvError;
    use tokio::task::JoinHandle;

    use super::*;

    const ID: u64 = 7;
    const WAIT: Duration = Duration::from_secs(10);
    const VOID_SYMBOL: u32 = 0x00ff_ffff;

    /// A scripted viewer: the client side of one [`serve`] session.
    struct Viewer {
        input: mpsc::Sender<Vec<u8>>,
        rx: mpsc::Receiver<Frame>,
        frames: watch::Sender<Option<Arc<[u8]>>>,
        task: JoinHandle<io::Result<()>>,
        /// Server bytes received but not read yet.
        bytes: VecDeque<u8>,
        width: u16,
        height: u16,
        /// The decoded framebuffer, 4 bytes per pixel in the default format
        /// (blue, green, red, unused).
        screen: Vec<u8>,
        inflate: Decompress,
    }

    fn start(
        width: u16,
        height: u16,
        on_input: impl FnMut(Input) -> io::Result<()> + Send + 'static,
    ) -> Viewer {
        let (input, mut queue) = mpsc::channel(64);
        let (tx, rx) = mpsc::channel(16);
        let (frames, watched) = watch::channel(None);
        let task = tokio::spawn(async move {
            serve(ID, &mut queue, &tx, width, height, watched, on_input).await
        });
        Viewer {
            input,
            rx,
            frames,
            task,
            bytes: VecDeque::new(),
            width,
            height,
            screen: vec![0; usize::from(width) * usize::from(height) * 4],
            inflate: Decompress::new(true),
        }
    }

    /// An input handler that reports every event on the returned queue.
    fn recorder() -> (
        impl FnMut(Input) -> io::Result<()> + Send + 'static,
        mpsc::UnboundedReceiver<Input>,
    ) {
        let (tx, rx) = mpsc::unbounded_channel();
        let record = move |event: Input| {
            tx.send(event)
                .map_err(|_| io::Error::other("recorder gone"))
        };
        (record, rx)
    }

    async fn event(events: &mut mpsc::UnboundedReceiver<Input>) -> Input {
        tokio::time::timeout(WAIT, events.recv())
            .await
            .expect("event in time")
            .expect("session alive")
    }

    /// Tightly packed BGRA with an alpha the server must ignore.
    fn picture(width: u16, height: u16, rgb: impl Fn(u16, u16) -> [u8; 3]) -> Arc<[u8]> {
        let mut bgra = Vec::with_capacity(usize::from(width) * usize::from(height) * 4);
        for y in 0..height {
            for x in 0..width {
                let [r, g, b] = rgb(x, y);
                bgra.extend_from_slice(&[b, g, r, 0x5a]);
            }
        }
        bgra.into()
    }

    fn gradient(x: u16, y: u16) -> [u8; 3] {
        [x as u8, y as u8, (x ^ y) as u8]
    }

    /// The gradient with a red block in the middle.
    fn marked(x: u16, y: u16) -> [u8; 3] {
        if (20..30).contains(&x) && (10..20).contains(&y) {
            [255, 0, 0]
        } else {
            gradient(x, y)
        }
    }

    fn pixel_format(format: [u8; 16]) -> Vec<u8> {
        let mut message = vec![SET_PIXEL_FORMAT, 0, 0, 0];
        message.extend_from_slice(&format);
        message
    }

    fn encodings(list: &[i32]) -> Vec<u8> {
        let mut message = vec![SET_ENCODINGS, 0];
        message.extend_from_slice(&(list.len() as u16).to_be_bytes());
        for encoding in list {
            message.extend_from_slice(&encoding.to_be_bytes());
        }
        message
    }

    fn request(incremental: bool, x: u16, y: u16, w: u16, h: u16) -> Vec<u8> {
        let mut message = vec![UPDATE_REQUEST, u8::from(incremental)];
        for value in [x, y, w, h] {
            message.extend_from_slice(&value.to_be_bytes());
        }
        message
    }

    fn key(down: bool, keysym: u32) -> Vec<u8> {
        let mut message = vec![KEY_EVENT, u8::from(down), 0, 0];
        message.extend_from_slice(&keysym.to_be_bytes());
        message
    }

    fn pointer(mask: u8, x: u16, y: u16) -> Vec<u8> {
        let mut message = vec![POINTER_EVENT, mask];
        message.extend_from_slice(&x.to_be_bytes());
        message.extend_from_slice(&y.to_be_bytes());
        message
    }

    fn cut_text(len: u32) -> Vec<u8> {
        let mut message = vec![CLIENT_CUT_TEXT, 0, 0, 0];
        message.extend_from_slice(&len.to_be_bytes());
        message
    }

    impl Viewer {
        async fn send(&self, bytes: &[u8]) {
            self.input
                .send(bytes.to_vec())
                .await
                .expect("session reads input");
        }

        async fn read(&mut self, n: usize) -> Vec<u8> {
            while self.bytes.len() < n {
                let frame = tokio::time::timeout(WAIT, self.rx.recv())
                    .await
                    .expect("bytes in time")
                    .expect("stream open");
                assert_eq!(frame.kind, "rfb");
                assert_eq!(frame.id, ID);
                assert!(!frame.data.is_empty() && frame.data.len() <= MAX_DATA);
                self.bytes.extend(frame.data);
            }
            self.bytes.drain(..n).collect()
        }

        async fn read_u16(&mut self) -> u16 {
            u16_at(&self.read(2).await, 0)
        }

        async fn read_u32(&mut self) -> u32 {
            u32_at(&self.read(4).await, 0)
        }

        /// The noVNC handshake, checking every server message.
        async fn handshake(&mut self) {
            assert_eq!(self.read(12).await, VERSION);
            self.send(VERSION).await;
            assert_eq!(self.read(2).await, [1, NO_AUTH]);
            self.send(&[NO_AUTH]).await;
            assert_eq!(self.read_u32().await, 0, "security result OK");
            self.send(&[1]).await;
            self.server_init().await;
        }

        async fn server_init(&mut self) {
            assert_eq!(self.read_u16().await, self.width);
            assert_eq!(self.read_u16().await, self.height);
            assert_eq!(self.read(16).await, FORMAT);
            let len = self.read_u32().await as usize;
            let desktop = self.read(len).await;
            #[cfg(windows)]
            assert_eq!(desktop, b"croffle Windows");
            #[cfg(not(windows))]
            assert_eq!(desktop, b"croffle macOS");
        }

        /// Reads one framebuffer update, applies it to `screen`, and returns
        /// the encodings of its rectangles.
        async fn update(&mut self) -> Vec<i32> {
            let header = self.read(4).await;
            assert_eq!(header[0], 0, "framebuffer update");
            let mut used = Vec::new();
            for _ in 0..u16_at(&header, 2) {
                let rect = self.read(12).await;
                let (x, y) = (usize::from(u16_at(&rect, 0)), usize::from(u16_at(&rect, 2)));
                let (w, h) = (usize::from(u16_at(&rect, 4)), usize::from(u16_at(&rect, 6)));
                assert!(x + w <= usize::from(self.width) && y + h <= usize::from(self.height));
                let encoding = u32_at(&rect, 8) as i32;
                let pixels = match encoding {
                    RAW => self.read(w * h * 4).await,
                    ZLIB => {
                        let len = self.read_u32().await as usize;
                        let data = self.read(len).await;
                        let before = self.inflate.total_in();
                        let mut pixels = Vec::with_capacity(w * h * 4 + 64);
                        self.inflate
                            .decompress_vec(&data, &mut pixels, FlushDecompress::Sync)
                            .expect("valid zlib stream");
                        assert_eq!(self.inflate.total_in() - before, len as u64);
                        pixels
                    }
                    other => panic!("unexpected encoding {other}"),
                };
                assert_eq!(pixels.len(), w * h * 4);
                let stride = usize::from(self.width) * 4;
                for (row, line) in pixels.chunks_exact(w * 4).enumerate() {
                    let at = (y + row) * stride + x * 4;
                    self.screen[at..at + w * 4].copy_from_slice(line);
                }
                used.push(encoding);
            }
            used
        }

        fn assert_screen(&self, rgb: impl Fn(u16, u16) -> [u8; 3]) {
            for y in 0..self.height {
                for x in 0..self.width {
                    let at = (usize::from(y) * usize::from(self.width) + usize::from(x)) * 4;
                    let [b, g, r] = [self.screen[at], self.screen[at + 1], self.screen[at + 2]];
                    assert_eq!([r, g, b], rgb(x, y), "pixel {x},{y}");
                }
            }
        }

        fn assert_quiet(&mut self) {
            assert!(self.bytes.is_empty());
            assert!(matches!(self.rx.try_recv(), Err(TryRecvError::Empty)));
        }

        async fn finish(self) -> io::Result<()> {
            tokio::time::timeout(WAIT, self.task)
                .await
                .expect("session ends in time")
                .expect("session did not panic")
        }
    }

    #[tokio::test]
    async fn serves_raw_updates_on_request_and_change() {
        let (record, mut events) = recorder();
        // Larger than one `rfb` frame when raw.
        let mut viewer = start(200, 100, record);
        viewer.handshake().await;
        viewer.send(&pixel_format(FORMAT)).await;
        // noVNC lists more encodings; Raw comes before Zlib here.
        viewer.send(&encodings(&[16, RAW, ZLIB, -223, -224])).await;
        viewer.send(&request(false, 0, 0, 200, 100)).await;
        // No capture yet: the request waits while input keeps flowing.
        viewer.send(&pointer(1, 10, 20)).await;
        assert_eq!(
            event(&mut events).await,
            Input::Pointer {
                mask: 1,
                x: 10,
                y: 20
            }
        );
        viewer.assert_quiet();

        viewer
            .frames
            .send_replace(Some(picture(200, 100, gradient)));
        assert!(viewer.update().await.iter().all(|&e| e == RAW));
        viewer.assert_screen(gradient);

        // Nothing changed: the incremental request waits for the next frame
        // without holding up keys and pointer.
        viewer.send(&request(true, 0, 0, 200, 100)).await;
        viewer.send(&key(true, 0x61)).await;
        viewer.send(&key(false, 0x61)).await;
        viewer.send(&key(false, VOID_SYMBOL)).await;
        assert_eq!(
            event(&mut events).await,
            Input::Key {
                down: true,
                keysym: 0x61
            }
        );
        assert_eq!(
            event(&mut events).await,
            Input::Key {
                down: false,
                keysym: 0x61
            }
        );
        assert_eq!(
            event(&mut events).await,
            Input::Key {
                down: false,
                keysym: VOID_SYMBOL
            }
        );
        viewer.assert_quiet();

        viewer.frames.send_replace(Some(picture(200, 100, marked)));
        viewer.update().await;
        viewer.assert_screen(marked);

        let Viewer { input, task, .. } = viewer;
        drop(input);
        let ended = tokio::time::timeout(WAIT, task)
            .await
            .expect("ends in time");
        assert!(
            ended.expect("no panic").is_ok(),
            "closing the input ends cleanly"
        );
    }

    #[tokio::test]
    async fn serves_zlib_updates_from_fragmented_and_coalesced_input() {
        let (record, mut events) = recorder();
        let mut viewer = start(64, 48, record);
        viewer.frames.send_replace(Some(picture(64, 48, gradient)));
        assert_eq!(viewer.read(12).await, VERSION);
        // The whole client side of the handshake, split mid-version and
        // then coalesced with the following messages.
        viewer.send(&VERSION[..5]).await;
        viewer.send(&[&VERSION[5..], &[NO_AUTH, 0]].concat()).await;
        assert_eq!(viewer.read(2).await, [1, NO_AUTH]);
        assert_eq!(viewer.read_u32().await, 0);
        viewer.server_init().await;

        let mut messages = pixel_format(FORMAT);
        messages.extend(encodings(&[7, 16, ZLIB, 5, RAW, -239]));
        messages.extend(request(false, 0, 0, 64, 48));
        messages.extend(pointer(4, 63, 47));
        let (first, rest) = messages.split_at(29);
        viewer.send(first).await;
        for byte in rest {
            viewer.send(&[*byte]).await;
        }
        assert_eq!(
            event(&mut events).await,
            Input::Pointer {
                mask: 4,
                x: 63,
                y: 47
            }
        );
        assert!(viewer.update().await.iter().all(|&e| e == ZLIB));
        viewer.assert_screen(gradient);

        // The second update continues the same zlib stream.
        viewer.send(&request(true, 0, 0, 64, 48)).await;
        viewer.frames.send_replace(Some(picture(64, 48, marked)));
        assert!(viewer.update().await.iter().all(|&e| e == ZLIB));
        viewer.assert_screen(marked);
    }

    #[tokio::test]
    async fn clamps_the_pointer_and_discards_clipboard_text() {
        let (record, mut events) = recorder();
        let mut viewer = start(32, 16, record);
        viewer.handshake().await;
        let mut first = cut_text(10);
        first.extend_from_slice(b"sec");
        viewer.send(&first).await;
        let mut second = b"ret-pw".to_vec();
        second.extend(pointer(2, 999, 16));
        viewer.send(b"!").await;
        viewer.send(&second).await;
        assert_eq!(
            event(&mut events).await,
            Input::Pointer {
                mask: 2,
                x: 31,
                y: 15
            }
        );
        viewer.send(&cut_text(0)).await;
        viewer.send(&key(true, 0xff0d)).await;
        assert_eq!(
            event(&mut events).await,
            Input::Key {
                down: true,
                keysym: 0xff0d
            }
        );
        assert!(events.try_recv().is_err(), "clipboard text is no input");
        viewer.assert_quiet();
    }

    #[tokio::test]
    async fn rejects_protocol_violations() {
        let mut colour_map = FORMAT;
        colour_map[3] = 0;
        let cases: [(&str, bool, Vec<u8>); 8] = [
            ("version 3.3", false, b"RFB 003.003\n".to_vec()),
            ("garbage version", false, b"GET / HTTP/1".to_vec()),
            ("unknown message", true, vec![7, 0, 0, 0]),
            (
                "request past the right edge",
                true,
                request(true, 1, 0, 40, 30),
            ),
            (
                "request past the bottom edge",
                true,
                request(false, 0, 30, 1, 1),
            ),
            ("extended clipboard", true, cut_text(0xffff_fff0)),
            ("colour map format", true, pixel_format(colour_map)),
            (
                "continuous updates not offered",
                true,
                vec![150, 1, 0, 0, 0, 0, 0, 8, 0, 8],
            ),
        ];
        for (name, handshake, bytes) in cases {
            let (record, _events) = recorder();
            let mut viewer = start(40, 30, record);
            if handshake {
                viewer.handshake().await;
            } else {
                assert_eq!(viewer.read(12).await, VERSION);
            }
            viewer.send(&bytes).await;
            let error = viewer.finish().await.expect_err(name);
            assert_eq!(error.kind(), io::ErrorKind::InvalidData, "{name}");
        }

        let (record, _events) = recorder();
        let mut viewer = start(40, 30, record);
        assert_eq!(viewer.read(12).await, VERSION);
        viewer.send(VERSION).await;
        assert_eq!(viewer.read(2).await, [1, NO_AUTH]);
        viewer.send(&[2]).await;
        let error = viewer.finish().await.expect_err("VNC authentication");
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    }

    #[tokio::test]
    async fn rejects_an_empty_framebuffer_before_the_greeting() {
        for (width, height) in [(0, 10), (10, 0)] {
            let (record, _events) = recorder();
            let mut viewer = start(width, height, record);
            let error = tokio::time::timeout(WAIT, &mut viewer.task)
                .await
                .expect("ends in time")
                .expect("no panic")
                .expect_err("empty framebuffer");
            assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
            assert!(viewer.rx.recv().await.is_none(), "no greeting");
        }
    }

    #[tokio::test]
    async fn stops_when_capture_stops() {
        // Before the handshake completes.
        let (record, _events) = recorder();
        let mut viewer = start(8, 8, record);
        assert_eq!(viewer.read(12).await, VERSION);
        let Viewer {
            frames,
            task,
            input,
            ..
        } = viewer;
        drop(frames);
        let ended = tokio::time::timeout(WAIT, task)
            .await
            .expect("ends in time");
        assert!(ended.expect("no panic").is_err());
        drop(input);

        // While an update request waits for the first frame.
        let (record, _events) = recorder();
        let mut viewer = start(8, 8, record);
        viewer.handshake().await;
        viewer.send(&request(false, 0, 0, 8, 8)).await;
        let Viewer {
            frames,
            task,
            input,
            ..
        } = viewer;
        drop(frames);
        let ended = tokio::time::timeout(WAIT, task)
            .await
            .expect("ends in time");
        assert!(ended.expect("no panic").is_err());
        drop(input);
    }

    #[tokio::test]
    async fn stops_on_a_frame_of_the_wrong_size() {
        let (record, _events) = recorder();
        let mut viewer = start(8, 8, record);
        viewer.handshake().await;
        viewer.send(&request(false, 0, 0, 8, 8)).await;
        viewer.frames.send_replace(Some(picture(8, 7, gradient)));
        assert!(viewer.finish().await.is_err());
    }

    #[tokio::test]
    async fn stops_when_input_cannot_be_delivered() {
        let mut viewer = start(8, 8, |_| Err(io::Error::other("denied")));
        viewer.handshake().await;
        viewer.send(&key(true, 0x61)).await;
        let error = viewer.finish().await.expect_err("input refused");
        assert_eq!(error.kind(), io::ErrorKind::Other);
    }
}
