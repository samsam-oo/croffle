//! The built-in screen on macOS: captures the primary display with
//! ScreenCaptureKit and serves it over [`rfb`], replaying the viewer's
//! input through [`input`].
//!
//! The display is captured at its aspect ratio within [`MAX_WIDTH`] by
//! [`MAX_HEIGHT`] logical points, cursor included, at most [`FRAME_RATE`]
//! times a second. ScreenCaptureKit delivers a complete frame only when the
//! picture changed and marks the others idle, so a still screen stays live
//! and costs nothing after the first frame. Each complete frame is rendered
//! on ScreenCaptureKit's own queue into tightly packed BGRA and published
//! as the latest value of a watch channel; older frames are simply
//! replaced, and their buffers are reused once nobody holds them.
//!
//! Every `open` checks Screen Recording, requesting it only the first time
//! it is missing. Without it the stream ends before `opened`. It also ends
//! at once, by closing the watch channel, when the capture fails, a frame
//! cannot be read, ScreenCaptureKit stops, or the display goes blank or
//! capture is suspended (display asleep, screen locked): a picture that no
//! longer matches the screen is never left open to input. Ending or
//! cancelling the session stops the capture; no frame is published after
//! that. Failures are reported on stderr in fixed wording that names the
//! step and what the operator can do; ScreenCaptureKit's error text,
//! pixels, and input never are.
//!
//! [`rfb`]: super::rfb
//! [`input`]: super::input

use std::io;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use core_graphics::access::ScreenCaptureAccess;
use core_graphics::display::{CGDirectDisplayID, CGDisplay};
use screencapturekit::cm::{
    CMSampleBuffer, CMSampleBufferExt, CMSampleBufferSCExt, CMTime, SCFrameStatus,
};
use screencapturekit::error::SCError;
use screencapturekit::screenshot_manager::CGImageExt;
use screencapturekit::shareable_content::SCShareableContent;
use screencapturekit::stream::ErrorHandler;
use screencapturekit::stream::configuration::{PixelFormat, SCStreamConfiguration};
use screencapturekit::stream::content_filter::SCContentFilter;
use screencapturekit::stream::output_type::SCStreamOutputType;
use screencapturekit::stream::sc_stream::SCStream;
use tokio::sync::{mpsc, watch};

use super::input::Controller;
use super::permission::PromptOnce;
use super::{control, rfb};
use crate::wire::Frame;

/// Largest framebuffer, in logical points; the display is scaled down to
/// fit, keeping its aspect ratio, and never scaled up.
const MAX_WIDTH: f64 = 1280.0;
const MAX_HEIGHT: f64 = 800.0;
/// Most frames captured per second.
const FRAME_RATE: i32 = 20;
/// Time the capture has to deliver its first frame before the stream is
/// given up.
const FIRST_FRAME_TIMEOUT: Duration = Duration::from_secs(5);
/// Frame buffers kept for reuse besides the published one.
const SPARE_BUFFERS: usize = 2;

/// The latest frame, as [`rfb::serve`] reads it.
type Latest = Option<Arc<[u8]>>;

/// Captures the primary display and serves it to the viewer on `input` and
/// `tx` until either ends or capture fails. Sends `opened` once the first
/// frame arrived, but never `close`.
pub(super) async fn serve(
    id: u64,
    input: &mut mpsc::Receiver<Vec<u8>>,
    tx: &mpsc::Sender<Frame>,
) -> io::Result<()> {
    let display = CGDisplay::main();
    let bounds = display.bounds();
    let Some((width, height)) = fit(bounds.size.width, bounds.size.height) else {
        report("the primary display reports no usable size; the stream was closed");
        return Err(io::Error::other("primary display has no usable size"));
    };
    let (latest, mut frames) = watch::channel(None);
    let sink = Arc::new(Sink::new(latest, width, height));
    // Starting blocks on ScreenCaptureKit's completion handlers. If this
    // future is cancelled meanwhile, the returned capture is dropped, and
    // so stopped, as soon as it exists.
    let capture = tokio::task::spawn_blocking(move || start(sink, display.id, width, height))
        .await
        .map_err(io::Error::other)??;
    let first = tokio::time::timeout(FIRST_FRAME_TIMEOUT, async {
        frames.wait_for(Option::is_some).await.is_ok()
    })
    .await;
    match first {
        Ok(true) => {}
        Ok(false) => return Err(io::Error::other("screen capture stopped")),
        Err(_) => {
            report("the display delivered no picture in time; the stream was closed");
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "no frame from the display",
            ));
        }
    }
    if tx.send(control("opened", id)).await.is_err() {
        return Ok(());
    }
    let mut controller = Controller::new(width, height, bounds);
    let served = rfb::serve(id, input, tx, width, height, frames, move |event| {
        controller.handle(event)
    })
    .await;
    drop(capture);
    served
}

