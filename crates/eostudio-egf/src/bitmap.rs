//! Bitmap (DIB) decoding and encoding.
//!
//! An `RT_BITMAP` resource in an EGF contains a packed DIB: a
//! `BITMAPINFOHEADER` (or a V2/V3/V4/V5 header), optional BI_BITFIELDS masks,
//! an optional colour table, and pixel rows padded to four bytes. There is no
//! `BITMAPFILEHEADER`. Reference: Windows `wingdi.h` / `BITMAPINFOHEADER` and
//! the 0.0.28 EGF survey (`docs/milestones/M0-survey.md`).
//!
//! Decoding produces an RGBA8 image and a [`BitmapFormat`] that records only
//! what affects the decoded pixels or the bitmap type: bit depth, compression
//! and channel masks. Header metadata that no client uses, extended/V4/V5
//! header tails, palettes for true-colour DIBs, non-zero row padding, unused
//! pixel bits, trailing bytes, DPI fields and raw `biSizeImage`/`biClr*` values
//! are normalised on import and written canonically on encode. This follows
//! the M2.1 decision recorded in `docs/milestones/M2.md` and `docs/egf.md`.

use serde::{Deserialize, Serialize};

/// Maximum supported width or height, in pixels.
pub const MAX_DIMENSION: u32 = 8192;
/// Maximum decoded pixel payload of one bitmap (8192 x 8192 x 4 bytes).
pub const MAX_BITMAP_PIXEL_BYTES: u64 = 256 * 1024 * 1024;

/// `BI_RGB`: uncompressed pixel rows.
pub const BI_RGB: u32 = 0;
/// `BI_BITFIELDS`: channel masks select the bits of each pixel.
pub const BI_BITFIELDS: u32 = 3;

/// Errors from DIB and PNG processing. Offsets are into the DIB (or PNG input
/// for validation errors that have no meaningful PNG byte offset).
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum BitmapError {
    #[error("offset {offset:#x}: {message}")]
    Invalid { offset: usize, message: String },
    #[error("PNG: {0}")]
    Png(String),
}

pub(crate) fn invalid(offset: usize, message: impl Into<String>) -> BitmapError {
    BitmapError::Invalid {
        offset,
        message: message.into(),
    }
}

/// A decoded RGBA8 image, stored top-down with four bytes per pixel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rgba8Image {
    pub width: u32,
    pub height: u32,
    /// `width * height * 4` bytes in R, G, B, A order.
    pub pixels: Vec<u8>,
}

impl Rgba8Image {
    /// Creates an image after checking its dimensions and pixel buffer length.
    pub fn new(width: u32, height: u32, pixels: Vec<u8>) -> Result<Self, BitmapError> {
        let image = Self {
            width,
            height,
            pixels,
        };
        image.validate()?;
        Ok(image)
    }

    /// Alias for [`Rgba8Image::new`].
    pub fn from_rgba(width: u32, height: u32, pixels: Vec<u8>) -> Result<Self, BitmapError> {
        Self::new(width, height, pixels)
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    /// Checks the dimensions and that `pixels` holds exactly `width * height * 4`
    /// bytes. Returns `(width, height)` as `usize` on success.
    pub(crate) fn validate(&self) -> Result<(usize, usize), BitmapError> {
        if self.width == 0
            || self.width > MAX_DIMENSION
            || self.height == 0
            || self.height > MAX_DIMENSION
        {
            return Err(invalid(
                0,
                format!(
                    "image dimensions {}x{} are outside 1..={MAX_DIMENSION}",
                    self.width, self.height
                ),
            ));
        }
        let width = usize::try_from(self.width)
            .map_err(|_| invalid(0, "image width does not fit in usize"))?;
        let height = usize::try_from(self.height)
            .map_err(|_| invalid(0, "image height does not fit in usize"))?;
        let expected = width
            .checked_mul(height)
            .and_then(|n| n.checked_mul(4))
            .ok_or_else(|| invalid(0, "pixel buffer size overflows"))?;
        if self.pixels.len() != expected {
            return Err(invalid(
                self.pixels.len(),
                format!(
                    "pixel buffer has {} bytes, expected {expected}",
                    self.pixels.len()
                ),
            ));
        }
        Ok((width, height))
    }
}

/// Channel masks for `BI_BITFIELDS` DIBs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct BitfieldMasks {
    pub red: u32,
    pub green: u32,
    pub blue: u32,
    /// Present for headers that carry an alpha mask (V3 and later); zero masks
    /// are treated as absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alpha: Option<u32>,
}

/// The canonical format of a clean DIB: only what affects the decoded pixels
/// or the bitmap's type. Encoding always writes a 40-byte `BITMAPINFOHEADER`
/// (or a 56-byte V3 header when an explicit alpha mask is needed), bottom-up
/// rows, `biPlanes = 1`, zero DPI fields, `biClrUsed`/`biClrImportant = 0`,
/// `biSizeImage = stride * height` and zero row padding.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct BitmapFormat {
    /// `biBitCount`: 16, 24 or 32.
    pub bit_depth: u16,
    /// `biCompression`: `BI_RGB` (0) or `BI_BITFIELDS` (3).
    pub compression: u32,
    /// Explicit channel masks for `BI_BITFIELDS`; `None` for `BI_RGB`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub masks: Option<BitfieldMasks>,
}

impl BitmapFormat {
    /// Format for a new bitmap (added or replaced from a PNG): 24-bpp
    /// `BI_RGB` with a canonical bottom-up 40-byte header. The alpha channel
    /// of the image is discarded; black (0, 0, 0) is left as it is for the
    /// client's colour key.
    pub fn default_new() -> Self {
        Self {
            bit_depth: 24,
            compression: BI_RGB,
            masks: None,
        }
    }
}

impl Default for BitmapFormat {
    fn default() -> Self {
        Self::default_new()
    }
}

#[derive(Debug, Clone, Copy)]
struct Channel {
    mask: u32,
    shift: u8,
    width: u8,
}

impl Channel {
    fn from_mask(
        mask: u32,
        pixel_mask: u32,
        offset: usize,
        name: &str,
    ) -> Result<Option<Self>, BitmapError> {
        if mask == 0 {
            return Ok(None);
        }
        if mask & !pixel_mask != 0 {
            return Err(invalid(
                offset,
                format!("{name} mask {mask:#x} exceeds the pixel width"),
            ));
        }
        let shift = mask.trailing_zeros() as u8;
        let width = mask.count_ones() as u8;
        let shifted = u64::from(mask >> shift);
        let expected = if width >= 32 {
            u64::from(u32::MAX)
        } else {
            (1u64 << width) - 1
        };
        if shifted != expected {
            return Err(invalid(
                offset,
                format!("{name} mask {mask:#x} is not contiguous"),
            ));
        }
        if width > 8 {
            return Err(invalid(
                offset,
                format!("{name} mask width {width} is greater than 8 bits"),
            ));
        }
        Ok(Some(Self { mask, shift, width }))
    }

    fn extract(self, raw: u32) -> u8 {
        let value = (raw & self.mask) >> self.shift;
        expand_channel(value, self.width)
    }

