//! Picture of a savestate: the last image of the game, shrunk to a small PNG, as base64 text for the `picture` line of
//! the state header (docs/design/v8.6.1-images-etats.md §2, ADR 0011).

use std::io::Cursor;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD_NO_PAD;

use crate::frame::FrameRgba;
use crate::saves::MAX_HEADER_WITH_PICTURE;

/// Rectangles the picture is fitted in: the first, or the next ones for an image too hard to compress.
const SIZES: [(u32, u32); 4] = [MAX_SIZE, (256, 128), (192, 96), (128, 64)];
const MAX_SIZE: (u32, u32) = (320, 160);
/// What the decoder may allocate: far more than a picture of `MAX_SIZE` needs.
const DECODER_BYTES: usize = 1 << 20;

/// Why there is no picture. Only logged: the state is saved, or loaded, without it.
#[derive(Debug, thiserror::Error)]
pub(crate) enum PictureError {
    #[error("empty image")]
    Empty,
    #[error("does not fit in {0} characters")]
    NoRoom(usize),
    #[error("{0} characters")]
    TextTooLong(usize),
    #[error("{width}x{height} pixels")]
    BadSize { width: u32, height: u32 },
    #[error("not 8-bit RGB")]
    NotRgb8,
    #[error("partial image")]
    Partial,
    #[error(transparent)]
    Base64(#[from] base64::DecodeError),
    #[error(transparent)]
    Encoding(#[from] png::EncodingError),
    #[error(transparent)]
    Decoding(#[from] png::DecodingError),
}

/// PNG of `frame` in base64, with square pixels for a display ratio of `aspect`: the largest one of at most `max_len`
/// characters.
pub(crate) fn encode(
    frame: &FrameRgba,
    aspect: f32,
    max_len: usize,
) -> Result<String, PictureError> {
    // Length and area of the last attempt: a smaller picture hardly ever takes fewer characters per pixel.
    let mut tried: Option<(usize, usize)> = None;
    for (i, size) in SIZES.into_iter().enumerate() {
        let (width, height) = fit(aspect, size);
        let area = width as usize * height as usize;
        let hopeless = tried.is_some_and(|(len, old)| len * area > max_len * old);
        if hopeless && i + 1 < SIZES.len() {
            continue;
        }
        let pixels = resize(frame, width, height).ok_or(PictureError::Empty)?;
        let png = write_png(width, height, &pixels)?;
        let len = (png.len() * 4).div_ceil(3);
        if len <= max_len {
            return Ok(STANDARD_NO_PAD.encode(png));
        }
        tried = Some((len, area));
    }
    Err(PictureError::NoRoom(max_len))
}

/// Reads back [`encode`]. The text is untrusted: everything is bounded before anything is allocated for it.
pub(crate) fn decode(text: &[u8]) -> Result<FrameRgba, PictureError> {
    if text.len() > MAX_HEADER_WITH_PICTURE {
        return Err(PictureError::TextTooLong(text.len()));
    }
    let png = STANDARD_NO_PAD.decode(text)?;
    let limits = png::Limits {
        bytes: DECODER_BYTES,
    };
    let mut reader = png::Decoder::new_with_limits(Cursor::new(png), limits).read_info()?;
    let (width, height) = reader.info().size();
    if !(1..=MAX_SIZE.0).contains(&width) || !(1..=MAX_SIZE.1).contains(&height) {
        return Err(PictureError::BadSize { width, height });
    }
    if reader.output_color_type() != (png::ColorType::Rgb, png::BitDepth::Eight) {
        return Err(PictureError::NotRgb8);
    }
    let mut rgb = vec![0; width as usize * height as usize * 3];
    let read = reader.next_frame(&mut rgb)?;
    if read.buffer_size() != rgb.len() {
        return Err(PictureError::Partial);
    }
    reader.finish()?;
    let rgba = rgb
        .as_chunks::<3>()
        .0
        .iter()
        .flat_map(|&[r, g, b]| [r, g, b, 255])
        .collect();
    FrameRgba::from_rgba(width, height, rgba).ok_or(PictureError::Partial)
}

/// Largest size of ratio `aspect` within `max`, at least 1 x 1. Any `aspect` is safe: float casts saturate.
fn fit(aspect: f32, max: (u32, u32)) -> (u32, u32) {
    let aspect = f64::from(aspect);
    let width = (f64::from(max.1) * aspect).round();
    if width <= f64::from(max.0) {
        ((width as u32).max(1), max.1)
    } else {
        let height = (f64::from(max.0) / aspect).round() as u32;
        (max.0, height.clamp(1, max.1))
    }
}

/// RGB pixels of `frame` at another size: each one is the average of the area it covers, reduced to 5 bits per
/// channel (much smaller PNG). `None` for an empty frame.
fn resize(frame: &FrameRgba, width: u32, height: u32) -> Option<Vec<u8>> {
    let (src_width, src_height) = (u64::from(frame.width()), u64::from(frame.height()));
    if src_width == 0 || src_height == 0 {
        return None;
    }
    // Lengths in units where a source pixel is `width` wide and a new one `src_width`: overlaps are exact integers.
    let covered = |at: u32, src_len: u64, len: u32| {
        let (len, start) = (u64::from(len), u64::from(at) * src_len);
        let end = start + src_len;
        (start / len..end.div_ceil(len))
            .map(move |i| (i as usize, end.min((i + 1) * len) - start.max(i * len)))
    };
    let area = src_width * src_height;
    let row_len = frame.width() as usize * 4;
    let columns: Vec<Vec<(usize, u64)>> = (0..width)
        .map(|x| covered(x, src_width, width).collect())
        .collect();
    let mut sums = vec![0u64; row_len];
    let mut out = Vec::with_capacity(width as usize * height as usize * 3);
    for y in 0..height {
        sums.fill(0);
        for (row, tall) in covered(y, src_height, height) {
            let row = &frame.pixels()[row * row_len..][..row_len];
            for (sum, value) in sums.iter_mut().zip(row) {
                *sum += u64::from(*value) * tall;
            }
        }
        let sums = sums.as_chunks::<4>().0;
        for column in &columns {
            let mut total = [0u64; 3];
            for &(col, wide) in column {
                for (total, sum) in total.iter_mut().zip(sums[col]) {
                    *total += sum * wide;
                }
            }
            out.extend(total.map(|total| {
                let v = ((total + area / 2) / area) as u8 >> 3;
                (v << 3) | (v >> 2)
            }));
        }
    }
    Some(out)
}

fn write_png(width: u32, height: u32, rgb: &[u8]) -> Result<Vec<u8>, png::EncodingError> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, width, height);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    // Pixel art of few colours compresses better without a filter, and faster (measures in §2 of the design).
    encoder.set_deflate_compression(png::DeflateCompression::Level(4));
    encoder.set_filter(png::Filter::NoFilter);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(rgb)?;
    writer.finish()?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_that_cannot_be_made_is_an_error() {
        for (width, height) in [(0, 0), (0, 5), (5, 0)] {
            let empty = FrameRgba::from_rgba(width, height, Vec::new()).unwrap();
            let error = encode(&empty, 1.0, 40_000).unwrap_err();
            assert!(matches!(error, PictureError::Empty), "{width}x{height}");
        }
        let frame = FrameRgba::from_rgba(1, 1, vec![9; 4]).unwrap();
        assert!(encode(&frame, 1.0, 40_000).is_ok());
        let error = encode(&frame, 1.0, 10).unwrap_err();
        assert!(matches!(error, PictureError::NoRoom(10)));
    }
}
