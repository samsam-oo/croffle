//! Makes a picture that is too large for a chat fit its limits
//! ([`Picture::fitted`]).
//!
//! The file becomes a PNG of 8 bits a channel, compressed as well as the
//! `png` crate can. At its own size it stays the same picture (but for the
//! lowest bits of 16-bit channels). If that is not enough, or it has too many
//! pixels, it is averaged down step by step, always from the original, until
//! it fits. Color profiles are kept; other metadata and later frames of an
//! animation are not.
//!
//! The limits of the input bound the memory: one decoded picture of
//! [`MAX_INPUT_PIXELS`], a smaller copy, and a file of [`MAX_BYTES`].

use std::io::{self, Cursor, Write};

use png::{ColorType, Compression, Decoder, Encoder, EncodingError, Filter, Info, Transformations};
use zune_jpeg::JpegDecoder;
use zune_jpeg::zune_core::colorspace::ColorSpace;
use zune_jpeg::zune_core::options::DecoderOptions;

use super::{JPEG, MAX_BYTES, MAX_INPUT, MAX_PIXELS, MAX_SIDE, PNG, Picture};

/// Most pixels of a picture that is made to fit.
const MAX_INPUT_PIXELS: usize = 64_000_000;
/// Its longest side, the longest of a JPEG.
const MAX_INPUT_SIDE: usize = 65_535;
/// Largest color profile kept, so that it cannot fill the file.
const MAX_PROFILE: usize = 512 * 1024;
/// Full-sized extended-XMP chunks need fewer than 160 segments at 9.5 MiB.
const MAX_INPUT_XMP: usize = 160;

/// Why a picture could not be made to fit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unfit {
    TooLarge,
    /// Not a complete PNG or JPEG.
    Broken,
}

/// The picture in `data` and whether it was changed to fit. Its type comes
/// from the bytes alone.
pub(super) fn fit(data: Vec<u8>) -> Result<(Picture, bool), Unfit> {
    let mime = if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        PNG
    } else if data.starts_with(&[0xff, 0xd8, 0xff]) {
        JPEG
    } else {
        return Err(Unfit::Broken);
    };
    if data.len() > MAX_INPUT {
        return Err(Unfit::TooLarge);
    }
    let (width, height) = size(mime, &data).ok_or(Unfit::Broken)?;
    if width.max(height) > MAX_INPUT_SIDE || width * height > MAX_INPUT_PIXELS {
        return Err(Unfit::TooLarge);
    }
    if data.len() <= MAX_BYTES && super::fits(width, height, MAX_SIDE) {
        return Picture::checked(mime, data, MAX_SIDE)
            .map(|picture| (picture, false))
            .map_err(|_| Unfit::Broken);
    }
    let pixels = if mime == PNG {
        Pixels::from_png(&data)
    } else {
        Pixels::from_jpeg(&data)
    }
    .ok_or(Unfit::Broken)?;
    drop(data);
    let data = pixels.reduced().ok_or(Unfit::TooLarge)?;
    Ok((Picture { mime: PNG, data }, true))
}

/// Width and height, without decoding the picture.
fn size(mime: &str, data: &[u8]) -> Option<(usize, usize)> {
    if mime == PNG {
        let mut decoder = Decoder::new(Cursor::new(data));
        let info = decoder.read_header_info().ok()?;
        return Some((info.width as usize, info.height as usize));
    }
    let mut decoder = jpeg(data)?;
    decoder.decode_headers().ok()?;
    decoder.dimensions()
}

fn jpeg(data: &[u8]) -> Option<JpegDecoder<Cursor<&[u8]>>> {
    if !super::few_xmp(data, MAX_INPUT_XMP) {
        return None;
    }
    let options = DecoderOptions::default()
        .set_max_width(MAX_INPUT_SIDE)
        .set_max_height(MAX_INPUT_SIDE)
        .jpeg_set_out_colorspace(ColorSpace::RGB);
    Some(JpegDecoder::new_with_options(Cursor::new(data), options))
}

/// Colors of `kind`, 8 bits a channel, without a size.
fn colors(kind: ColorType) -> Info<'static> {
    let mut info = Info::with_size(0, 0);
    info.color_type = kind;
    info
}

/// A decoded picture, 8 bits a channel, row by row.
struct Pixels {
    width: usize,
    height: usize,
    /// How its colors are to be read ([`colors`]).
    colors: Info<'static>,
    data: Vec<u8>,
}

