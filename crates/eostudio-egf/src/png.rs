//! PNG store for EO Studio bitmaps.
//!
//! Encoded PNGs are deterministic: RGBA8, fixed compression and filter
//! settings, and no text or time chunks. Decoding accepts any PNG colour type
//! and bit depth and converts it to RGBA8.

use std::io::Cursor;

use png::{BitDepth, ColorType, Compression, Decoder, Encoder, Filter, Limits, Transformations};

use crate::bitmap::{BitmapError, MAX_DIMENSION, Rgba8Image, invalid};

const MAX_PNG_DECODE_BYTES: usize = 512 * 1024 * 1024;

fn png_error(message: impl Into<String>) -> BitmapError {
    BitmapError::Png(message.into())
}

/// Encodes an RGBA8 image as a deterministic PNG.
///
/// Returns an empty buffer if `image` is invalid; use [`try_encode_png`] when
/// an error is preferable.
pub fn encode_png(image: &Rgba8Image) -> Vec<u8> {
    try_encode_png(image).unwrap_or_default()
}

/// Deterministic PNG encoding with error reporting.
pub fn try_encode_png(image: &Rgba8Image) -> Result<Vec<u8>, BitmapError> {
    image.validate()?;
    let mut out = Vec::new();
    {
        let mut encoder = Encoder::new(&mut out, image.width, image.height);
        encoder.set_color(ColorType::Rgba);
        encoder.set_depth(BitDepth::Eight);
        // Explicit fixed settings: fdeflate-ultrafast and the Up filter.
        encoder.set_compression(Compression::Fast);
        encoder.set_filter(Filter::Up);
        let mut writer = encoder
            .write_header()
            .map_err(|error| png_error(error.to_string()))?;
        writer
            .write_image_data(&image.pixels)
            .map_err(|error| png_error(error.to_string()))?;
        writer
            .finish()
            .map_err(|error| png_error(error.to_string()))?;
    }
    Ok(out)
}

