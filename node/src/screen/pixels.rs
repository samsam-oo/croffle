//! RFB framebuffer updates for the native screen: converts tightly packed
//! BGRA frames into the client's pixel format (the server default or the one
//! noVNC asks for) and encodes them as Raw or zlib rectangles.
//!
//! The first update, every non-incremental request, and the first update
//! after a pixel format change cover the whole screen. Incremental updates
//! send only the changed parts: the frame is compared with the last one sent
//! in tiles of [`TILE`] pixels, each dirty tile is shrunk to the changed
//! pixels inside it, and neighbouring rectangles are merged when that wastes
//! almost nothing, so a moving cursor costs a few small rectangles instead
//! of a full frame.
//!
//! zlib rectangles share one deflate stream per [`Encoder`], flushed with a
//! sync flush after every rectangle, as the RFB zlib encoding requires: the
//! client keeps a single inflater for the whole connection. Nothing here
//! logs: frames are screen contents.

use std::io;
use std::sync::Arc;

use flate2::{Compress, Compression, FlushCompress};

/// RFB Raw encoding.
const RAW: i32 = 0;
/// RFB zlib encoding.
const ZLIB: i32 = 6;
/// Edge length, in pixels, of the tiles compared for incremental updates.
const TILE: usize = 64;
/// Above this many changed rectangles, one bounding rectangle is sent.
const MAX_RECTS: usize = 64;
/// Unchanged pixels two rectangles may add when merged into one, roughly
/// the cost of a rectangle header.
const MERGE_SLACK: usize = 32;

/// Encodes framebuffer updates for one RFB client; see the module
/// documentation.
pub(super) struct Encoder {
    width: usize,
    height: usize,
    format: Format,
    zlib: bool,
    /// Created on the first zlib rectangle and kept for the connection.
    deflate: Option<Compress>,
    /// Frame the client's framebuffer holds, if one was sent.
    last: Option<Arc<[u8]>>,
    dirty: Vec<bool>,
    rects: Vec<Rect>,
    pixels: Vec<u8>,
    out: Vec<u8>,
}

impl Encoder {
    /// Encoder for a `width` x `height` screen in the default server pixel
    /// format with Raw encoding.
    pub(super) fn new(width: u16, height: u16) -> Self {
        Self {
            width: usize::from(width),
            height: usize::from(height),
            format: Format::Bgrx,
            zlib: false,
            deflate: None,
            last: None,
            dirty: Vec::new(),
            rects: Vec::new(),
            pixels: Vec::new(),
            out: Vec::new(),
        }
    }

    /// Applies a client's `SetPixelFormat` body (the 16-byte pixel format).
    /// Only the two [`Format`]s are accepted; otherwise the current format
    /// stays and an [`io::ErrorKind::InvalidData`] error is returned. The
    /// next update covers the whole screen.
    pub(super) fn set_format(&mut self, format: [u8; 16]) -> io::Result<()> {
        self.format = Format::parse(format)?;
        self.last = None;
        Ok(())
    }

    /// Chooses zlib (when the client listed it in `SetEncodings`) or Raw for
    /// the following updates. The deflate stream survives switching back
    /// and forth.
    pub(super) fn set_zlib(&mut self, enabled: bool) {
        self.zlib = enabled;
    }

