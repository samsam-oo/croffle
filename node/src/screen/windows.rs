//! One locally approved Windows desktop. The blocking worker owns both the
//! prompt and the desktop. Dropping the viewer drops the sole frame receiver:
//! even a late Yes cannot start a capture or authorize a later viewer.

#[cfg(windows)]
mod desktop;
mod input;

use std::sync::Arc;
use std::time::Instant;

use tokio::sync::watch;

type Frames = watch::Sender<Option<Arc<[u8]>>>;

#[derive(Clone)]
struct Request {
    latest: Frames,
    deadline: Instant,
}

impl Request {
    fn pending(&self) -> bool {
        !self.latest.is_closed() && Instant::now() < self.deadline
    }

    fn approve(
        self,
        interactive: impl Fn() -> bool,
        ask: impl FnOnce(&Self) -> bool,
    ) -> Option<Frames> {
        if self.pending() && interactive() && ask(&self) && self.pending() && interactive() {
            Some(self.latest)
        } else {
            None
        }
    }
}

#[cfg(windows)]
pub(super) async fn serve(
    id: u64,
    input: &mut tokio::sync::mpsc::Receiver<Vec<u8>>,
    tx: &tokio::sync::mpsc::Sender<crate::wire::Frame>,
) {
    use std::sync::{Mutex, mpsc};
    use std::time::Duration;

    use super::{control, rfb};

    // Do not overlap a cancelled worker (including its dialog or key-ups)
    // with a fresh request, even across engine reconnects. Never wait for it.
    static DESKTOP: Mutex<()> = Mutex::new(());
    let (latest, frames) = watch::channel(None);
    let request = Request {
        latest,
        deadline: Instant::now() + Duration::from_secs(8),
    };
    let (ready, first) = tokio::sync::oneshot::channel();
    let (send, events) = mpsc::sync_channel(128);
    tokio::task::spawn_blocking(move || {
        let Ok(_exclusive) = DESKTOP.try_lock() else {
            return;
        };
        if let Some(latest) = request.approve(desktop::interactive, desktop::ask) {
            // Any failure drops the sender, terminating the RFB session.
            let _ = desktop::share(latest, ready, events);
        }
    });

    // The engine waits ten seconds. Refuse premature RFB data rather than
    // replaying anything received before permission and the first frame.
    let start = async {
        let size = first.await.ok()?;
        Some((size, tx.reserve().await.ok()?))
    };
    let ((width, height), permit) = tokio::select! {
        biased;
        _ = input.recv() => return,
        _ = tx.closed() => return,
        result = tokio::time::timeout(Duration::from_secs(9), start) => match result {
            Ok(Some(open)) => open,
            _ => return,
        },
    };
    if frames.has_changed().is_err() {
        return;
    }
    permit.send(control("opened", id));
    let _ = rfb::serve(id, input, tx, width, height, frames, move |event| {
        send.try_send(event)
            .map_err(|_| std::io::Error::other("desktop stopped or input stalled"))
    })
    .await;
}

/// Primary display pixels to a bounded BGRA framebuffer. Compute horizontal
/// samples once: the capture library returns full-size top-down RGBA rows.
struct Layout {
    source: (u32, u32),
    width: u16,
    height: u16,
    columns: Vec<usize>,
}

impl Layout {
    fn new(width: u32, height: u32) -> Option<Self> {
        // Bound the full-resolution capture as well as the encoded frame.
        if width == 0 || height == 0 || width.checked_mul(height)? > 8192 * 4320 {
            return None;
        }
        let scale = (1280.0 / f64::from(width))
            .min(800.0 / f64::from(height))
            .min(1.0);
        let side = |n| (f64::from(n) * scale).round().max(1.0) as u16;
        let (w, h) = (side(width), side(height));
        let columns = (0..w).map(|x| sample(x, w, width) * 4).collect();
        Some(Self {
            source: (width, height),
            width: w,
            height: h,
            columns,
        })
    }