/// Decodes a PNG of any colour type or bit depth into RGBA8.
///
/// RGB, RGBA, grayscale, grayscale+alpha, indexed and tRNS variants are
/// accepted; 16-bit samples are reduced to 8 bits and palettes/bilevel images
/// are expanded. Dimensions are capped at [`MAX_DIMENSION`].
pub fn decode_png(data: &[u8]) -> Result<Rgba8Image, BitmapError> {
    if data.is_empty() {
        return Err(png_error("empty PNG input"));
    }
    let mut decoder = Decoder::new_with_limits(
        Cursor::new(data),
        Limits {
            bytes: MAX_PNG_DECODE_BYTES,
        },
    );
    decoder.set_ignore_text_chunk(true);
    decoder.set_ignore_iccp_chunk(true);
    decoder.set_transformations(Transformations::normalize_to_color8() | Transformations::ALPHA);

    let mut reader = decoder
        .read_info()
        .map_err(|error| png_error(error.to_string()))?;
    let (width, height) = {
        let info = reader.info();
        (info.width, info.height)
    };
    if width == 0 || width > MAX_DIMENSION || height == 0 || height > MAX_DIMENSION {
        return Err(invalid(
            0,
            format!("PNG dimensions {width}x{height} are outside 1..={MAX_DIMENSION}"),
        ));
    }
    let width_usize =
        usize::try_from(width).map_err(|_| invalid(0, "PNG width does not fit in usize"))?;
    let height_usize =
        usize::try_from(height).map_err(|_| invalid(0, "PNG height does not fit in usize"))?;
    let expected_rgba = width_usize
        .checked_mul(height_usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| invalid(0, "PNG output size overflows"))?;

    let (_, bit_depth) = reader.output_color_type();
    if bit_depth != BitDepth::Eight {
        return Err(png_error(format!(
            "unexpected PNG output bit depth {bit_depth:?}"
        )));
    }
    let buffer_size = reader
        .output_buffer_size()
        .ok_or_else(|| png_error("PNG output buffer size overflows"))?;
    let mut buf = vec![0u8; buffer_size];
    let frame = reader
        .next_frame(&mut buf)
        .map_err(|error| png_error(error.to_string()))?;
    if frame.width != width || frame.height != height {
        return Err(png_error(format!(
            "PNG frame dimensions {}x{} do not match header {width}x{height}",
            frame.width, frame.height
        )));
    }
    if frame.bit_depth != BitDepth::Eight {
        return Err(png_error(format!(
            "unexpected PNG frame bit depth {:?}",
            frame.bit_depth
        )));
    }
    let frame_len = frame.buffer_size();
    if frame_len > buf.len() {
        return Err(png_error("PNG frame is larger than its output buffer"));
    }
    let frame_bytes = &buf[..frame_len];

    let pixels = match frame.color_type {
        ColorType::Rgba => {
            if frame_len != expected_rgba {
                return Err(png_error("RGBA PNG frame has an unexpected size"));
            }
            frame_bytes.to_vec()
        }
        ColorType::GrayscaleAlpha => {
            let expected = width_usize
                .checked_mul(height_usize)
                .and_then(|n| n.checked_mul(2))
                .ok_or_else(|| png_error("PNG grayscale frame size overflows"))?;
            if frame_len != expected {
                return Err(png_error("grayscale PNG frame has an unexpected size"));
            }
            let mut pixels = Vec::with_capacity(expected_rgba);
            let (chunks, _) = frame_bytes.as_chunks::<2>();
            for chunk in chunks {
                let gray = chunk[0];
                let alpha = chunk[1];
                pixels.extend_from_slice(&[gray, gray, gray, alpha]);
            }
            pixels
        }
        ColorType::Rgb => {
            let expected = width_usize
                .checked_mul(height_usize)
                .and_then(|n| n.checked_mul(3))
                .ok_or_else(|| png_error("PNG RGB frame size overflows"))?;
            if frame_len != expected {
                return Err(png_error("RGB PNG frame has an unexpected size"));
            }
            let mut pixels = Vec::with_capacity(expected_rgba);
            let (chunks, _) = frame_bytes.as_chunks::<3>();
            for chunk in chunks {
                pixels.extend_from_slice(&[chunk[0], chunk[1], chunk[2], 0xFF]);
            }
            pixels
        }
        ColorType::Grayscale => {
            let expected = width_usize
                .checked_mul(height_usize)
                .ok_or_else(|| png_error("PNG grayscale frame size overflows"))?;
            if frame_len != expected {
                return Err(png_error("grayscale PNG frame has an unexpected size"));
            }
            let mut pixels = Vec::with_capacity(expected_rgba);
            for &gray in frame_bytes {
                pixels.extend_from_slice(&[gray, gray, gray, 0xFF]);
            }
            pixels
        }
        ColorType::Indexed => {
            return Err(png_error("indexed PNG was not expanded to RGBA8"));
        }
    };
    if pixels.len() != expected_rgba {
        return Err(png_error("converted PNG frame has an unexpected size"));
    }
    Ok(Rgba8Image {
        width,
        height,
        pixels,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_image() -> Rgba8Image {
        Rgba8Image::new(
            2,
            2,
            vec![255, 0, 0, 255, 0, 255, 0, 128, 0, 0, 255, 0, 10, 20, 30, 40],
        )
        .expect("valid image")
    }

    #[test]
    fn png_round_trip_and_determinism() {
        let image = sample_image();
        let first = encode_png(&image);
        let second = encode_png(&image);
        assert_eq!(first, second, "PNG output must be deterministic");
        let decoded = decode_png(&first).expect("decode PNG");
        assert_eq!(decoded, image);
        assert!(!first.windows(4).any(|chunk| chunk == b"tEXt"));
        assert!(!first.windows(4).any(|chunk| chunk == b"tIME"));
        assert!(!first.windows(4).any(|chunk| chunk == b"zTXt"));
    }

    #[test]
    fn invalid_images_return_errors() {
        let bad = Rgba8Image {
            width: 2,
            height: 2,
            pixels: vec![0; 3],
        };
        assert!(try_encode_png(&bad).is_err());
        assert!(decode_png(&[]).is_err());
        assert!(decode_png(b"not a png").is_err());
        assert!(decode_png(b"\x89PNG\r\n\x1a\n").is_err());
    }

    fn encode_with(
        width: u32,
        height: u32,
        color: ColorType,
        depth: BitDepth,
        data: &[u8],
        palette: Option<&[u8]>,
        trns: Option<&[u8]>,
    ) -> Vec<u8> {
        let mut out = Vec::new();
        {
            let mut encoder = Encoder::new(&mut out, width, height);
            encoder.set_color(color);
            encoder.set_depth(depth);
            if let Some(palette) = palette {
                encoder.set_palette(palette);
            }
            if let Some(trns) = trns {
                encoder.set_trns(trns);
            }
            let mut writer = encoder.write_header().expect("test png header");
            writer.write_image_data(data).expect("test png data");
            writer.finish().expect("test png finish");
        }
        out
    }

    #[test]
    fn decodes_rgb_grey_palette_and_16_bit_pngs() {
        let rgb = encode_with(
            2,
            1,
            ColorType::Rgb,
            BitDepth::Eight,
            &[1, 2, 3, 4, 5, 6],
            None,
            None,
        );
        let image = decode_png(&rgb).expect("decode RGB");
        assert_eq!(&image.pixels, &[1, 2, 3, 255, 4, 5, 6, 255]);

        let grey = encode_with(
            2,
            1,
            ColorType::Grayscale,
            BitDepth::Eight,
            &[10, 20],
            None,
            None,
        );
        let image = decode_png(&grey).expect("decode greyscale");
        assert_eq!(&image.pixels, &[10, 10, 10, 255, 20, 20, 20, 255]);

        let palette = encode_with(
            2,
            1,
            ColorType::Indexed,
            BitDepth::Eight,
            &[0, 1],
            Some(&[255, 0, 0, 0, 255, 0]),
            Some(&[0, 255]),
        );
        let image = decode_png(&palette).expect("decode palette");
        assert_eq!(&image.pixels, &[255, 0, 0, 0, 0, 255, 0, 255]);

        // 16-bit RGBA, big-endian samples: only the high byte is kept.
        let rgba16 = encode_with(
            1,
            1,
            ColorType::Rgba,
            BitDepth::Sixteen,
            &[0x12, 0x34, 0x56, 0x78, 0x9A, 0xBC, 0xDE, 0xF0],
            None,
            None,
        );
        let image = decode_png(&rgba16).expect("decode 16-bit RGBA");
        assert_eq!(&image.pixels, &[0x12, 0x56, 0x9A, 0xDE]);

        let grey16 = encode_with(
            1,
            1,
            ColorType::Grayscale,
            BitDepth::Sixteen,
            &[0x80, 0x01],
            None,
            None,
        );
        let image = decode_png(&grey16).expect("decode 16-bit greyscale");
        assert_eq!(&image.pixels, &[0x80, 0x80, 0x80, 255]);
    }
}