    /// Encodes one `FramebufferUpdate` message for `bgra` (tightly packed
    /// BGRA, alpha ignored). Returns an empty slice when `incremental` is
    /// set and nothing changed since the last update. A frame whose length
    /// does not match the screen is rejected with
    /// [`io::ErrorKind::InvalidData`] and leaves the encoder unchanged.
    pub(super) fn update(&mut self, bgra: Arc<[u8]>, incremental: bool) -> io::Result<&[u8]> {
        let expected = self
            .width
            .checked_mul(self.height)
            .and_then(|pixels| pixels.checked_mul(4));
        if expected != Some(bgra.len()) {
            return Err(invalid("frame size does not match the screen"));
        }
        self.out.clear();
        self.rects.clear();
        match self.last.as_ref().filter(|_| incremental) {
            Some(last) if Arc::ptr_eq(last, &bgra) => return Ok(&[]),
            Some(last) => {
                changes(
                    last,
                    &bgra,
                    self.width,
                    self.height,
                    &mut self.dirty,
                    &mut self.rects,
                );
                if self.rects.is_empty() {
                    return Ok(&[]);
                }
            }
            None => self.rects.push(Rect {
                x: 0,
                y: 0,
                w: self.width,
                h: self.height,
            }),
        }
        self.out.extend_from_slice(&[0, 0]);
        self.out
            .extend_from_slice(&be16(self.rects.len())?.to_be_bytes());
        for rect in &self.rects {
            for value in [rect.x, rect.y, rect.w, rect.h] {
                self.out.extend_from_slice(&be16(value)?.to_be_bytes());
            }
            if self.zlib && rect.w > 0 && rect.h > 0 {
                self.out.extend_from_slice(&ZLIB.to_be_bytes());
                let length_at = self.out.len();
                self.out.extend_from_slice(&[0; 4]);
                self.pixels.clear();
                self.format
                    .convert(&bgra, self.width, *rect, &mut self.pixels);
                let deflate = self
                    .deflate
                    .get_or_insert_with(|| Compress::new(Compression::fast(), true));
                deflate_sync(deflate, &self.pixels, &mut self.out)?;
                let length = u32::try_from(self.out.len() - length_at - 4)
                    .map_err(|_| invalid("compressed rectangle too large"))?;
                self.out[length_at..length_at + 4].copy_from_slice(&length.to_be_bytes());
            } else {
                self.out.extend_from_slice(&RAW.to_be_bytes());
                self.format.convert(&bgra, self.width, *rect, &mut self.out);
            }
        }
        self.last = Some(bgra);
        Ok(&self.out)
    }
}

/// A rectangle of the screen, in pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Rect {
    x: usize,
    y: usize,
    w: usize,
    h: usize,
}

impl Rect {
    fn area(self) -> usize {
        self.w * self.h
    }

    /// Smallest rectangle containing both.
    fn union(self, other: Self) -> Self {
        let x = self.x.min(other.x);
        let y = self.y.min(other.y);
        Self {
            x,
            y,
            w: (self.x + self.w).max(other.x + other.w) - x,
            h: (self.y + self.h).max(other.y + other.h) - y,
        }
    }
}

/// The client pixel formats served: 32 bits per pixel, depth 24,
/// little-endian true colour, channel maximum 255, green at bit 8.
#[derive(Clone, Copy)]
enum Format {
    /// Red at bit 16, blue at 0 (bytes B, G, R, 0): the server default.
    Bgrx,
    /// Red at bit 0, blue at 16 (bytes R, G, B, 0): what noVNC asks for.
    Rgbx,
}

/// `PIXEL_FORMAT` fields shared by both [`Format`]s: bits per pixel, depth,
/// big-endian and true-colour flags, and the red, green, and blue maximums.
const FORMAT_FIELDS: [u8; 10] = [32, 24, 0, 1, 0, 255, 0, 255, 0, 255];

impl Format {
    /// Parses an RFB `PIXEL_FORMAT`, ignoring its padding.
    fn parse(raw: [u8; 16]) -> io::Result<Self> {
        if raw[..10] != FORMAT_FIELDS {
            return Err(invalid("unsupported pixel format"));
        }
        match raw[10..13] {
            [16, 8, 0] => Ok(Self::Bgrx),
            [0, 8, 16] => Ok(Self::Rgbx),
            _ => Err(invalid("unsupported pixel format")),
        }
    }

    /// Appends `rect` of `frame` (BGRA, `stride` pixels per row) to `out` in
    /// this format.
    fn convert(self, frame: &[u8], stride: usize, rect: Rect, out: &mut Vec<u8>) {
        out.reserve(rect.w * rect.h * 4);
        for y in rect.y..rect.y + rect.h {
            let start = (y * stride + rect.x) * 4;
            for &[blue, green, red, _] in frame[start..start + rect.w * 4].as_chunks::<4>().0 {
                out.extend_from_slice(&match self {
                    Self::Bgrx => [blue, green, red, 0],
                    Self::Rgbx => [red, green, blue, 0],
                });
            }
        }
    }
}