    fn place(self, byte: u8) -> u32 {
        let value = contract_channel(byte, self.width);
        (value << self.shift) & self.mask
    }
}

struct EffectiveMasks {
    red: Option<Channel>,
    green: Option<Channel>,
    blue: Option<Channel>,
    alpha: Option<Channel>,
}

fn resolve_masks(
    bit_depth: u16,
    compression: u32,
    masks: Option<BitfieldMasks>,
    offset: usize,
) -> Result<EffectiveMasks, BitmapError> {
    let pixel_mask = match bit_depth {
        16 => 0xFFFF,
        24 => 0xFF_FFFF,
        32 => u32::MAX,
        _ => {
            return Err(invalid(
                offset,
                format!("unsupported bit depth {bit_depth}"),
            ));
        }
    };
    let (red_mask, green_mask, blue_mask, alpha_mask) = match compression {
        BI_RGB => match bit_depth {
            // Windows 16-bpp BI_RGB is X1R5G5B5 (5-5-5).
            16 => (0x7C00, 0x03E0, 0x001F, None),
            24 => (0x00FF_0000, 0x0000_FF00, 0x0000_00FF, None),
            32 => (0x00FF_0000, 0x0000_FF00, 0x0000_00FF, Some(0xFF00_0000)),
            _ => {
                return Err(invalid(
                    offset,
                    format!("unsupported bit depth {bit_depth}"),
                ));
            }
        },
        BI_BITFIELDS => {
            let masks =
                masks.ok_or_else(|| invalid(offset, "BI_BITFIELDS bitmap has no channel masks"))?;
            (masks.red, masks.green, masks.blue, masks.alpha)
        }
        other => {
            return Err(invalid(
                offset,
                format!("unsupported compression method {other}"),
            ));
        }
    };

    let red = Channel::from_mask(red_mask, pixel_mask, offset, "red")?;
    let green = Channel::from_mask(green_mask, pixel_mask, offset, "green")?;
    let blue = Channel::from_mask(blue_mask, pixel_mask, offset, "blue")?;
    let alpha = match alpha_mask {
        Some(mask) => Channel::from_mask(mask, pixel_mask, offset, "alpha")?,
        None => None,
    };

    let channels = [red, green, blue, alpha];
    for i in 0..channels.len() {
        for j in (i + 1)..channels.len() {
            if let (Some(a), Some(b)) = (channels[i], channels[j])
                && a.mask & b.mask != 0
            {
                return Err(invalid(
                    offset,
                    format!("channel masks {:#x} and {:#x} overlap", a.mask, b.mask),
                ));
            }
        }
    }

    Ok(EffectiveMasks {
        red,
        green,
        blue,
        alpha,
    })
}

fn read_slice<'a>(
    data: &'a [u8],
    offset: usize,
    length: usize,
    what: &str,
) -> Result<&'a [u8], BitmapError> {
    let end = offset
        .checked_add(length)
        .ok_or_else(|| invalid(offset, format!("{what}: offset overflows")))?;
    data.get(offset..end)
        .ok_or_else(|| invalid(offset, format!("{what}: lies past the end of the input")))
}

fn read_u16(data: &[u8], offset: usize, what: &str) -> Result<u16, BitmapError> {
    let bytes = read_slice(data, offset, 2, what)?;
    let array: [u8; 2] = bytes
        .try_into()
        .map_err(|_| invalid(offset, format!("{what}: short read")))?;
    Ok(u16::from_le_bytes(array))
}

fn read_u32(data: &[u8], offset: usize, what: &str) -> Result<u32, BitmapError> {
    let bytes = read_slice(data, offset, 4, what)?;
    let array: [u8; 4] = bytes
        .try_into()
        .map_err(|_| invalid(offset, format!("{what}: short read")))?;
    Ok(u32::from_le_bytes(array))
}

fn read_i32(data: &[u8], offset: usize, what: &str) -> Result<i32, BitmapError> {
    read_u32(data, offset, what).map(|value| value as i32)
}

/// Expands an n-bit channel value to 8 bits by replicating its high bits.
///
/// For 5 bits this is `(v << 3) | (v >> 2)`, for 6 bits `(v << 2) | (v >> 4)`,
/// and so on for every width 1..=8. [`contract_channel`] is the exact inverse
/// on the expanded values (proved for every width and value in the tests).
pub fn expand_channel(value: u32, bits: u8) -> u8 {
    if bits == 0 {
        return 0;
    }
    if bits >= 8 {
        return (value & 0xFF) as u8;
    }
    let mask = (1u32 << bits) - 1;
    let value = value & mask;
    let mut acc = 0u32;
    let mut filled = 0u8;
    while filled < 8 {
        acc = (acc << bits) | value;
        filled += bits;
    }
    ((acc >> (filled - 8)) & 0xFF) as u8
}

/// Extracts the original n-bit channel value from its 8-bit expansion.
pub fn contract_channel(byte: u8, bits: u8) -> u32 {
    if bits == 0 {
        0
    } else if bits >= 8 {
        u32::from(byte)
    } else {
        u32::from(byte) >> (8 - bits)
    }
}

fn extract_channel(channel: Option<Channel>, raw: u32) -> u8 {
    match channel {
        Some(channel) => channel.extract(raw),
        None => 0,
    }
}

fn read_pixel_raw(row: &[u8], x: usize, bytes_per_pixel: usize) -> u32 {
    let start = x * bytes_per_pixel;
    let bytes = &row[start..start + bytes_per_pixel];
    match bytes_per_pixel {
        2 => u32::from(bytes[0]) | (u32::from(bytes[1]) << 8),
        3 => u32::from(bytes[0]) | (u32::from(bytes[1]) << 8) | (u32::from(bytes[2]) << 16),
        4 => u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]),
        _ => 0,
    }
}

/// The fields of a validated DIB header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DibHeader {
    pub header_size: u32,
    pub width: u32,
    pub height: u32,
    pub top_down: bool,
    pub planes: u16,
    pub bit_depth: u16,
    pub compression: u32,
    pub size_image: u32,
    pub x_pels_per_meter: i32,
    pub y_pels_per_meter: i32,
    pub clr_used: u32,
    pub clr_important: u32,
}