    fn render(&self, rgba: &[u8], bgra: &mut [u8], cursor: Option<(i32, i32)>) {
        let (width, height) = self.source;
        let stride = usize::from(self.width) * 4;
        for (y, row) in bgra.chunks_exact_mut(stride).enumerate() {
            let offset = sample(y as u16, self.height, height) * width as usize * 4;
            let source = &rgba[offset..];
            for (pixel, &i) in row.as_chunks_mut::<4>().0.iter_mut().zip(&self.columns) {
                pixel.copy_from_slice(&[source[i + 2], source[i + 1], source[i], 255]);
            }
        }
        // GDI omits the cursor. Mark its hotspot only while visible on this
        // display; do not disclose positions on the other displays.
        if let Some((x, y)) = cursor
            && x >= 0
            && y >= 0
            && (x as u32) < width
            && (y as u32) < height
        {
            let x = (i64::from(x) * i64::from(self.width) / i64::from(width)) as i32;
            let y = (i64::from(y) * i64::from(self.height) / i64::from(height)) as i32;
            for dy in -6i32..=6 {
                for dx in -6i32..=6 {
                    let edge = dx.abs().min(dy.abs());
                    let (px, py) = (x + dx, y + dy);
                    if edge > 1
                        || !(0..i32::from(self.width)).contains(&px)
                        || !(0..i32::from(self.height)).contains(&py)
                    {
                        continue;
                    }
                    let offset = py as usize * stride + px as usize * 4;
                    bgra[offset..offset + 3].fill(if edge == 0 { 255 } else { 0 });
                }
            }
        }
    }
}

/// Sample the centre of a framebuffer pixel in source coordinates.
fn sample(pixel: u16, length: u16, source: u32) -> usize {
    ((2 * u64::from(pixel) + 1) * u64::from(source) / (2 * u64::from(length))) as usize
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::time::Duration;

    use super::*;

    fn request() -> (Request, watch::Receiver<Option<Arc<[u8]>>>) {
        let (latest, frames) = watch::channel(None);
        (
            Request {
                latest,
                deadline: Instant::now() + Duration::from_secs(60),
            },
            frames,
        )
    }

    #[test]
    fn no_capture_after_refusal_disconnect_timeout_or_lock_during_consent() {
        let (pending, _frames) = request();
        assert!(pending.approve(|| true, |_| false).is_none());
        let (pending, viewer) = request();
        assert!(
            pending
                .approve(
                    || true,
                    |_| {
                        drop(viewer);
                        true
                    }
                )
                .is_none()
        );
        let (mut pending, _frames) = request();
        pending.deadline = Instant::now();
        assert!(
            pending
                .approve(|| true, |_| panic!("expired prompt"))
                .is_none()
        );
        let (pending, _frames) = request();
        let unlocked = Cell::new(true);
        assert!(
            pending
                .approve(
                    || unlocked.get(),
                    |_| {
                        unlocked.set(false);
                        true
                    }
                )
                .is_none()
        );
    }

    #[test]
    fn approval_cannot_publish_to_a_replacement_viewer() {
        let (pending, viewer) = request();
        let approved = pending.approve(|| true, |_| true).expect("consent");
        drop(viewer);
        let (next, replacement) = request();
        assert!(approved.send(Some(Arc::from([1, 2, 3, 4]))).is_err());
        assert!(!replacement.has_changed().expect("pending"));
        assert!(
            next.approve(|| false, |_| panic!("locked desktop"))
                .is_none()
        );
    }

    #[test]
    fn scales_portrait_and_landscape_and_preserves_pixel_order() {
        for (source, expected) in [
            ((3840, 2160), (1280, 720)),
            ((1080, 1920), (450, 800)),
            ((2, 1), (2, 1)),
        ] {
            let layout = Layout::new(source.0, source.1).expect("display");
            assert_eq!((layout.width, layout.height), expected);
        }
        assert!(Layout::new(0, 1080).is_none());
        assert!(Layout::new(u32::MAX, 2).is_none());
        let layout = Layout::new(2, 1).expect("display");
        let colors = [1, 2, 3, 4, 5, 6, 7, 8];
        let mut bgra = [0; 8];
        layout.render(&colors, &mut bgra, Some((-1, 0)));
        assert_eq!(bgra, [3, 2, 1, 255, 7, 6, 5, 255]);
        layout.render(&colors, &mut bgra, Some((1, 0)));
        assert_eq!(&bgra[4..], &[255; 4]);
    }
}