/// Collects the rectangles in which `current` differs from `last` (both
/// BGRA, `width` x `height`) into `rects`, which must be empty.
fn changes(
    last: &[u8],
    current: &[u8],
    width: usize,
    height: usize,
    dirty: &mut Vec<bool>,
    rects: &mut Vec<Rect>,
) {
    let row_bytes = width * 4;
    let columns = width.div_ceil(TILE);
    dirty.clear();
    dirty.resize(columns * height.div_ceil(TILE), false);
    for y in 0..height {
        let row = y * row_bytes..(y + 1) * row_bytes;
        let (before, after) = (&last[row.clone()], &current[row]);
        if before == after {
            continue;
        }
        let tiles = &mut dirty[y / TILE * columns..(y / TILE + 1) * columns];
        for (column, tile) in tiles.iter_mut().enumerate() {
            let span = column * TILE * 4..(row_bytes).min((column + 1) * TILE * 4);
            if !*tile && before[span.clone()] != after[span] {
                *tile = true;
            }
        }
    }

    for (index, _) in dirty.iter().enumerate().filter(|(_, tile)| **tile) {
        let x = index % columns * TILE;
        let y = index / columns * TILE;
        let tile = Rect {
            x,
            y,
            w: TILE.min(width - x),
            h: TILE.min(height - y),
        };
        let mut rect = shrink(last, current, width, tile);
        while let Some(merge) = rects
            .iter()
            .position(|other| rect.union(*other).area() <= rect.area() + other.area() + MERGE_SLACK)
        {
            rect = rect.union(rects.swap_remove(merge));
        }
        rects.push(rect);
    }
    if rects.len() > MAX_RECTS {
        let bounds = rects
            .iter()
            .fold(rects[0], |bounds, rect| bounds.union(*rect));
        rects.clear();
        rects.push(bounds);
    }
}

/// Shrinks `area` to the bounding box of the pixels that differ between
/// `last` and `current` inside it; `area` must contain at least one.
fn shrink(last: &[u8], current: &[u8], width: usize, area: Rect) -> Rect {
    let (mut left, mut right) = (area.x + area.w, area.x);
    let (mut top, mut bottom) = (area.y + area.h, area.y);
    for y in area.y..area.y + area.h {
        let span = (y * width + area.x) * 4..(y * width + area.x + area.w) * 4;
        let mut pixels = last[span.clone()]
            .as_chunks::<4>()
            .0
            .iter()
            .zip(current[span].as_chunks::<4>().0);
        let Some(first) = pixels.clone().position(|(a, b)| a != b) else {
            continue;
        };
        let last_changed = pixels.rposition(|(a, b)| a != b).unwrap_or(first);
        left = left.min(area.x + first);
        right = right.max(area.x + last_changed + 1);
        top = top.min(y);
        bottom = y + 1;
    }
    if left >= right || top >= bottom {
        return area;
    }
    Rect {
        x: left,
        y: top,
        w: right - left,
        h: bottom - top,
    }
}

/// Compresses all of `input` into `out` and ends with a sync flush, so the
/// client can inflate the rectangle without later data.
fn deflate_sync(deflate: &mut Compress, input: &[u8], out: &mut Vec<u8>) -> io::Result<()> {
    let mut consumed = 0;
    loop {
        out.reserve(input.len() - consumed + input.len() / 64 + 64);
        let (before_in, before_out) = (deflate.total_in(), out.len());
        deflate
            .compress_vec(&input[consumed..], out, FlushCompress::Sync)
            .map_err(io::Error::other)?;
        consumed += usize::try_from(deflate.total_in() - before_in).map_err(io::Error::other)?;
        if consumed == input.len() && out.len() < out.capacity() {
            return Ok(());
        }
        if deflate.total_in() == before_in && out.len() == before_out {
            return Err(io::Error::other("zlib made no progress"));
        }
    }
}