/// Scales a `width` by `height` point display down to fit [`MAX_WIDTH`] by
/// [`MAX_HEIGHT`], keeping its aspect ratio; `None` for a size that is not
/// at least one point each way.
fn fit(width: f64, height: f64) -> Option<(u16, u16)> {
    if !(width.is_finite() && height.is_finite() && width >= 1.0 && height >= 1.0) {
        return None;
    }
    let scale = (MAX_WIDTH / width).min(MAX_HEIGHT / height).min(1.0);
    // Both results lie in 1..=1280, so the conversions are exact.
    let side = |length: f64| (length * scale).round().max(1.0) as u16;
    Some((side(width), side(height)))
}

/// Checks Screen Recording, then starts capturing `display` at `width` by
/// `height` into `sink`. Blocks until ScreenCaptureKit answers.
fn start(
    sink: Arc<Sink>,
    display: CGDirectDisplayID,
    width: u16,
    height: u16,
) -> io::Result<Capture> {
    static RECORDING: PromptOnce = PromptOnce::new();
    let access = ScreenCaptureAccess;
    if !RECORDING.allowed(|| access.preflight(), || access.request()) {
        report(
            "Screen Recording is not allowed; allow it for croffle, or the terminal \
             app if you started it there, in System Settings > Privacy & Security, \
             then restart it with `croffle daemon restart` (or start `croffle run` \
             again)",
        );
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "Screen Recording is not allowed",
        ));
    }
    let content = SCShareableContent::get().map_err(|_| {
        failed(
            "the displays could not be listed for capture; check that Screen \
             Recording is allowed for croffle, or the terminal app if you started \
             it there, then restart it with `croffle daemon restart` (or start \
             `croffle run` again)",
        )
    })?;
    let Some(target) = content
        .displays()
        .into_iter()
        .find(|candidate| candidate.display_id() == display)
    else {
        report("the primary display is not available for capture; the stream was closed");
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "primary display not available",
        ));
    };
    let filter = SCContentFilter::create()
        .with_display(&target)
        .with_excluding_windows(&[])
        .build()
        .map_err(|_| failed("the primary display could not be selected for capture"))?;
    let configuration = SCStreamConfiguration::new()
        .with_width(u32::from(width))
        .with_height(u32::from(height))
        .with_pixel_format(PixelFormat::BGRA)
        .with_shows_cursor(true)
        .with_minimum_frame_interval(&CMTime::new(1, FRAME_RATE))
        .with_queue_depth(3);
    let stopped = Arc::clone(&sink);
    let delegate = ErrorHandler::new(move |_: SCError| {
        stopped.fail(
            "macOS stopped the screen capture (Screen Recording turned off or \
             sharing stopped); open the screen again",
        );
    });
    let mut stream = SCStream::new_with_delegate(&filter, &configuration, delegate)
        .map_err(|_| failed("the screen capture stream could not be created"))?;
    let frames = Arc::clone(&sink);
    stream
        .add_output_handler(
            move |sample: CMSampleBuffer, kind: SCStreamOutputType| {
                if kind == SCStreamOutputType::Screen {
                    frames.receive(&sample);
                }
            },
            SCStreamOutputType::Screen,
        )
        .map_err(|_| failed("the screen capture output could not be attached"))?;
    // The capture is assembled first so that a failed start is torn down
    // like any other.
    let capture = Capture {
        stream: Some(stream),
        sink,
    };
    if let Some(stream) = capture.stream.as_ref() {
        stream.start_capture().map_err(|_| {
            failed(
                "screen capture could not start; check that Screen Recording is \
                 allowed for croffle, or the terminal app if you started it there, \
                 then restart it with `croffle daemon restart` (or start \
                 `croffle run` again)",
            )
        })?;
    }
    Ok(capture)
}

/// A running capture; dropping it stops publishing frames, then stops the
/// stream.
struct Capture {
    stream: Option<SCStream>,
    sink: Arc<Sink>,
}

