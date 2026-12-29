use std::fs::File;
use std::io::BufWriter;
use std::path::Path;

use emu_libretro::{GameGeometry, PixelFormat, Rotation, VideoFrame};

use crate::error::RuntimeError;

/// Tightly packed RGBA8 image (row-major, top row first, alpha always 255).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FrameRgba {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
    /// Rotation applied to the image held; `None` before the first one.
    rotation: Option<Rotation>,
}

impl FrameRgba {
    /// `pixels` must hold exactly `width * height * 4` bytes; alpha is forced to 255 (type invariant).
    /// `None` if the length does not match.
    pub(crate) fn from_rgba(width: u32, height: u32, mut pixels: Vec<u8>) -> Option<Self> {
        let len = (width as usize)
            .checked_mul(height as usize)?
            .checked_mul(4)?;
        if pixels.len() != len {
            return None;
        }
        for px in pixels.as_chunks_mut::<4>().0 {
            px[3] = 255;
        }
        Some(Self {
            width,
            height,
            pixels,
            rotation: None,
        })
    }

    pub(crate) fn rotation(&self) -> Option<Rotation> {
        self.rotation
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    /// `width * height * 4` bytes.
    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    /// Stable fingerprint used by headless tests: FNV-1a 64 over `width` (u32 LE), `height` (u32 LE), then
    /// `pixels`. Must never change once reference fingerprints are recorded.
    pub fn fingerprint(&self) -> u64 {
        const OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
        const PRIME: u64 = 0x0000_0100_0000_01b3;
        let header = self
            .width
            .to_le_bytes()
            .into_iter()
            .chain(self.height.to_le_bytes());
        header
            .chain(self.pixels.iter().copied())
            .fold(OFFSET_BASIS, |hash, byte| {
                (hash ^ u64::from(byte)).wrapping_mul(PRIME)
            })
    }

    pub fn write_png(&self, path: &Path) -> Result<(), RuntimeError> {
        if self.width == 0 || self.height == 0 {
            return Err(RuntimeError::Png("empty frame".to_owned()));
        }
        let file = File::create(path).map_err(|source| RuntimeError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        let mut encoder = png::Encoder::new(BufWriter::new(file), self.width, self.height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let png_error = |e: png::EncodingError| match e {
            png::EncodingError::IoError(source) => RuntimeError::Io {
                path: path.to_path_buf(),
                source,
            },
            other => RuntimeError::Png(other.to_string()),
        };
        let mut writer = encoder.write_header().map_err(png_error)?;
        writer.write_image_data(&self.pixels).map_err(png_error)?;
        writer.finish().map_err(png_error)
    }
}

/// Converts a core frame into `dst`, upright (`VideoFrame::rotation` applied, so `dst` has its sides swapped for a
/// quarter turn), reusing its allocation when the pixel count is unchanged.
///
/// Channel expansion is fixed so fingerprints are reproducible: 5-bit `v` → `(v << 3) | (v >> 2)`,
/// 6-bit `v` → `(v << 2) | (v >> 4)`; XRGB8888 ignores the X byte.
///
/// A frame whose `data` is too short for its declared geometry (core bug) is rejected with a warning and leaves
/// `dst` unchanged.
pub fn convert_frame(src: &VideoFrame<'_>, dst: &mut FrameRgba) {
    try_convert_frame(src, dst);
}

/// [`convert_frame`]; false for a rejected frame.
pub(crate) fn try_convert_frame(src: &VideoFrame<'_>, dst: &mut FrameRgba) -> bool {
    let width = src.width as usize;
    let height = src.height as usize;
    let bpp = src.format.bytes_per_pixel();
    // Geometry comes from the core: overflow means a corrupt frame, not something to wrap or panic on.
    let (Some(row_bytes), Some(dst_len)) = (
        width.checked_mul(bpp),
        width.checked_mul(height).and_then(|n| n.checked_mul(4)),
    ) else {
        tracing::warn!(width, height, "ignoring video frame with overflowing size");
        return false;
    };
    let required = match height {
        0 => 0,
        h => src.pitch.saturating_mul(h - 1).saturating_add(row_bytes),
    };
    if src.pitch < row_bytes || src.data.len() < required {
        tracing::warn!(
            width,
            height,
            pitch = src.pitch,
            len = src.data.len(),
            "ignoring malformed video frame"
        );
        return false;
    }

    (dst.width, dst.height) = if src.rotation.swaps_sides() {
        (src.height, src.width)
    } else {
        (src.width, src.height)
    };
    dst.rotation = Some(src.rotation);
    // `resize` keeps the allocation when the size is unchanged: no per-frame allocation.
    dst.pixels.resize(dst_len, 0);
    if dst_len == 0 {
        return true;
    }
    if src.rotation != Rotation::None {
        match src.format {
            PixelFormat::Xrgb8888 => rotate(src, &mut dst.pixels, xrgb8888),
            PixelFormat::Rgb565 => rotate(src, &mut dst.pixels, |p| rgb565(u16::from_ne_bytes(p))),
            PixelFormat::Xrgb1555 => {
                rotate(src, &mut dst.pixels, |p| xrgb1555(u16::from_ne_bytes(p)));
            }
        }
        return true;
    }

    let src_rows = src.data.chunks(src.pitch.max(1)).take(height);
    let dst_rows = dst.pixels.chunks_exact_mut(width * 4);
    for (src_row, dst_row) in src_rows.zip(dst_rows) {
        let src_row = &src_row[..row_bytes];
        match src.format {
            PixelFormat::Xrgb8888 => convert_row_8888(src_row, dst_row),
            PixelFormat::Rgb565 => convert_row_16(src_row, dst_row, rgb565),
            PixelFormat::Xrgb1555 => convert_row_16(src_row, dst_row, xrgb1555),
        }
    }
    true
}

/// Geometry of the image once upright: sides swapped and aspect corrected for an odd rotation.
///
/// A turned cabinet screen is always portrait, and cores disagree on which ratio they announce (the upright one or
/// the one of the lying image): the smaller of `a` and `1 / a` is kept, not RetroArch's `1 / a`.
pub fn upright_geometry(geometry: GameGeometry, rotation: Rotation) -> GameGeometry {
    if !rotation.swaps_sides() {
        return geometry;
    }
    let a = geometry.aspect_ratio;
    let aspect_ratio = if a.is_finite() && a > 0.0 {
        a.min(1.0 / a)
    } else {
        geometry.base_height as f32 / geometry.base_width.max(1) as f32
    };
    GameGeometry {
        base_width: geometry.base_height,
        base_height: geometry.base_width,
        max_width: geometry.max_height,
        max_height: geometry.max_width,
        aspect_ratio,
    }
}

fn convert_row_8888(src: &[u8], dst: &mut [u8]) {
    for (s, d) in src
        .as_chunks::<4>()
        .0
        .iter()
        .zip(dst.as_chunks_mut::<4>().0)
    {
        *d = xrgb8888(*s);
    }
}

#[inline]
fn xrgb8888(pixel: [u8; 4]) -> [u8; 4] {
    let v = u32::from_ne_bytes(pixel);
    [(v >> 16) as u8, (v >> 8) as u8, v as u8, 0xff]
}

/// Turned copy of a frame already checked by `convert_frame`: non-empty, `src.data` holding every row, `dst` of
/// `width * height * 4` bytes. `N` is the size of one source pixel. Filled in the order of the upright image.
fn rotate<const N: usize>(
    src: &VideoFrame<'_>,
    dst: &mut [u8],
    convert: impl Fn([u8; N]) -> [u8; 4],
) {
    let (width, height) = (src.width as usize, src.height as usize);
    let at = |x: usize, y: usize| {
        let mut pixel = [0; N];
        pixel.copy_from_slice(&src.data[y * src.pitch + x * N..][..N]);
        convert(pixel)
    };
    let dst_width = if src.rotation.swaps_sides() {
        height
    } else {
        width
    };
    for (row, line) in dst.chunks_exact_mut(dst_width * 4).enumerate() {
        let pixels = line.as_chunks_mut::<4>().0.iter_mut().enumerate();
        match src.rotation {
            Rotation::None => pixels.for_each(|(col, d)| *d = at(col, row)),
            Rotation::Quarter => pixels.for_each(|(col, d)| *d = at(width - 1 - row, col)),
            Rotation::Half => {
                pixels.for_each(|(col, d)| *d = at(width - 1 - col, height - 1 - row));
            }
            Rotation::ThreeQuarters => {
                pixels.for_each(|(col, d)| *d = at(row, height - 1 - col));
            }
        }
    }
}

fn convert_row_16(src: &[u8], dst: &mut [u8], expand: fn(u16) -> [u8; 4]) {
    for (s, d) in src
        .as_chunks::<2>()
        .0
        .iter()
        .zip(dst.as_chunks_mut::<4>().0)
    {
        *d = expand(u16::from_ne_bytes(*s));
    }
}

#[inline]
fn expand5(v: u16) -> u8 {
    let v = (v & 0x1f) as u8;
    (v << 3) | (v >> 2)
}

#[inline]
fn expand6(v: u16) -> u8 {
    let v = (v & 0x3f) as u8;
    (v << 2) | (v >> 4)
}

fn rgb565(v: u16) -> [u8; 4] {
    [expand5(v >> 11), expand6(v >> 5), expand5(v), 0xff]
}

fn xrgb1555(v: u16) -> [u8; 4] {
    [expand5(v >> 10), expand5(v >> 5), expand5(v), 0xff]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 3x2 image, `a b c` over `d e f`, sent with `rotation`; returns the upright size and its letters.
    fn turned(format: PixelFormat, rotation: Rotation) -> (u32, u32, String) {
        // One primary or secondary colour per letter: exact in the three formats.
        const LETTERS: [(char, [u8; 3]); 6] = [
            ('a', [255, 0, 0]),
            ('b', [0, 255, 0]),
            ('c', [0, 0, 255]),
            ('d', [255, 255, 0]),
            ('e', [0, 255, 255]),
            ('f', [255, 0, 255]),
        ];
        let bpp = format.bytes_per_pixel();
        // Padding after each row, odd for good measure; the last row is not padded.
        let pitch = 3 * bpp + 5;
        let mut data = vec![0x5a; pitch + 3 * bpp];
        for (i, (_, [r, g, b])) in LETTERS.iter().enumerate() {
            let [r, g, b] = [u32::from(*r > 0), u32::from(*g > 0), u32::from(*b > 0)];
            let at = (i / 3) * pitch + (i % 3) * bpp;
            let pixel = &mut data[at..at + bpp];
            match format {
                PixelFormat::Xrgb8888 => {
                    pixel.copy_from_slice(&(r * 0xff_0000 + g * 0xff00 + b * 0xff).to_ne_bytes());
                }
                PixelFormat::Rgb565 => {
                    let v = (r * 0xf800 + g * 0x07e0 + b * 0x001f) as u16;
                    pixel.copy_from_slice(&v.to_ne_bytes());
                }
                PixelFormat::Xrgb1555 => {
                    let v = (r * 0x7c00 + g * 0x03e0 + b * 0x001f) as u16;
                    pixel.copy_from_slice(&v.to_ne_bytes());
                }
            }
        }
        let mut dst = FrameRgba::default();
        convert_frame(
            &VideoFrame {
                data: &data,
                width: 3,
                height: 2,
                pitch,
                format,
                rotation,
            },
            &mut dst,
        );
        let letters = dst
            .pixels()
            .as_chunks::<4>()
            .0
            .iter()
            .map(|px| {
                assert_eq!(px[3], 255);
                LETTERS
                    .iter()
                    .find(|(_, rgb)| rgb[..] == px[..3])
                    .map_or('?', |(c, _)| *c)
            })
            .collect();
        (dst.width(), dst.height(), letters)
    }

    #[test]
    fn rotation_turns_counter_clockwise_in_every_format() {
        for format in [
            PixelFormat::Xrgb8888,
            PixelFormat::Rgb565,
            PixelFormat::Xrgb1555,
        ] {
            for (rotation, width, height, letters) in [
                (Rotation::None, 3, 2, "abcdef"),
                // `c f` / `b e` / `a d`: the right edge is now the top one.
                (Rotation::Quarter, 2, 3, "cfbead"),
                // `f e d` / `c b a`.
                (Rotation::Half, 3, 2, "fedcba"),
                // `d a` / `e b` / `f c`: the left edge is now the top one.
                (Rotation::ThreeQuarters, 2, 3, "daebfc"),
            ] {
                assert_eq!(
                    turned(format, rotation),
                    (width, height, letters.to_owned()),
                    "{format:?} {rotation:?}"
                );
            }
        }
    }

    #[test]
    fn rotated_frames_reuse_the_allocation_and_accept_empty_sides() {
        let data = [0u8; 32];
        let src = |width, height, rotation| VideoFrame {
            data: &data,
            width,
            height,
            pitch: width as usize * 4,
            format: PixelFormat::Xrgb8888,
            rotation,
        };
        let mut dst = FrameRgba::default();
        convert_frame(&src(4, 2, Rotation::None), &mut dst);
        let ptr = dst.pixels().as_ptr();
        convert_frame(&src(4, 2, Rotation::Quarter), &mut dst);
        assert_eq!((dst.width(), dst.height()), (2, 4));
        assert_eq!(dst.pixels().as_ptr(), ptr);
        for (width, height) in [(0, 2), (2, 0)] {
            convert_frame(&src(width, height, Rotation::Quarter), &mut dst);
            assert_eq!((dst.width(), dst.height()), (height, width));
            assert!(dst.pixels().is_empty());
        }
    }

    fn frame_of(
        data: &[u8],
        width: u32,
        height: u32,
        pitch: usize,
        format: PixelFormat,
    ) -> FrameRgba {
        let src = VideoFrame {
            data,
            width,
            height,
            pitch,
            format,
            rotation: Rotation::None,
        };
        let mut dst = FrameRgba::default();
        convert_frame(&src, &mut dst);
        dst
    }

    #[test]
    fn xrgb8888_ignores_x_byte_and_honours_pitch() {
        let mut data = Vec::new();
        // Row 0: two pixels + 4 bytes of padding; row 1 (last) unpadded.
        data.extend_from_slice(&0xAA11_2233u32.to_ne_bytes());
        data.extend_from_slice(&0x0044_5566u32.to_ne_bytes());
        data.extend_from_slice(&[9, 9, 9, 9]);
        data.extend_from_slice(&0xFF77_8899u32.to_ne_bytes());
        data.extend_from_slice(&0x0000_0000u32.to_ne_bytes());
        let f = frame_of(&data, 2, 2, 12, PixelFormat::Xrgb8888);
        assert_eq!((f.width(), f.height()), (2, 2));
        assert_eq!(
            f.pixels(),
            &[
                0x11, 0x22, 0x33, 255, 0x44, 0x55, 0x66, 255, //
                0x77, 0x88, 0x99, 255, 0, 0, 0, 255,
            ]
        );
    }

    #[test]
    fn rgb565_expansion() {
        let px: [u16; 4] = [0xFFFF, 0x0000, 0xF800, 0x07E0 | 0x0001];
        let data: Vec<u8> = px.iter().flat_map(|p| p.to_ne_bytes()).collect();
        let f = frame_of(&data, 4, 1, 8, PixelFormat::Rgb565);
        assert_eq!(
            f.pixels(),
            &[
                255, 255, 255, 255, 0, 0, 0, 255, 255, 0, 0, 255, 0, 255, 8, 255,
            ]
        );
        // 6-bit mid value: 0b100000 -> (32 << 2) | (32 >> 4) = 130.
        let data = (0b10_0000u16 << 5).to_ne_bytes();
        assert_eq!(
            frame_of(&data, 1, 1, 2, PixelFormat::Rgb565).pixels(),
            &[0, 130, 0, 255]
        );
    }

    #[test]
    fn xrgb1555_expansion_ignores_top_bit() {
        let px: [u16; 3] = [0x7FFF, 0x8000 | 0x7C00, 0x0010];
        let data: Vec<u8> = px.iter().flat_map(|p| p.to_ne_bytes()).collect();
        let f = frame_of(&data, 3, 1, 6, PixelFormat::Xrgb1555);
        // 0b10000 -> (16 << 3) | (16 >> 2) = 132.
        assert_eq!(
            f.pixels(),
            &[255, 255, 255, 255, 255, 0, 0, 255, 0, 0, 132, 255]
        );
    }

    #[test]
    fn padded_pitch_16bit() {
        // 1x2 RGB565 with pitch 6 (4 bytes of padding on row 0).
        let mut data = 0xF800u16.to_ne_bytes().to_vec();
        data.extend_from_slice(&[1, 2, 3, 4]);
        data.extend_from_slice(&0x001Fu16.to_ne_bytes());
        let f = frame_of(&data, 1, 2, 6, PixelFormat::Rgb565);
        assert_eq!(f.pixels(), &[255, 0, 0, 255, 0, 0, 255, 255]);
    }

    #[test]
    fn malformed_frame_is_ignored() {
        let data = [0u8; 7];
        let src = VideoFrame {
            data: &data,
            width: 2,
            height: 2,
            pitch: 4,
            format: PixelFormat::Rgb565,
            rotation: Rotation::None,
        };
        let mut dst = frame_of(&[1, 2, 3, 4], 1, 1, 4, PixelFormat::Xrgb8888);
        let before = dst.clone();
        convert_frame(&src, &mut dst);
        assert_eq!(dst, before);
    }

    #[test]
    fn overflowing_geometry_is_ignored() {
        let data = [0u8; 4];
        let src = VideoFrame {
            data: &data,
            width: u32::MAX,
            height: u32::MAX,
            pitch: 0,
            format: PixelFormat::Xrgb8888,
            rotation: Rotation::None,
        };
        let mut dst = frame_of(&[1, 2, 3, 4], 1, 1, 4, PixelFormat::Xrgb8888);
        let before = dst.clone();
        convert_frame(&src, &mut dst);
        assert_eq!(dst, before);
    }

    #[test]
    fn reuses_allocation_for_same_size() {
        let data = [0u8; 16];
        let mut dst = frame_of(&data, 2, 2, 8, PixelFormat::Xrgb8888);
        let ptr = dst.pixels().as_ptr();
        let src = VideoFrame {
            data: &data,
            width: 2,
            height: 2,
            pitch: 8,
            format: PixelFormat::Xrgb8888,
            rotation: Rotation::None,
        };
        convert_frame(&src, &mut dst);
        assert_eq!(dst.pixels().as_ptr(), ptr);
    }

    fn geometry(base: (u32, u32), max: (u32, u32), aspect_ratio: f32) -> GameGeometry {
        GameGeometry {
            base_width: base.0,
            base_height: base.1,
            max_width: max.0,
            max_height: max.1,
            aspect_ratio,
        }
    }

    #[test]
    fn upright_geometry_of_a_quarter_turn_swaps_sides_and_stays_portrait() {
        for rotation in [Rotation::Quarter, Rotation::ThreeQuarters] {
            // FinalBurn Neo announces the upright 3/4, MAME 2003-Plus the 4/3 of the lying image.
            for announced in [0.75, 4.0 / 3.0] {
                assert_eq!(
                    upright_geometry(geometry((288, 224), (320, 256), announced), rotation),
                    geometry((224, 288), (256, 320), 0.75),
                    "{rotation:?} {announced}"
                );
            }
            assert_eq!(
                upright_geometry(geometry((256, 240), (256, 240), 1.25), rotation).aspect_ratio,
                0.8
            );
            assert_eq!(
                upright_geometry(geometry((224, 224), (224, 224), 1.0), rotation),
                geometry((224, 224), (224, 224), 1.0)
            );
            // Not announced, or nonsense: the ratio of the swapped sides.
            for invalid in [0.0, -1.0, f32::NAN, f32::INFINITY] {
                assert_eq!(
                    upright_geometry(geometry((256, 240), (256, 240), invalid), rotation),
                    geometry((240, 256), (240, 256), 0.9375),
                    "{rotation:?} {invalid}"
                );
            }
        }
    }

    #[test]
    fn upright_geometry_without_a_quarter_turn_is_unchanged() {
        for rotation in [Rotation::None, Rotation::Half] {
            for aspect in [4.0 / 3.0, 0.75, 0.0, -1.0] {
                let sent = geometry((288, 224), (320, 256), aspect);
                assert_eq!(upright_geometry(sent, rotation), sent, "{rotation:?}");
            }
        }
    }

    #[test]
    fn fingerprint_is_fnv1a64_of_header_and_pixels() {
        // FNV-1a 64 of the empty input is the offset basis; the header is always hashed.
        let empty = FrameRgba::default();
        let mut expected: u64 = 0xcbf2_9ce4_8422_2325;
        for b in [0u8; 8] {
            expected = (expected ^ u64::from(b)).wrapping_mul(0x100_0000_01b3);
        }
        assert_eq!(empty.fingerprint(), expected);

        let a = frame_of(
            &0x0011_2233u32.to_ne_bytes(),
            1,
            1,
            4,
            PixelFormat::Xrgb8888,
        );
        let b = frame_of(
            &0x0011_2234u32.to_ne_bytes(),
            1,
            1,
            4,
            PixelFormat::Xrgb8888,
        );
        assert_ne!(a.fingerprint(), b.fingerprint());
        // Same pixels, different shape: header makes them differ.
        let wide = frame_of(&[0u8; 8], 2, 1, 8, PixelFormat::Xrgb8888);
        let tall = frame_of(&[0u8; 8], 1, 2, 4, PixelFormat::Xrgb8888);
        assert_ne!(wide.fingerprint(), tall.fingerprint());
        // Frozen reference value: guards against accidental changes of the algorithm.
        assert_eq!(a.fingerprint(), FROZEN_1X1);
    }

    // Independently computed FNV-1a 64 of [1,0,0,0, 1,0,0,0, 0x11,0x22,0x33,0xff].
    const FROZEN_1X1: u64 = 0xdb3d_a0b4_80f9_226c;

    #[test]
    fn png_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("frame.png");
        let f = frame_of(
            &0x0011_2233u32.to_ne_bytes(),
            1,
            1,
            4,
            PixelFormat::Xrgb8888,
        );
        f.write_png(&path).unwrap();
        let decoder =
            png::Decoder::new(std::io::BufReader::new(std::fs::File::open(&path).unwrap()));
        let mut reader = decoder.read_info().unwrap();
        let mut buf = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut buf).unwrap();
        assert_eq!((info.width, info.height), (1, 1));
        assert_eq!(&buf[..info.buffer_size()], &[0x11, 0x22, 0x33, 255]);
        dir.close().unwrap();
        assert!(FrameRgba::default().write_png(&path).is_err());
    }
}