fn be16(value: usize) -> io::Result<u16> {
    u16::try_from(value).map_err(|_| invalid("rectangle out of range"))
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{Decompress, FlushDecompress};

    const DEFAULT: [u8; 16] = [32, 24, 0, 1, 0, 255, 0, 255, 0, 255, 16, 8, 0, 0, 0, 0];
    /// What noVNC sends for depth 24.
    const NOVNC: [u8; 16] = [32, 24, 0, 1, 0, 255, 0, 255, 0, 255, 0, 8, 16, 0, 0, 0];

    /// A minimal RFB client: applies Raw and zlib rectangles (one inflate
    /// stream) to its own 32-bit framebuffer.
    struct Client {
        width: usize,
        framebuffer: Vec<u8>,
        inflate: Decompress,
        rects: Vec<(usize, usize, usize, usize)>,
    }

    impl Client {
        fn new(width: usize, height: usize) -> Self {
            Self {
                width,
                framebuffer: vec![0; width * height * 4],
                inflate: Decompress::new(true),
                rects: Vec::new(),
            }
        }

        fn apply(&mut self, mut message: &[u8]) {
            let mut take = |n: usize| {
                let (head, rest) = message.split_at(n);
                message = rest;
                head.to_vec()
            };
            let header = take(4);
            assert_eq!(header[..2], [0, 0]);
            self.rects.clear();
            for _ in 0..u16::from_be_bytes([header[2], header[3]]) {
                let rect = take(12);
                let field = |i: usize| usize::from(u16::from_be_bytes([rect[i], rect[i + 1]]));
                let (x, y, w, h) = (field(0), field(2), field(4), field(6));
                let pixels = match i32::from_be_bytes([rect[8], rect[9], rect[10], rect[11]]) {
                    RAW => take(w * h * 4),
                    ZLIB => {
                        let length = take(4);
                        let length =
                            u32::from_be_bytes([length[0], length[1], length[2], length[3]]);
                        let data = take(usize::try_from(length).expect("length fits"));
                        let mut pixels = Vec::with_capacity(w * h * 4 + 1);
                        let before = self.inflate.total_in();
                        self.inflate
                            .decompress_vec(&data, &mut pixels, FlushDecompress::Sync)
                            .expect("valid zlib data");
                        assert_eq!(self.inflate.total_in() - before, data.len() as u64);
                        pixels
                    }
                    other => panic!("unexpected encoding {other}"),
                };
                assert_eq!(pixels.len(), w * h * 4);
                for (row, line) in pixels.chunks_exact(w * 4).enumerate() {
                    let start = ((y + row) * self.width + x) * 4;
                    self.framebuffer[start..start + line.len()].copy_from_slice(line);
                }
                self.rects.push((x, y, w, h));
            }
            assert!(message.is_empty(), "trailing bytes in update");
        }
    }

    /// The BGRA `frame` as a client holds it in the default format or, with
    /// `novnc`, in noVNC's.
    fn expected(frame: &[u8], novnc: bool) -> Vec<u8> {
        frame
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|p| match novnc {
                false => [p[0], p[1], p[2], 0],
                true => [p[2], p[1], p[0], 0],
            })
            .collect()
    }

    /// Deterministic pseudo-random BGRA frame.
    fn noise(width: usize, height: usize, seed: u32) -> Vec<u8> {
        let mut state = seed.wrapping_mul(2_654_435_761).wrapping_add(1);
        (0..width * height * 4)
            .map(|_| {
                state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                state.to_be_bytes()[1]
            })
            .collect()
    }

    fn paint(frame: &mut [u8], width: usize, rect: (usize, usize, usize, usize), bgra: [u8; 4]) {
        let (x, y, w, h) = rect;
        for row in y..y + h {
            for column in x..x + w {
                let at = (row * width + column) * 4;
                frame[at..at + 4].copy_from_slice(&bgra);
            }
        }
    }

    #[test]
    fn colours_follow_the_negotiated_format() -> io::Result<()> {
        let mut encoder = Encoder::new(3, 1);
        // Red, green, and blue; alpha is ignored.
        let frame: Arc<[u8]> = Arc::from(vec![0, 0, 255, 255, 0, 255, 0, 7, 255, 0, 0, 0]);
        assert_eq!(
            encoder.update(frame.clone(), true)?,
            [
                0, 0, 0, 1, // FramebufferUpdate, one rectangle
                0, 0, 0, 0, 0, 3, 0, 1, 0, 0, 0, 0, // 3x1 at 0,0, Raw
                0, 0, 255, 0, 0, 255, 0, 0, 255, 0, 0, 0,
            ]
        );
        let mut padded = NOVNC;
        padded[13..].copy_from_slice(&[1, 2, 3]);
        encoder.set_format(padded)?;
        assert_eq!(
            encoder.update(frame, true)?[16..],
            [255, 0, 0, 0, 0, 255, 0, 0, 0, 0, 255, 0]
        );
        Ok(())
    }

    #[test]
    fn other_formats_are_rejected_and_the_old_one_kept() -> io::Result<()> {
        let mut encoder = Encoder::new(1, 1);
        // Colour map, 16 bits per pixel, big-endian, 5-bit red, green at 0.
        for (at, value) in [(3, 0), (0, 16), (2, 1), (5, 31), (11, 0)] {
            let mut format = DEFAULT;
            format[at] = value;
            let error = encoder.set_format(format).err();
            assert_eq!(error.map(|e| e.kind()), Some(io::ErrorKind::InvalidData));
        }
        assert_eq!(
            encoder.update(Arc::from(vec![1, 2, 3, 4]), false)?[16..],
            [1, 2, 3, 0]
        );
        Ok(())
    }

    #[test]
    fn frames_of_the_wrong_size_are_rejected() -> io::Result<()> {
        let mut encoder = Encoder::new(2, 2);
        for length in [0, 15, 17] {
            let error = encoder.update(Arc::from(vec![0; length]), false).err();
            assert_eq!(error.map(|e| e.kind()), Some(io::ErrorKind::InvalidData));
        }
        // Nothing was sent yet, so an incremental request still gets a frame.
        assert!(!encoder.update(Arc::from(vec![0; 16]), true)?.is_empty());
        Ok(())
    }

    #[test]
    fn unchanged_frames_send_nothing_unless_requested_in_full() -> io::Result<()> {
        let mut encoder = Encoder::new(4, 4);
        let frame: Arc<[u8]> = Arc::from(noise(4, 4, 1));
        assert!(!encoder.update(frame.clone(), true)?.is_empty());
        assert!(encoder.update(frame.clone(), true)?.is_empty());
        assert!(encoder.update(Arc::from(frame.to_vec()), true)?.is_empty());
        assert_eq!(
            encoder.update(frame.clone(), false)?.len(),
            4 + 12 + 4 * 4 * 4
        );
        // A format change makes the next update a full one.
        encoder.set_format(NOVNC)?;
        let mut client = Client::new(4, 4);
        client.apply(encoder.update(frame.clone(), true)?);
        assert_eq!(client.framebuffer, expected(&frame, true));
        Ok(())
    }

    #[test]
    fn incremental_updates_send_only_the_changed_pixels() -> io::Result<()> {
        let (width, height) = (300, 200);
        let mut encoder = Encoder::new(300, 200);
        let mut client = Client::new(width, height);
        let mut frame = noise(width, height, 7);
        client.apply(encoder.update(Arc::from(frame.clone()), true)?);

        // A cursor-sized change inside one tile.
        paint(&mut frame, width, (70, 10, 12, 18), [1, 2, 3, 4]);
        client.apply(encoder.update(Arc::from(frame.clone()), true)?);
        assert_eq!(client.rects, [(70, 10, 12, 18)]);
        assert_eq!(client.framebuffer, expected(&frame, false));

        // Changes across tile borders and in far corners.
        paint(&mut frame, width, (120, 60, 20, 10), [9, 9, 9, 9]);
        paint(&mut frame, width, (0, 0, 1, 1), [5, 5, 5, 5]);
        paint(&mut frame, width, (299, 199, 1, 1), [6, 6, 6, 6]);
        client.apply(encoder.update(Arc::from(frame.clone()), true)?);
        let area: usize = client.rects.iter().map(|(_, _, w, h)| w * h).sum();
        assert_eq!(area, 20 * 10 + 2);
        assert_eq!(client.framebuffer, expected(&frame, false));
        Ok(())
    }

    #[test]
    fn too_many_changed_rectangles_collapse_into_their_bounds() -> io::Result<()> {
        let mut encoder = Encoder::new(640, 640);
        let mut client = Client::new(640, 640);
        let mut frame = vec![0; 640 * 640 * 4];
        client.apply(encoder.update(Arc::from(frame.clone()), true)?);
        // One pixel in the middle of each of the 100 tiles.
        for row in 0..10 {
            for column in 0..10 {
                let at = (column * TILE + 32, row * TILE + 32, 1, 1);
                paint(&mut frame, 640, at, [255, 255, 255, 255]);
            }
        }
        client.apply(encoder.update(Arc::from(frame.clone()), true)?);
        assert_eq!(client.rects, [(32, 32, 9 * 64 + 1, 9 * 64 + 1)]);
        assert_eq!(client.framebuffer, expected(&frame, false));
        Ok(())
    }

    #[test]
    fn repeated_zlib_updates_decode_with_one_stream() -> io::Result<()> {
        let (width, height) = (130, 70);
        let mut encoder = Encoder::new(130, 70);
        encoder.set_format(NOVNC)?;
        let mut client = Client::new(width, height);
        let mut frame = noise(width, height, 3);
        for step in 0..20 {
            // Switching to Raw and back keeps the deflate stream.
            encoder.set_zlib(!(8..11).contains(&step));
            paint(
                &mut frame,
                width,
                (step * 6, step * 3, 10, 9),
                [step as u8, 40, 80, 255],
            );
            if step % 5 == 0 {
                frame = noise(width, height, 100 + step as u32);
            }
            client.apply(encoder.update(Arc::from(frame.clone()), step % 7 != 0)?);
            assert_eq!(client.framebuffer, expected(&frame, true), "step {step}");
        }
        // A flat screen compresses far below its raw size.
        let flat = vec![200; width * height * 4];
        let update = encoder.update(Arc::from(flat.clone()), false)?;
        assert!(update.len() < width * height);
        client.apply(update);
        assert_eq!(client.framebuffer, expected(&flat, true));
        Ok(())
    }
}