impl Pixels {
    fn from_png(data: &[u8]) -> Option<Self> {
        let mut decoder = Decoder::new(Cursor::new(data));
        decoder.set_transformations(Transformations::normalize_to_color8());
        let mut reader = decoder.read_info().ok()?;
        let mut pixels = vec![0; reader.output_buffer_size()?];
        let frame = reader.next_frame(&mut pixels).ok()?;
        reader.finish().ok()?;
        pixels.truncate(frame.buffer_size());
        let info = reader.info();
        let mut colors = colors(frame.color_type);
        colors.srgb = info.srgb;
        colors.source_gamma = info.source_gamma;
        colors.source_chromaticities = info.source_chromaticities;
        colors.icc_profile = info
            .icc_profile
            .clone()
            .filter(|profile| profile.len() <= MAX_PROFILE);
        Some(Self {
            width: frame.width as usize,
            height: frame.height as usize,
            colors,
            data: pixels,
        })
    }

    fn from_jpeg(data: &[u8]) -> Option<Self> {
        if !super::ends(data) {
            return None;
        }
        let mut decoder = jpeg(data)?;
        decoder.decode_headers().ok()?;
        let (width, height) = decoder.dimensions()?;
        let scans = super::jpeg_scan_limit(width, height);
        decoder.set_options(decoder.options().jpeg_set_max_scans(scans));
        let pixels = decoder.decode().ok()?;
        // The profile of other colors does not describe the decoded ones.
        let profile = match decoder.input_colorspace()? {
            ColorSpace::YCbCr | ColorSpace::RGB => decoder.icc_profile(),
            _ => None,
        };
        let mut colors = colors(ColorType::Rgb);
        colors.icc_profile = profile
            .filter(|profile| profile.len() <= MAX_PROFILE)
            .map(Into::into);
        Some(Self {
            width,
            height,
            colors,
            data: pixels,
        })
    }

    /// The file of the largest version found that fits a chat; `None` if not
    /// even one pixel does.
    fn reduced(&self) -> Option<Vec<u8>> {
        let (width, height) = (self.width as f64, self.height as f64);
        let mut scale = (MAX_SIDE as f64 / width.max(height))
            .min((MAX_PIXELS as f64 / (width * height)).sqrt())
            .min(1.0);
        loop {
            let smaller;
            let pixels = if scale < 1.0 {
                smaller = self.averaged(scale);
                &smaller
            } else {
                self
            };
            let share = match pixels.encoded() {
                Ok(file) => return Some(file),
                Err(share) => share,
            };
            if pixels.width == 1 && pixels.height == 1 {
                return None;
            }
            // About as many pixels as fitted, with some room.
            scale *= (share.sqrt() * 0.95).clamp(0.5, 0.9);
        }
    }

    /// The file, or which share of the rows fitted into [`MAX_BYTES`].
    fn encoded(&self) -> Result<Vec<u8>, f64> {
        let mut file = Bounded(Vec::new());
        let mut rows = 0;
        self.encode(&mut file, &mut rows)
            .map_err(|_| rows as f64 / self.height as f64)?;
        Ok(file.0)
    }

    fn encode(&self, file: &mut Bounded, rows: &mut usize) -> Result<(), EncodingError> {
        let mut info = self.colors.clone();
        // At most MAX_INPUT_SIDE.
        info.width = self.width as u32;
        info.height = self.height as u32;
        let mut encoder = Encoder::with_info(file, info)?;
        encoder.set_compression(Compression::High);
        encoder.set_filter(Filter::Adaptive);
        let mut writer = encoder.write_header()?;
        let mut stream = writer.stream_writer()?;
        for row in self.data.chunks_exact(self.width * self.channels()) {
            stream.write_all(row)?;
            *rows += 1;
        }
        stream.finish()?;
        writer.finish()
    }

    fn channels(&self) -> usize {
        self.colors.color_type.samples()
    }