impl Drop for Capture {
    fn drop(&mut self) {
        self.sink.close();
        let Some(stream) = self.stream.take() else {
            return;
        };
        // Stopping waits for ScreenCaptureKit; keep it off async workers.
        let stop = move || {
            // A stream that fails to stop is released with `stream` anyway.
            let _ = stream.stop_capture();
        };
        match tokio::runtime::Handle::try_current() {
            Ok(runtime) => drop(runtime.spawn_blocking(stop)),
            Err(_) => stop(),
        }
    }
}

/// Where frames go: the watch channel while the capture is live, nothing
/// once it was closed. The lock also orders closing after any frame being
/// published, so nothing is published after [`Sink::close`] returns.
struct Sink {
    feed: Mutex<Option<Feed>>,
}

struct Feed {
    latest: watch::Sender<Latest>,
    width: usize,
    height: usize,
    /// Earlier frame buffers, reused once no reader holds them.
    spare: Vec<Arc<[u8]>>,
}

impl Sink {
    fn new(latest: watch::Sender<Latest>, width: u16, height: u16) -> Self {
        Self {
            feed: Mutex::new(Some(Feed {
                latest,
                width: usize::from(width),
                height: usize::from(height),
                spare: Vec::with_capacity(SPARE_BUFFERS + 1),
            })),
        }
    }

    /// Handles one frame from ScreenCaptureKit. A complete frame is
    /// published; an idle one means nothing changed and keeps the last
    /// picture live; the stream's first frame is published if it carries a
    /// picture and skipped if not. A blank, suspended, stopped, or
    /// unrecognized frame, or a complete one that cannot be read, closes
    /// the sink so the stale picture is not left open to input.
    fn receive(&self, sample: &CMSampleBuffer) {
        let required = match sample.frame_status() {
            Some(SCFrameStatus::Complete) => true,
            Some(SCFrameStatus::Started) => false,
            Some(SCFrameStatus::Idle) => return,
            Some(SCFrameStatus::Blank | SCFrameStatus::Suspended) => {
                self.fail(
                    "the display is asleep or locked, or capture was paused; the \
                     stream was closed, open the screen again once the display is \
                     awake and unlocked",
                );
                return;
            }
            _ => {
                self.fail("screen capture stopped; open the screen again");
                return;
            }
        };
        let mut feed = self.feed.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(live) = feed.as_mut() else {
            return;
        };
        if live.publish(sample).is_none() && required {
            *feed = None;
            drop(feed);
            report("a screen frame could not be read; open the screen again");
        }
    }

    /// Closes the sink and, unless it was already closed, reports why on
    /// stderr.
    fn fail(&self, message: &str) {
        if self.close() {
            report(message);
        }
    }

    /// Stops publishing and closes the watch channel, which ends the
    /// session reading it. Returns whether the sink was still open.
    fn close(&self) -> bool {
        let feed = self
            .feed
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        feed.is_some()
    }
}

impl Feed {
    /// Renders `sample` as tightly packed BGRA into a free buffer and makes
    /// it the latest frame; `None` if it has the wrong size or cannot be
    /// rendered.
    fn publish(&mut self, sample: &CMSampleBuffer) -> Option<()> {
        let image = sample.cg_image().ok()?;
        if image.width() != self.width || image.height() != self.height {
            return None;
        }
        let length = self.width.checked_mul(self.height)?.checked_mul(4)?;
        let mut buffer = match self
            .spare
            .iter_mut()
            .position(|buffer| Arc::get_mut(buffer).is_some())
        {
            Some(index) => self.spare.swap_remove(index),
            None => std::iter::repeat_n(0, length).collect(),
        };
        let pixels = Arc::get_mut(&mut buffer)?;
        if image.bgra_data_into(pixels).ok()? != length {
            return None;
        }
        if let Some(previous) = self.latest.send_replace(Some(buffer)) {
            if self.spare.len() == SPARE_BUFFERS {
                self.spare.remove(0);
            }
            self.spare.push(previous);
        }
        Some(())
    }
}

/// Reports the failed start step on stderr and turns it into an error.
/// ScreenCaptureKit's own error text is not passed on.
fn failed(message: &str) -> io::Error {
    report(message);
    io::Error::other("screen capture could not start")
}

/// One line on stderr for the operator, in fixed wording; never screen
/// contents, input, or framework error text.
fn report(message: &str) {
    eprintln!("croffle node: {message}");
}