/// Shared DIB header validator used by [`decode_dib`] and the EGF reader
/// (`crate::pe::read_egf`). It enforces the header sizes, dimensions, bit
/// depths, compression methods and pixel caps the codec supports, so both
/// paths accept and reject exactly the same headers.
pub fn validate_dib_header(data: &[u8]) -> Result<DibHeader, BitmapError> {
    if data.len() < 40 {
        return Err(invalid(
            0,
            format!(
                "BITMAPINFOHEADER is shorter than 40 bytes ({} bytes)",
                data.len()
            ),
        ));
    }
    let header_size = read_u32(data, 0, "BITMAPINFOHEADER biSize")?;
    if !matches!(header_size, 40 | 52 | 56 | 108 | 124) {
        return Err(invalid(
            0,
            format!("unsupported DIB header size {header_size}"),
        ));
    }
    let header_size_usize = usize::try_from(header_size)
        .map_err(|_| invalid(0, "DIB header size does not fit in usize"))?;
    if data.len() < header_size_usize {
        return Err(invalid(
            0,
            format!(
                "DIB header of {header_size_usize} bytes is truncated (input is {} bytes)",
                data.len()
            ),
        ));
    }
    let width_i32 = read_i32(data, 4, "BITMAPINFOHEADER biWidth")?;
    if width_i32 <= 0 {
        return Err(invalid(
            4,
            format!("bitmap width {width_i32} is not positive"),
        ));
    }
    let width =
        u32::try_from(width_i32).map_err(|_| invalid(4, "bitmap width does not fit in u32"))?;
    if width > MAX_DIMENSION {
        return Err(invalid(
            4,
            format!("bitmap width {width} exceeds {MAX_DIMENSION}"),
        ));
    }
    let height_i32 = read_i32(data, 8, "BITMAPINFOHEADER biHeight")?;
    if height_i32 == 0 {
        return Err(invalid(8, "bitmap height is zero"));
    }
    let top_down = height_i32 < 0;
    let height = height_i32.unsigned_abs();
    if height > MAX_DIMENSION {
        return Err(invalid(
            8,
            format!("bitmap height {height} exceeds {MAX_DIMENSION}"),
        ));
    }
    let planes = read_u16(data, 12, "BITMAPINFOHEADER biPlanes")?;
    let bit_depth = read_u16(data, 14, "BITMAPINFOHEADER biBitCount")?;
    if !matches!(bit_depth, 16 | 24 | 32) {
        return Err(invalid(14, format!("unsupported bit depth {bit_depth}")));
    }
    let compression = read_u32(data, 16, "BITMAPINFOHEADER biCompression")?;
    if !matches!(compression, BI_RGB | BI_BITFIELDS) {
        return Err(invalid(
            16,
            format!("unsupported compression method {compression}"),
        ));
    }
    let pixel_bytes = u64::from(width)
        .checked_mul(u64::from(height))
        .and_then(|pixels| pixels.checked_mul(u64::from(bit_depth)))
        .map(|bits| bits.div_ceil(8))
        .ok_or_else(|| invalid(0, "bitmap pixel size overflows"))?;
    if pixel_bytes > MAX_BITMAP_PIXEL_BYTES {
        return Err(invalid(
            0,
            format!(
                "bitmap pixel payload {pixel_bytes} bytes exceeds the {MAX_BITMAP_PIXEL_BYTES} byte limit"
            ),
        ));
    }
    Ok(DibHeader {
        header_size,
        width,
        height,
        top_down,
        planes,
        bit_depth,
        compression,
        size_image: read_u32(data, 20, "BITMAPINFOHEADER biSizeImage")?,
        x_pels_per_meter: read_i32(data, 24, "BITMAPINFOHEADER biXPelsPerMeter")?,
        y_pels_per_meter: read_i32(data, 28, "BITMAPINFOHEADER biYPelsPerMeter")?,
        clr_used: read_u32(data, 32, "BITMAPINFOHEADER biClrUsed")?,
        clr_important: read_u32(data, 36, "BITMAPINFOHEADER biClrImportant")?,
    })
}

/// Decodes a packed DIB (an `RT_BITMAP` resource) into RGBA8 and a clean
/// [`BitmapFormat`]. Format fields are preserved; junk side bytes are dropped.
pub fn decode_dib(data: &[u8]) -> Result<(Rgba8Image, BitmapFormat), BitmapError> {
    let header = validate_dib_header(data)?;
    let header_size = header.header_size;
    let header_size_usize = header_size as usize;
    let width = header.width;
    let width_usize = width as usize;
    let height = header.height;
    let height_usize = height as usize;
    let top_down = header.top_down;
    let bit_depth = header.bit_depth;
    let compression = header.compression;
    let clr_used = header.clr_used;

    let (masks, masks_end) = if compression == BI_BITFIELDS {
        if header_size == 40 {
            let red = read_u32(data, 40, "BI_BITFIELDS red mask")?;
            let green = read_u32(data, 44, "BI_BITFIELDS green mask")?;
            let blue = read_u32(data, 48, "BI_BITFIELDS blue mask")?;
            (
                Some(BitfieldMasks {
                    red,
                    green,
                    blue,
                    alpha: None,
                }),
                52usize,
            )
        } else {
            let red = read_u32(data, 40, "DIB red mask")?;
            let green = read_u32(data, 44, "DIB green mask")?;
            let blue = read_u32(data, 48, "DIB blue mask")?;
            let alpha = if header_size >= 56 {
                let value = read_u32(data, 52, "DIB alpha mask")?;
                (value != 0).then_some(value)
            } else {
                None
            };
            (
                Some(BitfieldMasks {
                    red,
                    green,
                    blue,
                    alpha,
                }),
                header_size_usize,
            )
        }
    } else {
        (None, header_size_usize)
    };

    let palette_entries = usize::try_from(clr_used)
        .map_err(|_| invalid(32, "bitmap colour table entry count does not fit in usize"))?;
    let palette_len = palette_entries
        .checked_mul(4)
        .ok_or_else(|| invalid(32, "bitmap colour table size overflows"))?;
    let _ = read_slice(data, masks_end, palette_len, "bitmap colour table")?;
    let pixel_offset = masks_end
        .checked_add(palette_len)
        .ok_or_else(|| invalid(masks_end, "pixel data offset overflows"))?;

    let bits_per_row = width_usize
        .checked_mul(usize::from(bit_depth))
        .ok_or_else(|| invalid(4, "bitmap row size overflows"))?;
    let row_bytes = bits_per_row
        .checked_add(7)
        .ok_or_else(|| invalid(4, "bitmap row size overflows"))?
        / 8;
    let stride = row_bytes
        .checked_add(3)
        .ok_or_else(|| invalid(4, "bitmap row stride overflows"))?
        / 4
        * 4;
    let pixel_len = stride
        .checked_mul(height_usize)
        .ok_or_else(|| invalid(8, "bitmap pixel data size overflows"))?;
    let pixel_data = read_slice(data, pixel_offset, pixel_len, "bitmap pixel data")?;
    let effective = resolve_masks(bit_depth, compression, masks, pixel_offset)?;
    let bytes_per_pixel = usize::from(bit_depth / 8);

    let rgba_len = width_usize
        .checked_mul(height_usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| invalid(0, "RGBA image size overflows"))?;
    let mut pixels = vec![0u8; rgba_len];

    for stored_row in 0..height_usize {
        let row_start = stored_row * stride;
        let row = &pixel_data[row_start..row_start + stride];
        let row_pixels = &row[..row_bytes];

        let image_y = if top_down {
            stored_row
        } else {
            height_usize - 1 - stored_row
        };
        let out_row = image_y * width_usize * 4;
        for x in 0..width_usize {
            let raw = read_pixel_raw(row_pixels, x, bytes_per_pixel);
            let red = extract_channel(effective.red, raw);
            let green = extract_channel(effective.green, raw);
            let blue = extract_channel(effective.blue, raw);
            let alpha = match effective.alpha {
                Some(channel) => channel.extract(raw),
                None => 0xFF,
            };
            let at = out_row + x * 4;
            pixels[at] = red;
            pixels[at + 1] = green;
            pixels[at + 2] = blue;
            pixels[at + 3] = alpha;
        }
    }

    let image = Rgba8Image {
        width,
        height,
        pixels,
    };
    let format = BitmapFormat {
        bit_depth,
        compression,
        masks,
    };
    Ok((image, format))
}