    /// Scaled by `scale`, below 1: each pixel is the average of the area it
    /// covers, in which a transparent pixel's color counts for as much as it
    /// shows.
    fn averaged(&self, scale: f64) -> Self {
        // A side that comes out whole but for the rounding of `scale` is whole.
        let side = |side: usize| ((side as f64 * scale + 1e-6) as usize).max(1);
        let (width, height) = (side(self.width), side(self.height));
        let channels = self.channels();
        let alpha = matches!(
            self.colors.color_type,
            ColorType::Rgba | ColorType::GrayscaleAlpha
        );
        let mut data = Vec::with_capacity(width * height * channels);
        let mut row = vec![0.0; width * channels];
        let mut sum = row.clone();
        let lines = self.data.chunks_exact(self.width * channels);
        for (line, part) in lines.zip(parts(self.height, height)) {
            row.fill(0.0);
            let mut at = 0;
            for (pixel, part) in line.chunks_exact(channels).zip(parts(self.width, width)) {
                let shown = if alpha {
                    f32::from(pixel[channels - 1]) / 255.0
                } else {
                    1.0
                };
                for (channel, &value) in pixel.iter().enumerate() {
                    let opacity = alpha && channel == channels - 1;
                    let value = f32::from(value) * if opacity { 1.0 } else { shown };
                    row[at + channel] += value * part.here;
                    if part.next > 0.0 {
                        row[at + channels + channel] += value * part.next;
                    }
                }
                if part.last {
                    at += channels;
                }
            }
            add(&mut sum, &row, part.here);
            if part.last {
                for pixel in sum.chunks_exact(channels) {
                    let opacity = if alpha { pixel[channels - 1] } else { 255.0 };
                    for (channel, &value) in pixel.iter().enumerate() {
                        let value = if alpha && channel == channels - 1 {
                            value
                        } else if opacity > 0.0 {
                            value * 255.0 / opacity
                        } else {
                            0.0
                        };
                        // Saturates.
                        data.push((value + 0.5) as u8);
                    }
                }
                sum.fill(0.0);
                add(&mut sum, &row, part.next);
            }
        }
        Self {
            width,
            height,
            colors: self.colors.clone(),
            data,
        }
    }
}

fn add(sum: &mut [f32], row: &[f32], weight: f32) {
    for (sum, value) in sum.iter_mut().zip(row) {
        *sum += value * weight;
    }
}

/// What one pixel adds to the average it falls in and to the one after that.
struct Part {
    here: f32,
    next: f32,
    /// Whether the average is complete with it.
    last: bool,
}

/// The parts of `from` pixels in a row that become `to`, which are fewer.
fn parts(from: usize, to: usize) -> impl Iterator<Item = Part> {
    let whole = to as f32 / from as f32;
    // Of the running average, in a unit in which a new pixel has the length
    // `from` and an old one `to`.
    let mut filled = 0;
    (0..from).map(move |_| {
        filled += to;
        let last = filled >= from;
        if last {
            filled -= from;
        }
        let next = if last {
            filled as f32 / from as f32
        } else {
            0.0
        };
        Part {
            here: whole - next,
            next,
            last,
        }
    })
}

/// A file that takes at most [`MAX_BYTES`].
struct Bounded(Vec<u8>);

impl Write for Bounded {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if self.0.len() + bytes.len() > MAX_BYTES {
            return Err(io::Error::other("too large"));
        }
        self.0.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Pictures for the tests of the engine crates.
#[cfg(any(test, feature = "testing"))]
pub mod samples {
    use png::BitDepth;

    use super::*;

    /// A PNG of `width` by `height` pixels of `color` in `depth` bits, whose
    /// rows are `data`, hardly compressed.
    pub(super) fn file(
        (width, height): (u32, u32),
        color: ColorType,
        depth: BitDepth,
        data: &[u8],
        compression: Compression,
    ) -> Vec<u8> {
        let mut file = Vec::new();
        let mut encoder = Encoder::new(&mut file, width, height);
        encoder.set_color(color);
        encoder.set_depth(depth);
        encoder.set_compression(compression);
        let mut writer = encoder.write_header().expect("header");
        writer.write_image_data(data).expect("rows");
        writer.finish().expect("end");
        file
    }

    /// Bytes that no compression makes smaller.
    pub(super) fn noise(len: usize) -> Vec<u8> {
        let mut state = 0x9e37_79b9_7f4a_7c15_u64;
        (0..len)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                state as u8
            })
            .collect()
    }

    /// A PNG over [`MAX_BYTES`] that only a smaller picture can replace.
    pub fn oversized() -> Vec<u8> {
        let data = noise(1300 * 1200 * 3);
        let size = (1300, 1200);
        let file = file(
            size,
            ColorType::Rgb,
            BitDepth::Eight,
            &data,
            Compression::Fast,
        );
        assert!(file.len() > MAX_BYTES && file.len() <= MAX_INPUT);
        file
    }
}

#[cfg(test)]
mod tests {
    use png::BitDepth;

    use super::samples::{file, oversized};
    use super::*;

    /// The decoded pixels of a picture that must be valid for a chat.
    fn shown(picture: &Picture) -> Pixels {
        Picture::new(picture.mime(), picture.bytes().to_vec()).expect("within the limits");
        Pixels::from_png(picture.bytes()).expect("a PNG")
    }

    #[test]
    fn a_file_that_only_wastes_space_keeps_every_pixel() {
        let data: Vec<u8> = (0..1500 * 1000 * 3).map(|n| (n / 4500) as u8).collect();
        let size = (1500, 1000);
        let raw = file(
            size,
            ColorType::Rgb,
            BitDepth::Eight,
            &data,
            Compression::NoCompression,
        );
        assert!(raw.len() > MAX_BYTES);
        let (picture, reduced) = fit(raw).expect("fits");
        assert!(reduced);
        let pixels = shown(&picture);
        assert_eq!((pixels.width, pixels.height), (1500, 1000));
        assert!(pixels.data == data);
    }

    #[test]
    fn a_picture_that_does_not_compress_gets_smaller_in_its_proportions() {
        let (picture, reduced) = fit(oversized()).expect("fits");
        assert!(reduced);
        let pixels = shown(&picture);
        // Not much smaller than it must be.
        assert!((700..1300).contains(&pixels.width), "{}", pixels.width);
        let ratio = pixels.width as f64 / pixels.height as f64;
        assert!((ratio - 1300.0 / 1200.0).abs() < 0.01, "{ratio}");
    }

    #[test]
    fn too_many_pixels_are_reduced_from_any_kind_of_png() {
        // One bit a pixel, longer than a side may be.
        let bits = vec![0xff; 1125 * 4];
        let long = file(
            (9000, 4),
            ColorType::Grayscale,
            BitDepth::One,
            &bits,
            Compression::Fast,
        );
        let (picture, reduced) = fit(long).expect("fits");
        assert!(reduced);
        let pixels = shown(&picture);
        assert_eq!((pixels.width, pixels.height), (8000, 3));
        assert!(pixels.data.iter().all(|&value| value == 255));
    }

    #[test]
    fn progressive_scan_work_is_bounded_when_fitting() {
        let mut file = crate::images::tests::progressive_file(65);
        file.resize(MAX_BYTES + 1, 0);
        assert!(matches!(fit(file), Err(Unfit::Broken)));
    }

    #[test]
    fn extended_metadata_fragment_work_is_bounded_before_reading_dimensions() {
        let file = crate::images::tests::fragmented_metadata_file();
        assert!(size(JPEG, &file).is_none());
    }

    #[test]
    fn ordinary_progressive_and_extended_metadata_can_be_fitted() {
        for mut file in [
            crate::images::tests::camera_progressive_file(),
            crate::images::tests::extended_metadata_file(),
        ] {
            let (picture, reduced) = fit(file.clone()).expect("ordinary JPEG");
            assert!(!reduced);
            assert_eq!(picture.bytes(), file);
            file.resize(MAX_BYTES + 1, 0);
            let (picture, reduced) = fit(file).expect("ordinary JPEG fitted");
            assert!(reduced);
            let pixels = shown(&picture);
            assert!(matches!((pixels.width, pixels.height), (16, 16) | (3, 2)));
        }
    }

    #[test]
    fn a_jpeg_becomes_a_png_of_the_same_size() {
        let mut long = crate::images::tests::jpeg_file();
        long.resize(MAX_BYTES + 1, 0);
        let (picture, reduced) = fit(long).expect("fits");
        assert!(reduced);
        let pixels = shown(&picture);
        assert_eq!((pixels.width, pixels.height), (3, 2));
    }

    /// A transparent neighbor must not darken or tint an edge.
    #[test]
    fn averages_colors_by_how_much_they_show() {
        let pixels = |color_type, data: &[u8]| Pixels {
            width: 2,
            height: 2,
            colors: colors(color_type),
            data: data.to_vec(),
        };
        let edge = [200, 100, 50, 255, 0, 0, 0, 0].repeat(2);
        let one = pixels(ColorType::Rgba, &edge).averaged(0.5);
        assert_eq!((one.width, one.height), (1, 1));
        assert_eq!(one.data, [200, 100, 50, 128]);
        let gray = pixels(ColorType::Grayscale, &[0, 100, 100, 200]).averaged(0.5);
        assert_eq!(gray.data, [100]);

        // Uneven: 3 pixels become 2, each of one and a half.
        let mut row = pixels(ColorType::Grayscale, &[0, 90, 180]);
        (row.width, row.height) = (3, 1);
        assert_eq!(row.averaged(0.7).data, [30, 150]);
    }

    #[test]
    fn what_cannot_be_shown_says_why() {
        assert!(matches!(fit(b"GIF89a".to_vec()), Err(Unfit::Broken)));
        let mut cut = oversized();
        cut.truncate(MAX_BYTES + 1);
        assert!(matches!(fit(cut), Err(Unfit::Broken)));
        let mut long = oversized();
        long.resize(MAX_INPUT + 1, 0);
        assert!(matches!(fit(long), Err(Unfit::TooLarge)));
        // 72 million pixels, whose file is small.
        let bits = vec![0; 1125 * 8000];
        let many = file(
            (9000, 8000),
            ColorType::Grayscale,
            BitDepth::One,
            &bits,
            Compression::Fast,
        );
        assert!(matches!(fit(many), Err(Unfit::TooLarge)));
    }
}