/// Encodes RGBA8 pixels and a [`BitmapFormat`] back into canonical DIB bytes.
///
/// The output is a clean bottom-up 40-byte `BITMAPINFOHEADER` (or 56-byte V3
/// header when `BI_BITFIELDS` carries an explicit alpha mask), with three (or
/// four) masks, `biSizeImage = stride * height`, zero DPI/colour fields, zero
/// row padding and no trailing bytes.
pub fn encode_dib(image: &Rgba8Image, format: &BitmapFormat) -> Result<Vec<u8>, BitmapError> {
    let (width, height) = image.validate()?;
    let width_u32 = image.width;
    let height_u32 = image.height;

    if !matches!(format.bit_depth, 16 | 24 | 32) {
        return Err(invalid(
            0,
            format!("unsupported bit depth {}", format.bit_depth),
        ));
    }
    if !matches!(format.compression, BI_RGB | BI_BITFIELDS) {
        return Err(invalid(
            0,
            format!("unsupported compression method {}", format.compression),
        ));
    }
    if format.compression == BI_BITFIELDS && format.masks.is_none() {
        return Err(invalid(0, "BI_BITFIELDS bitmap has no channel masks"));
    }
    if format.compression == BI_RGB && format.masks.is_some() {
        return Err(invalid(
            0,
            "BI_RGB bitmap must not carry explicit channel masks",
        ));
    }

    let effective = resolve_masks(format.bit_depth, format.compression, format.masks, 0)?;
    let bytes_per_pixel = usize::from(format.bit_depth / 8);
    let bits_per_row = width
        .checked_mul(usize::from(format.bit_depth))
        .ok_or_else(|| invalid(0, "bitmap row size overflows"))?;
    let row_bytes = bits_per_row
        .checked_add(7)
        .ok_or_else(|| invalid(0, "bitmap row size overflows"))?
        / 8;
    let stride = row_bytes
        .checked_add(3)
        .ok_or_else(|| invalid(0, "bitmap row stride overflows"))?
        / 4
        * 4;
    let pixel_len = stride
        .checked_mul(height)
        .ok_or_else(|| invalid(0, "bitmap pixel data size overflows"))?;
    let pad_len = stride - row_bytes;
    let size_image = u32::try_from(pixel_len)
        .map_err(|_| invalid(0, "bitmap computed size_image does not fit in u32"))?;

    // The 40-byte core header can carry only the three colour masks after it.
    // An explicit alpha mask needs the 56-byte V3 header layout.
    let has_alpha_mask = format.compression == BI_BITFIELDS
        && format.masks.is_some_and(|masks| masks.alpha.is_some());
    let header_size: usize = if has_alpha_mask { 56 } else { 40 };
    let mask_bytes_after_header = if header_size == 40 && format.compression == BI_BITFIELDS {
        12usize
    } else {
        0
    };
    let total_len = header_size
        .checked_add(mask_bytes_after_header)
        .and_then(|n| n.checked_add(pixel_len))
        .ok_or_else(|| invalid(0, "DIB output size overflows"))?;
    let mut out = Vec::with_capacity(total_len);

    out.extend_from_slice(&(header_size as u32).to_le_bytes());
    let width_i32 =
        i32::try_from(width_u32).map_err(|_| invalid(0, "bitmap width does not fit in i32"))?;
    let height_i32 =
        i32::try_from(height_u32).map_err(|_| invalid(0, "bitmap height does not fit in i32"))?;
    out.extend_from_slice(&width_i32.to_le_bytes());
    out.extend_from_slice(&height_i32.to_le_bytes()); // canonical bottom-up rows
    out.extend_from_slice(&1u16.to_le_bytes()); // biPlanes
    out.extend_from_slice(&format.bit_depth.to_le_bytes());
    out.extend_from_slice(&format.compression.to_le_bytes());
    out.extend_from_slice(&size_image.to_le_bytes());
    out.extend_from_slice(&0i32.to_le_bytes()); // biXPelsPerMeter
    out.extend_from_slice(&0i32.to_le_bytes()); // biYPelsPerMeter
    out.extend_from_slice(&0u32.to_le_bytes()); // biClrUsed
    out.extend_from_slice(&0u32.to_le_bytes()); // biClrImportant

    if format.compression == BI_BITFIELDS {
        let masks = format
            .masks
            .ok_or_else(|| invalid(0, "BI_BITFIELDS bitmap has no channel masks"))?;
        out.extend_from_slice(&masks.red.to_le_bytes());
        out.extend_from_slice(&masks.green.to_le_bytes());
        out.extend_from_slice(&masks.blue.to_le_bytes());
        if has_alpha_mask {
            out.extend_from_slice(&masks.alpha.unwrap_or(0).to_le_bytes());
        }
    }

    for stored_row in 0..height {
        let image_y = height - 1 - stored_row;
        let row_base = image_y * width * 4;
        for x in 0..width {
            let at = row_base + x * 4;
            let red = image.pixels[at];
            let green = image.pixels[at + 1];
            let blue = image.pixels[at + 2];
            let alpha = image.pixels[at + 3];

            let mut raw = 0u32;
            if let Some(channel) = effective.red {
                raw |= channel.place(red);
            }
            if let Some(channel) = effective.green {
                raw |= channel.place(green);
            }
            if let Some(channel) = effective.blue {
                raw |= channel.place(blue);
            }
            if let Some(channel) = effective.alpha {
                raw |= channel.place(alpha);
            }
            match bytes_per_pixel {
                2 => out.extend_from_slice(&(raw as u16).to_le_bytes()),
                3 => {
                    let bytes = raw.to_le_bytes();
                    out.extend_from_slice(&bytes[..3]);
                }
                4 => out.extend_from_slice(&raw.to_le_bytes()),
                _ => return Err(invalid(0, "unsupported pixel byte width")),
            }
        }
        if pad_len > 0 {
            out.resize(out.len() + pad_len, 0);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rgba(width: u32, height: u32, pixels: Vec<u8>) -> Rgba8Image {
        Rgba8Image::new(width, height, pixels).expect("test image is valid")
    }

    #[test]
    fn channel_expansion_and_contraction_are_exact() {
        for bits in 1..=8u8 {
            let max = (1u32 << bits) - 1;
            for value in 0..=max {
                let expanded = expand_channel(value, bits);
                assert_eq!(
                    contract_channel(expanded, bits),
                    value,
                    "bits={bits} value={value} expanded={expanded:#x}"
                );
            }
        }
        // Explicitly check the two standard 16-bpp widths.
        for value in 0..32u32 {
            assert_eq!(contract_channel(expand_channel(value, 5), 5), value);
        }
        for value in 0..64u32 {
            assert_eq!(contract_channel(expand_channel(value, 6), 6), value);
        }
    }

    #[test]
    fn default_new_is_24bpp_rgb_bottom_up() {
        let format = BitmapFormat::default_new();
        assert_eq!(format.bit_depth, 24);
        assert_eq!(format.compression, BI_RGB);
        assert_eq!(format.masks, None);
        assert_eq!(BitmapFormat::default(), format);

        let image = rgba(2, 1, vec![1, 2, 3, 4, 5, 6, 7, 8]);
        let dib = encode_dib(&image, &format).expect("encode default DIB");
        let (decoded, decoded_format) = decode_dib(&dib).expect("decode default DIB");
        assert_eq!(decoded, rgba(2, 1, vec![1, 2, 3, 255, 5, 6, 7, 255]));
        assert_eq!(decoded_format, format);
    }

    #[test]
    fn hand_built_16bpp_rgb555_drops_padding_and_high_bit() {
        // 3x2, bottom-up, RGB555 with the unused high bit set on one pixel and
        // non-zero padding bytes after each row.
        let width = 3u16;
        let height = 2u16;
        let stride = 8usize; // 3*2 = 6 -> 8
        let mut dib = Vec::new();
        dib.extend_from_slice(&40u32.to_le_bytes());
        dib.extend_from_slice(&i32::from(width).to_le_bytes());
        dib.extend_from_slice(&i32::from(height).to_le_bytes());
        dib.extend_from_slice(&1u16.to_le_bytes());
        dib.extend_from_slice(&16u16.to_le_bytes());
        dib.extend_from_slice(&BI_RGB.to_le_bytes());
        dib.extend_from_slice(&123u32.to_le_bytes()); // odd biSizeImage is normalised
        dib.extend_from_slice(&2835i32.to_le_bytes());
        dib.extend_from_slice(&5906i32.to_le_bytes());
        dib.extend_from_slice(&0u32.to_le_bytes());
        dib.extend_from_slice(&0u32.to_le_bytes());
        // stored row 0 (bottom row): pixels black, (31,0,0), (0,63,0) with high bit
        let row0 = [0x0000u16, 0x7C00, 0x83E0];
        let row1 = [0x001F, 0x8000, 0x03E0]; // blue, only high bit, green
        for (row, pad) in [(&row0, [1u8, 2]), (&row1, [3, 4])] {
            for pixel in row {
                dib.extend_from_slice(&pixel.to_le_bytes());
            }
            dib.extend_from_slice(&pad);
        }
        assert_eq!(dib.len(), 40 + stride * 2);

        let (image, format) = decode_dib(&dib).expect("decode 16bpp RGB555");
        assert_eq!(image.width, 3);
        assert_eq!(image.height, 2);
        // Top row is stored row 1.
        assert_eq!(&image.pixels[0..4], &[0, 0, 255, 255]);
        assert_eq!(&image.pixels[4..8], &[0, 0, 0, 255]);
        assert_eq!(&image.pixels[8..12], &[0, 255, 0, 255]);
        assert_eq!(&image.pixels[12..16], &[0, 0, 0, 255]);
        assert_eq!(&image.pixels[16..20], &[255, 0, 0, 255]);
        assert_eq!(&image.pixels[20..24], &[0, 255, 0, 255]);
        let clean = encode_dib(&image, &format).expect("encode");
        assert_ne!(clean, dib, "junk side bytes must be dropped on encode");
        assert_eq!(clean.len(), 40 + stride * 2, "no trailing bytes");
        assert_eq!(
            u32::from_le_bytes(clean[20..24].try_into().expect("size_image field")),
            (stride * 2) as u32,
            "canonical biSizeImage is computed from the dimensions"
        );
        assert_eq!(
            &clean[24..40],
            &[0u8; 16],
            "DPI and palette fields are zero"
        );
        for row in 0..2 {
            let start = 40 + row * stride;
            assert_eq!(&clean[start + 6..start + 8], &[0, 0], "zero padding");
            for pixel in 0..3 {
                let raw =
                    u16::from_le_bytes([clean[start + pixel * 2], clean[start + pixel * 2 + 1]]);
                assert_eq!(raw & 0x8000, 0, "unused high bit must be zero");
            }
        }
        let (again, again_format) = decode_dib(&clean).expect("decode clean");
        assert_eq!(again, image);
        assert_eq!(again_format, format);
    }

    #[test]
    fn hand_built_16bpp_bitfields_565_and_top_down_normalises() {
        let width = 2u16;
        let height = 2u16;
        let mut dib = Vec::new();
        dib.extend_from_slice(&40u32.to_le_bytes());
        dib.extend_from_slice(&i32::from(width).to_le_bytes());
        dib.extend_from_slice(&(-i32::from(height)).to_le_bytes());
        dib.extend_from_slice(&1u16.to_le_bytes());
        dib.extend_from_slice(&16u16.to_le_bytes());
        dib.extend_from_slice(&BI_BITFIELDS.to_le_bytes());
        dib.extend_from_slice(&0u32.to_le_bytes());
        dib.extend_from_slice(&0u32.to_le_bytes());
        dib.extend_from_slice(&0u32.to_le_bytes());
        dib.extend_from_slice(&0u32.to_le_bytes());
        dib.extend_from_slice(&0u32.to_le_bytes());
        dib.extend_from_slice(&0xF800u32.to_le_bytes());
        dib.extend_from_slice(&0x07E0u32.to_le_bytes());
        dib.extend_from_slice(&0x001Fu32.to_le_bytes());
        let pixels = [0xF800u16, 0x07E0, 0x001F, 0xFFFF];
        for pixel in pixels {
            dib.extend_from_slice(&pixel.to_le_bytes());
        }
        let (image, format) = decode_dib(&dib).expect("decode 565");
        assert_eq!(
            format.masks,
            Some(BitfieldMasks {
                red: 0xF800,
                green: 0x07E0,
                blue: 0x001F,
                alpha: None
            })
        );
        assert_eq!(&image.pixels[0..4], &[255, 0, 0, 255]);
        assert_eq!(&image.pixels[4..8], &[0, 255, 0, 255]);
        assert_eq!(&image.pixels[8..12], &[0, 0, 255, 255]);
        assert_eq!(&image.pixels[12..16], &[255, 255, 255, 255]);
        let clean = encode_dib(&image, &format).expect("encode");
        assert_ne!(clean, dib, "top-down source normalises to bottom-up");
        assert_eq!(&clean[0..4], &40u32.to_le_bytes());
        assert!(i32::from_le_bytes(clean[8..12].try_into().expect("height")) > 0);
        assert_eq!(
            u32::from_le_bytes(clean[20..24].try_into().expect("size_image")),
            8
        );
        let (again, again_format) = decode_dib(&clean).expect("decode canonical");
        assert_eq!(again, image);
        assert_eq!(again_format, format);
    }

    #[test]
    fn hand_built_24bpp_rgb_drops_padding_and_trailing_bytes() {
        // 1x1, bottom-up, one row padded with 1 nonzero byte plus trailing bytes.
        let mut dib = vec![0u8; 40];
        dib[0..4].copy_from_slice(&40u32.to_le_bytes());
        dib[4..8].copy_from_slice(&1i32.to_le_bytes());
        dib[8..12].copy_from_slice(&1i32.to_le_bytes());
        dib[12..14].copy_from_slice(&1u16.to_le_bytes());
        dib[14..16].copy_from_slice(&24u16.to_le_bytes());
        dib.extend_from_slice(&[30, 20, 10, 99]);
        dib.extend_from_slice(&[0xAA, 0xBB]); // trailing bytes
        let (image, format) = decode_dib(&dib).expect("decode 24bpp");
        assert_eq!(&image.pixels, &[10, 20, 30, 255]);
        let clean = encode_dib(&image, &format).expect("encode");
        assert_eq!(clean.len(), 44, "padding only, no trailing bytes");
        assert_eq!(&clean[20..24], &4u32.to_le_bytes());
        assert_eq!(&clean[40..44], &[30, 20, 10, 0]);
        let (again, again_format) = decode_dib(&clean).expect("decode clean");
        assert_eq!(again, image);
        assert_eq!(again_format, format);
    }

    #[test]
    fn hand_built_32bpp_rgb_keeps_fourth_byte_in_alpha() {
        let width = 2u16;
        let height = 1u16;
        let mut dib = Vec::new();
        dib.extend_from_slice(&40u32.to_le_bytes());
        dib.extend_from_slice(&i32::from(width).to_le_bytes());
        dib.extend_from_slice(&i32::from(height).to_le_bytes());
        dib.extend_from_slice(&1u16.to_le_bytes());
        dib.extend_from_slice(&32u16.to_le_bytes());
        dib.extend_from_slice(&BI_RGB.to_le_bytes());
        dib.extend_from_slice(&0u32.to_le_bytes());
        dib.extend_from_slice(&0u32.to_le_bytes());
        dib.extend_from_slice(&0u32.to_le_bytes());
        dib.extend_from_slice(&0u32.to_le_bytes());
        dib.extend_from_slice(&0u32.to_le_bytes());
        // [B,G,R,A] x2
        dib.extend_from_slice(&[1, 2, 3, 4, 5, 6, 7, 200]);
        let (image, format) = decode_dib(&dib).expect("decode 32bpp");
        assert_eq!(&image.pixels, &[3, 2, 1, 4, 7, 6, 5, 200]);
        let clean = encode_dib(&image, &format).expect("encode");
        assert_eq!(&clean[20..24], &8u32.to_le_bytes());
        assert_eq!(&clean[40..48], &[1, 2, 3, 4, 5, 6, 7, 200]);
        let (again, again_format) = decode_dib(&clean).expect("decode canonical");
        assert_eq!(again, image);
        assert_eq!(again_format, format);
    }

    #[test]
    fn hand_built_v4_header_with_alpha_mask_normalises_to_v3() {
        // V4 header (108 bytes), 16-bpp 4-4-4-4 BI_BITFIELDS.
        let mut dib = vec![0u8; 108];
        dib[0..4].copy_from_slice(&108u32.to_le_bytes());
        dib[4..8].copy_from_slice(&1i32.to_le_bytes());
        dib[8..12].copy_from_slice(&1i32.to_le_bytes());
        dib[12..14].copy_from_slice(&1u16.to_le_bytes());
        dib[14..16].copy_from_slice(&16u16.to_le_bytes());
        dib[16..20].copy_from_slice(&BI_BITFIELDS.to_le_bytes());
        dib[40..44].copy_from_slice(&0x0F00u32.to_le_bytes());
        dib[44..48].copy_from_slice(&0x00F0u32.to_le_bytes());
        dib[48..52].copy_from_slice(&0x000Fu32.to_le_bytes());
        dib[52..56].copy_from_slice(&0xF000u32.to_le_bytes());
        // Arbitrary V4 tail bytes are dropped on rebuild.
        dib[56..60].copy_from_slice(&0x1234_5678u32.to_le_bytes());
        dib.extend_from_slice(&0xFF0Fu16.to_le_bytes()); // R=15, A=15, G=0, B=15
        dib.extend_from_slice(&[0, 0]); // row padding to 4 bytes
        let (image, format) = decode_dib(&dib).expect("decode V4");
        assert_eq!(
            format,
            BitmapFormat {
                bit_depth: 16,
                compression: BI_BITFIELDS,
                masks: Some(BitfieldMasks {
                    red: 0x0F00,
                    green: 0x00F0,
                    blue: 0x000F,
                    alpha: Some(0xF000),
                }),
            }
        );
        assert_eq!(&image.pixels, &[255, 0, 255, 255]);
        let clean = encode_dib(&image, &format).expect("encode");
        assert_eq!(clean.len(), 56 + 4, "V3 header, masks and one padded row");
        assert_eq!(&clean[0..4], &56u32.to_le_bytes());
        assert_eq!(
            u32::from_le_bytes(clean[20..24].try_into().expect("size_image")),
            4
        );
        let (again, again_format) = decode_dib(&clean).expect("decode clean");
        assert_eq!(again, image);
        assert_eq!(again_format, format);
    }

    #[test]
    fn hand_built_palette_bytes_are_dropped() {
        // A (technically unusual) 24-bpp DIB with two palette entries; the
        // entries do not affect pixels and are dropped from the clean output.
        let mut dib = vec![0u8; 40];
        dib[0..4].copy_from_slice(&40u32.to_le_bytes());
        dib[4..8].copy_from_slice(&1i32.to_le_bytes());
        dib[8..12].copy_from_slice(&1i32.to_le_bytes());
        dib[12..14].copy_from_slice(&1u16.to_le_bytes());
        dib[14..16].copy_from_slice(&24u16.to_le_bytes());
        dib[32..36].copy_from_slice(&2u32.to_le_bytes());
        dib.extend_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8]);
        dib.extend_from_slice(&[10, 20, 30, 0]);
        let (image, format) = decode_dib(&dib).expect("decode with palette");
        assert_eq!(&image.pixels, &[30, 20, 10, 255]);
        let clean = encode_dib(&image, &format).expect("encode");
        assert_eq!(clean.len(), 44, "palette dropped");
        assert_eq!(&clean[32..40], &[0u8; 8], "clr fields zero");
        assert_eq!(&clean[40..44], &[10, 20, 30, 0]);
        let (again, again_format) = decode_dib(&clean).expect("decode clean");
        assert_eq!(again, image);
        assert_eq!(again_format, format);
    }

    #[test]
    fn malformed_and_truncated_dibs_return_errors() {
        let valid = {
            let image = rgba(1, 1, vec![1, 2, 3, 255]);
            encode_dib(&image, &BitmapFormat::default_new()).expect("encode")
        };
        // Every truncation of a valid DIB fails cleanly.
        for len in 0..valid.len() {
            assert!(
                decode_dib(&valid[..len]).is_err(),
                "truncated DIB of length {len} should fail"
            );
        }
        let mut bad_header = valid.clone();
        bad_header[0..4].copy_from_slice(&41u32.to_le_bytes());
        assert!(decode_dib(&bad_header).is_err());

        let mut zero_width = valid.clone();
        zero_width[4..8].copy_from_slice(&0i32.to_le_bytes());
        assert!(decode_dib(&zero_width).is_err());

        let mut too_wide = valid.clone();
        too_wide[4..8].copy_from_slice(&8193i32.to_le_bytes());
        assert!(decode_dib(&too_wide).is_err());

        let mut too_tall = valid.clone();
        too_tall[8..12].copy_from_slice(&(-8193i32).to_le_bytes());
        assert!(decode_dib(&too_tall).is_err());

        let mut bad_depth = valid.clone();
        bad_depth[14..16].copy_from_slice(&8u16.to_le_bytes());
        assert!(decode_dib(&bad_depth).is_err());

        let mut bad_compression = valid.clone();
        bad_compression[16..20].copy_from_slice(&1u32.to_le_bytes());
        assert!(decode_dib(&bad_compression).is_err());

        let mut short_bitfields = valid.clone();
        short_bitfields[16..20].copy_from_slice(&BI_BITFIELDS.to_le_bytes());
        short_bitfields.truncate(50);
        assert!(decode_dib(&short_bitfields).is_err());

        let mut huge_palette = valid.clone();
        huge_palette[32..36].copy_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
        assert!(decode_dib(&huge_palette).is_err());

        let mut zero_height = valid.clone();
        zero_height[8..12].copy_from_slice(&0i32.to_le_bytes());
        assert!(decode_dib(&zero_height).is_err());

        let mut short_header = valid.clone();
        short_header.truncate(20);
        assert!(decode_dib(&short_header).is_err());

        let mut overlapping_masks = Vec::new();
        overlapping_masks.extend_from_slice(&40u32.to_le_bytes());
        overlapping_masks.extend_from_slice(&1i32.to_le_bytes());
        overlapping_masks.extend_from_slice(&1i32.to_le_bytes());
        overlapping_masks.extend_from_slice(&1u16.to_le_bytes());
        overlapping_masks.extend_from_slice(&16u16.to_le_bytes());
        overlapping_masks.extend_from_slice(&BI_BITFIELDS.to_le_bytes());
        overlapping_masks.extend_from_slice(&[0u8; 20]);
        overlapping_masks.extend_from_slice(&0xF800u32.to_le_bytes());
        overlapping_masks.extend_from_slice(&0x7C00u32.to_le_bytes());
        overlapping_masks.extend_from_slice(&0x001Fu32.to_le_bytes());
        overlapping_masks.extend_from_slice(&[0, 0]);
        assert!(decode_dib(&overlapping_masks).is_err());

        let mut wide_mask = overlapping_masks.clone();
        wide_mask[44..48].copy_from_slice(&0x1FFF_0000u32.to_le_bytes());
        wide_mask[48..52].copy_from_slice(&0x0000_001Fu32.to_le_bytes());
        assert!(decode_dib(&wide_mask).is_err());
    }

    #[test]
    fn malformed_format_is_rejected_by_encoder() {
        let image = rgba(1, 1, vec![1, 2, 3, 255]);
        let mut format = BitmapFormat::default_new();
        format.bit_depth = 8;
        assert!(encode_dib(&image, &format).is_err());
        let mut format = BitmapFormat::default_new();
        format.compression = 7;
        assert!(encode_dib(&image, &format).is_err());
        let mut format = BitmapFormat::default_new();
        format.masks = Some(BitfieldMasks {
            red: 0xF800,
            green: 0x07E0,
            blue: 0x001F,
            alpha: None,
        });
        assert!(encode_dib(&image, &format).is_err());
    }

    #[test]
    fn bitmap_format_serde_round_trips() {
        let mut format = BitmapFormat::default_new();
        format.bit_depth = 16;
        format.compression = BI_BITFIELDS;
        format.masks = Some(BitfieldMasks {
            red: 0xF800,
            green: 0x07E0,
            blue: 0x001F,
            alpha: Some(0x8000),
        });
        let text = toml::to_string(&format).expect("serialize format");
        let parsed: BitmapFormat = toml::from_str(&text).expect("deserialize format");
        assert_eq!(parsed, format);
    }

    fn egf_files() -> Option<Vec<std::path::PathBuf>> {
        let Some(client) = eostudio_testdata::client() else {
            eprintln!("skipping: client test data is missing");
            return None;
        };
        let dir = client.join("gfx");
        if !dir.exists() {
            eprintln!("skipping: client gfx folder is missing");
            return None;
        }
        let mut files: Vec<_> = std::fs::read_dir(&dir)
            .expect("read gfx dir")
            .map(|entry| entry.expect("dir entry").path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "egf"))
            .collect();
        files.sort();
        assert_eq!(files.len(), 25);
        Some(files)
    }

    fn round_trip_bitmap(file: &std::path::Path, bytes: &[u8], resource: &crate::BitmapResource) {
        let dib = resource
            .data(bytes)
            .unwrap_or_else(|error| panic!("{} id {}: {error}", file.display(), resource.id));
        let (image, format) = decode_dib(dib).unwrap_or_else(|error| {
            panic!(
                "decode {} id {} ({}x{} {}bpp c{}): {error}",
                file.display(),
                resource.id,
                resource.width,
                resource.height,
                resource.bit_depth,
                resource.compression
            )
        });
        let rebuilt = encode_dib(&image, &format).unwrap_or_else(|error| {
            panic!("encode {} id {}: {error}", file.display(), resource.id)
        });
        let (again, again_format) = decode_dib(&rebuilt).unwrap_or_else(|error| {
            panic!(
                "decode rebuilt {} id {}: {error}",
                file.display(),
                resource.id
            )
        });
        assert_eq!(
            again,
            image,
            "DIB round trip pixels differ for {} id {}",
            file.display(),
            resource.id
        );
        assert_eq!(
            again_format,
            format,
            "DIB round trip format differs for {} id {}",
            file.display(),
            resource.id
        );

        let png = crate::png::encode_png(&image).unwrap_or_else(|error| {
            panic!(
                "encode PNG for {} id {}: {error}",
                file.display(),
                resource.id
            )
        });
        let png_image = crate::png::decode_png(&png).unwrap_or_else(|error| {
            panic!(
                "decode PNG for {} id {}: {error}",
                file.display(),
                resource.id
            )
        });
        assert_eq!(
            png_image,
            image,
            "PNG round trip differs for {} id {}",
            file.display(),
            resource.id
        );
        let from_png = encode_dib(&png_image, &format).unwrap_or_else(|error| {
            panic!(
                "encode from PNG for {} id {}: {error}",
                file.display(),
                resource.id
            )
        });
        let (from_png_image, from_png_format) = decode_dib(&from_png).unwrap_or_else(|error| {
            panic!(
                "decode PNG->DIB for {} id {}: {error}",
                file.display(),
                resource.id
            )
        });
        assert_eq!(
            from_png_image,
            image,
            "PNG->DIB round trip pixels differ for {} id {}",
            file.display(),
            resource.id
        );
        assert_eq!(
            from_png_format,
            format,
            "PNG->DIB round trip format differs for {} id {}",
            file.display(),
            resource.id
        );
    }

    #[test]
    fn sampled_egf_bitmaps_round_trip_through_dib_and_png() {
        let Some(files) = egf_files() else {
            return;
        };
        let mut done = 0usize;
        for file in files {
            let bytes = std::fs::read(&file).expect("read egf");
            let info = crate::inspect(&bytes)
                .unwrap_or_else(|error| panic!("{}: {error}", file.display()));
            let count = info.bitmaps.len();
            let sample_count = count.min(12);
            for sample in 0..sample_count {
                let index = if sample_count <= 1 {
                    0
                } else {
                    sample * (count - 1) / (sample_count - 1)
                };
                round_trip_bitmap(&file, &bytes, &info.bitmaps[index]);
                done += 1;
            }
        }
        assert!(done > 0);
    }

    #[test]
    #[ignore = "decodes and PNGs all 15,580 bitmaps; run in release with -- --ignored"]
    fn every_egf_bitmap_round_trips_through_dib_and_png() {
        let Some(files) = egf_files() else {
            return;
        };
        let mut total = 0usize;
        let mut counts = std::collections::BTreeMap::<(u16, u32), usize>::new();
        for file in files {
            let bytes = std::fs::read(&file).expect("read egf");
            let info = crate::inspect(&bytes)
                .unwrap_or_else(|error| panic!("{}: {error}", file.display()));
            for resource in &info.bitmaps {
                *counts
                    .entry((resource.bit_depth, resource.compression))
                    .or_default() += 1;
                round_trip_bitmap(&file, &bytes, resource);
                total += 1;
            }
        }
        assert_eq!(total, 15_580);
        eprintln!("bitmap counts:");
        for ((bpp, compression), count) in &counts {
            eprintln!("  bpp={bpp} compression={compression}: {count}");
        }
    }

    #[test]
    fn hand_built_24bpp_and_32bpp_bitfields_round_trip() {
        // 24-bpp BI_BITFIELDS, 1x1, masks covering B, G, R in little-endian order.
        let mut dib24 = Vec::new();
        dib24.extend_from_slice(&40u32.to_le_bytes());
        dib24.extend_from_slice(&1i32.to_le_bytes());
        dib24.extend_from_slice(&1i32.to_le_bytes());
        dib24.extend_from_slice(&1u16.to_le_bytes());
        dib24.extend_from_slice(&24u16.to_le_bytes());
        dib24.extend_from_slice(&BI_BITFIELDS.to_le_bytes());
        dib24.extend_from_slice(&0u32.to_le_bytes());
        dib24.extend_from_slice(&0u32.to_le_bytes());
        dib24.extend_from_slice(&0u32.to_le_bytes());
        dib24.extend_from_slice(&0u32.to_le_bytes());
        dib24.extend_from_slice(&0u32.to_le_bytes());
        dib24.extend_from_slice(&0x00FF_0000u32.to_le_bytes());
        dib24.extend_from_slice(&0x0000_FF00u32.to_le_bytes());
        dib24.extend_from_slice(&0x0000_00FFu32.to_le_bytes());
        dib24.extend_from_slice(&[30, 20, 10]); // B, G, R
        dib24.push(0); // row padding
        let (image24, format24) = decode_dib(&dib24).expect("decode 24bpp bitfields");
        assert_eq!(&image24.pixels, &[10, 20, 30, 255]);
        let clean24 = encode_dib(&image24, &format24).expect("encode");
        assert_eq!(clean24.len(), dib24.len());
        assert_eq!(&clean24[0..20], &dib24[0..20]);
        assert_eq!(&clean24[20..24], &4u32.to_le_bytes());
        assert_eq!(&clean24[24..], &dib24[24..]);

        // 32-bpp BI_BITFIELDS with no alpha mask: the unused fourth byte is
        // dropped (written as zero), while the image alpha stays opaque.
        let mut dib32 = Vec::new();
        dib32.extend_from_slice(&40u32.to_le_bytes());
        dib32.extend_from_slice(&1i32.to_le_bytes());
        dib32.extend_from_slice(&1i32.to_le_bytes());
        dib32.extend_from_slice(&1u16.to_le_bytes());
        dib32.extend_from_slice(&32u16.to_le_bytes());
        dib32.extend_from_slice(&BI_BITFIELDS.to_le_bytes());
        dib32.extend_from_slice(&0u32.to_le_bytes());
        dib32.extend_from_slice(&0u32.to_le_bytes());
        dib32.extend_from_slice(&0u32.to_le_bytes());
        dib32.extend_from_slice(&0u32.to_le_bytes());
        dib32.extend_from_slice(&0u32.to_le_bytes());
        dib32.extend_from_slice(&0x00FF_0000u32.to_le_bytes());
        dib32.extend_from_slice(&0x0000_FF00u32.to_le_bytes());
        dib32.extend_from_slice(&0x0000_00FFu32.to_le_bytes());
        dib32.extend_from_slice(&[30, 20, 10, 0x7F]); // B, G, R, unused
        let (image32, format32) = decode_dib(&dib32).expect("decode 32bpp bitfields");
        assert_eq!(&image32.pixels, &[10, 20, 30, 255]);
        let clean32 = encode_dib(&image32, &format32).expect("encode");
        assert_eq!(&clean32[52..56], &[30, 20, 10, 0]);
        let (again32, again32_format) = decode_dib(&clean32).expect("decode clean");
        assert_eq!(again32, image32);
        assert_eq!(again32_format, format32);
    }

    #[test]
    fn hand_built_v5_header_normalises_to_core_header() {
        let mut dib = vec![0u8; 124];
        dib[0..4].copy_from_slice(&124u32.to_le_bytes());
        dib[4..8].copy_from_slice(&2i32.to_le_bytes());
        dib[8..12].copy_from_slice(&1i32.to_le_bytes());
        dib[12..14].copy_from_slice(&1u16.to_le_bytes());
        dib[14..16].copy_from_slice(&24u16.to_le_bytes());
        dib[16..20].copy_from_slice(&BI_RGB.to_le_bytes());
        dib[100..104].copy_from_slice(&0xCAFE_BABEu32.to_le_bytes());
        dib.extend_from_slice(&[30, 20, 10, 60, 50, 40]);
        dib.extend_from_slice(&[0, 0]); // 2 pixels * 3 bytes = 6, padded to 8
        let (image, format) = decode_dib(&dib).expect("decode V5");
        assert_eq!(
            format,
            BitmapFormat {
                bit_depth: 24,
                compression: BI_RGB,
                masks: None,
            }
        );
        assert_eq!(&image.pixels, &[10, 20, 30, 255, 40, 50, 60, 255]);
        let clean = encode_dib(&image, &format).expect("encode");
        assert_eq!(clean.len(), 40 + 8);
        assert_eq!(&clean[0..4], &40u32.to_le_bytes());
        let (again, again_format) = decode_dib(&clean).expect("decode clean");
        assert_eq!(again, image);
        assert_eq!(again_format, format);
    }
}
