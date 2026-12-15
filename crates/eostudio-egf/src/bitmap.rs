//! Bitmap (DIB) decoding and encoding.
//!
//! An `RT_BITMAP` resource in an EGF contains a packed DIB: a
//! `BITMAPINFOHEADER` (or a V2/V3/V4/V5 header), optional BI_BITFIELDS masks,
//! an optional colour table, and pixel rows padded to four bytes. There is no
//! `BITMAPFILEHEADER`. Reference: Windows `wingdi.h` / `BITMAPINFOHEADER` and
//! the 0.0.28 EGF survey (`docs/milestones/M0-survey.md`).
//!
//! Decoding produces an RGBA8 image and a [`BitmapFormat`] that records every
//! byte-level detail needed to rebuild the original DIB exactly: header fields,
//! masks, row order, colour table, row padding bytes, trailing bytes and any
//! bits outside the colour channels.

use serde::{Deserialize, Serialize};

/// Maximum supported width or height, in pixels.
pub const MAX_DIMENSION: u32 = 8192;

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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct BitfieldMasks {
    pub red: u32,
    pub green: u32,
    pub blue: u32,
    /// Present for headers that carry an alpha mask (V3 and later); zero masks
    /// are treated as absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alpha: Option<u32>,
}

/// All byte-level format details needed to rebuild a DIB exactly.
///
/// The image dimensions live in [`Rgba8Image`]; everything else lives here.
/// Binary side data (`header_extra`, `palette`, `row_padding`, `trailing_bytes`
/// and `unused_bits`) is empty when it is all zero / absent. In real EGFs
/// `row_padding` is the only field that is frequently non-empty and can be
/// hundreds of bytes; M2.4 should keep such bitmaps in the `_meta.toml`
/// sidecar rather than in a small inline TOML table.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BitmapFormat {
    /// `biSize`: 40 (`BITMAPINFOHEADER`), 52/56 (V2/V3), or 108/124 (V4/V5).
    pub header_size: u32,
    /// `biPlanes`.
    pub planes: u16,
    /// `biBitCount`: 16, 24 or 32.
    pub bit_depth: u16,
    /// `biCompression`: `BI_RGB` (0) or `BI_BITFIELDS` (3).
    pub compression: u32,
    /// `biSizeImage`, preserved verbatim (the test data contains inconsistent values).
    pub size_image: u32,
    /// `biXPelsPerMeter`.
    pub x_pels_per_meter: i32,
    /// `biYPelsPerMeter`.
    pub y_pels_per_meter: i32,
    /// `biClrUsed`.
    pub clr_used: u32,
    /// `biClrImportant`.
    pub clr_important: u32,
    /// True when `biHeight` was negative (top-down stored rows).
    pub top_down: bool,
    /// Explicit channel masks for `BI_BITFIELDS`; `None` for `BI_RGB`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub masks: Option<BitfieldMasks>,
    /// Bytes after the 40-byte `BITMAPINFOHEADER` up to `header_size`. For V3+
    /// this includes the mask fields (which are also exposed in `masks`).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub header_extra: Vec<u8>,
    /// Colour table bytes (`biClrUsed * 4` bytes), including any entries for
    /// true-colour DIBs.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub palette: Vec<u8>,
    /// Row padding bytes for every stored row, in file (row) order. Empty means
    /// every padding byte is zero.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub row_padding: Vec<u8>,
    /// Bytes after the pixel rows, preserved to make resource sizes identical.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub trailing_bytes: Vec<u8>,
    /// Bit-packed pixel bits not covered by the colour/alpha masks, in stored
    /// row order. Empty means all such bits are zero. For the 0.0.28 EGFs this
    /// holds the unused high bit of some 16-bpp `BI_RGB` pixels.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub unused_bits: Vec<u8>,
}

impl BitmapFormat {
    /// Format for a new bitmap (added or replaced from a PNG): 24-bpp
    /// `BI_RGB`, bottom-up, 40-byte `BITMAPINFOHEADER`. The alpha channel of
    /// the image is discarded; black (0, 0, 0) is left as it is for the
    /// client's colour key.
    pub fn default_new() -> Self {
        Self {
            header_size: 40,
            planes: 1,
            bit_depth: 24,
            compression: BI_RGB,
            size_image: 0,
            x_pels_per_meter: 0,
            y_pels_per_meter: 0,
            clr_used: 0,
            clr_important: 0,
            top_down: false,
            masks: None,
            header_extra: Vec::new(),
            palette: Vec::new(),
            row_padding: Vec::new(),
            trailing_bytes: Vec::new(),
            unused_bits: Vec::new(),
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
    residual_mask: u32,
    residual_width: u8,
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

    let covered = red_mask | green_mask | blue_mask | alpha_mask.unwrap_or(0);
    let residual_mask = pixel_mask & !covered;
    Ok(EffectiveMasks {
        red,
        green,
        blue,
        alpha,
        residual_mask,
        residual_width: residual_mask.count_ones() as u8,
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

fn compress_bits(raw: u32, mask: u32) -> u32 {
    let mut out = 0u32;
    let mut remaining = mask;
    let mut out_bit = 0u8;
    while remaining != 0 {
        let bit = remaining.trailing_zeros();
        if raw & (1u32 << bit) != 0 {
            out |= 1u32 << out_bit;
        }
        remaining &= remaining - 1;
        out_bit += 1;
    }
    out
}

fn expand_bits(compressed: u32, mask: u32) -> u32 {
    let mut out = 0u32;
    let mut remaining = mask;
    let mut in_bit = 0u8;
    while remaining != 0 {
        let bit = remaining.trailing_zeros();
        if compressed & (1u32 << in_bit) != 0 {
            out |= 1u32 << bit;
        }
        remaining &= remaining - 1;
        in_bit += 1;
    }
    out
}

struct BitPacker {
    out: Vec<u8>,
    acc: u64,
    bits: u32,
}

impl BitPacker {
    fn new(byte_capacity: usize) -> Self {
        Self {
            out: Vec::with_capacity(byte_capacity),
            acc: 0,
            bits: 0,
        }
    }

    fn push(&mut self, value: u32, width: u8) {
        if width == 0 {
            return;
        }
        let mask = if width >= 32 {
            u32::MAX
        } else {
            (1u32 << width) - 1
        };
        let value = u64::from(value & mask);
        self.acc |= value << self.bits;
        self.bits += u32::from(width);
        while self.bits >= 8 {
            self.out.push((self.acc & 0xFF) as u8);
            self.acc >>= 8;
            self.bits -= 8;
        }
    }

    fn finish(mut self) -> Vec<u8> {
        if self.bits > 0 {
            self.out.push((self.acc & 0xFF) as u8);
        }
        self.out
    }
}

struct BitReader<'a> {
    data: &'a [u8],
    bit_pos: usize,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, bit_pos: 0 }
    }

    fn next(&mut self, width: u8) -> Result<u32, BitmapError> {
        if width == 0 {
            return Ok(0);
        }
        let width_usize = usize::from(width);
        let end = self
            .bit_pos
            .checked_add(width_usize)
            .ok_or_else(|| invalid(self.data.len(), "residual bit position overflows"))?;
        let total_bits = self
            .data
            .len()
            .checked_mul(8)
            .ok_or_else(|| invalid(self.data.len(), "residual bitstream size overflows"))?;
        if end > total_bits {
            return Err(invalid(
                self.data.len(),
                "residual bitstream is too short for the image",
            ));
        }
        let mut value = 0u32;
        for i in 0..width_usize {
            let bit_index = self.bit_pos + i;
            let byte = self.data[bit_index / 8];
            let bit = (byte >> (bit_index % 8)) & 1;
            value |= u32::from(bit) << i;
        }
        self.bit_pos = end;
        Ok(value)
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

fn write_u32_at(bytes: &mut [u8], offset: usize, value: u32) -> Result<(), BitmapError> {
    let end = offset
        .checked_add(4)
        .ok_or_else(|| invalid(offset, "header field offset overflows"))?;
    let slot = bytes
        .get_mut(offset..end)
        .ok_or_else(|| invalid(offset, "header is too short for a mask field"))?;
    slot.copy_from_slice(&value.to_le_bytes());
    Ok(())
}

/// Decodes a packed DIB (an `RT_BITMAP` resource) into RGBA8 and a
/// [`BitmapFormat`] that can rebuild the exact input bytes.
pub fn decode_dib(data: &[u8]) -> Result<(Rgba8Image, BitmapFormat), BitmapError> {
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
    let size_image = read_u32(data, 20, "BITMAPINFOHEADER biSizeImage")?;
    let x_pels_per_meter = read_i32(data, 24, "BITMAPINFOHEADER biXPelsPerMeter")?;
    let y_pels_per_meter = read_i32(data, 28, "BITMAPINFOHEADER biYPelsPerMeter")?;
    let clr_used = read_u32(data, 32, "BITMAPINFOHEADER biClrUsed")?;
    let clr_important = read_u32(data, 36, "BITMAPINFOHEADER biClrImportant")?;

    let header_extra = if header_size_usize > 40 {
        read_slice(data, 40, header_size_usize - 40, "DIB extended header")?.to_vec()
    } else {
        Vec::new()
    };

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
    let palette = read_slice(data, masks_end, palette_len, "bitmap colour table")?.to_vec();
    let pixel_offset = masks_end
        .checked_add(palette_len)
        .ok_or_else(|| invalid(masks_end, "pixel data offset overflows"))?;

    let width_usize = width as usize;
    let height_usize = height as usize;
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
    let pixel_end = pixel_offset
        .checked_add(pixel_len)
        .ok_or_else(|| invalid(pixel_offset, "pixel data end overflows"))?;
    let trailing_bytes = read_slice(
        data,
        pixel_end,
        data.len().saturating_sub(pixel_end),
        "bitmap trailing bytes",
    )?
    .to_vec();

    let effective = resolve_masks(bit_depth, compression, masks, pixel_offset)?;
    let bytes_per_pixel = usize::from(bit_depth / 8);
    let pad_len = stride - row_bytes;
    let padding_capacity = pad_len
        .checked_mul(height_usize)
        .ok_or_else(|| invalid(4, "bitmap padding size overflows"))?;
    let mut row_padding = Vec::with_capacity(if pad_len > 0 { padding_capacity } else { 0 });
    let mut padding_nonzero = false;

    let rgba_len = width_usize
        .checked_mul(height_usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| invalid(0, "RGBA image size overflows"))?;
    let mut pixels = vec![0u8; rgba_len];

    let total_pixels = width_usize
        .checked_mul(height_usize)
        .ok_or_else(|| invalid(0, "pixel count overflows"))?;
    let residual_bytes = if effective.residual_mask != 0 {
        total_pixels
            .checked_mul(usize::from(effective.residual_width))
            .ok_or_else(|| invalid(0, "residual bitstream size overflows"))?
            .checked_add(7)
            .ok_or_else(|| invalid(0, "residual bitstream size overflows"))?
            / 8
    } else {
        0
    };
    let mut residual_packer = if effective.residual_mask != 0 {
        Some(BitPacker::new(residual_bytes))
    } else {
        None
    };

    for stored_row in 0..height_usize {
        let row_start = stored_row * stride;
        let row = &pixel_data[row_start..row_start + stride];
        let row_pixels = &row[..row_bytes];
        let padding = &row[row_bytes..];
        if !padding.is_empty() {
            if padding.iter().any(|&byte| byte != 0) {
                padding_nonzero = true;
            }
            row_padding.extend_from_slice(padding);
        }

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
            if let Some(packer) = residual_packer.as_mut() {
                let compressed =
                    compress_bits(raw & effective.residual_mask, effective.residual_mask);
                packer.push(compressed, effective.residual_width);
            }
        }
    }

    if !padding_nonzero {
        row_padding.clear();
    }
    let unused_bits = match residual_packer {
        Some(packer) => {
            let bytes = packer.finish();
            if bytes.iter().any(|&byte| byte != 0) {
                bytes
            } else {
                Vec::new()
            }
        }
        None => Vec::new(),
    };

    let image = Rgba8Image {
        width,
        height,
        pixels,
    };
    let format = BitmapFormat {
        header_size,
        planes,
        bit_depth,
        compression,
        size_image,
        x_pels_per_meter,
        y_pels_per_meter,
        clr_used,
        clr_important,
        top_down,
        masks,
        header_extra,
        palette,
        row_padding,
        trailing_bytes,
        unused_bits,
    };
    Ok((image, format))
}

/// Encodes RGBA8 pixels and a [`BitmapFormat`] back into DIB bytes.
pub fn encode_dib(image: &Rgba8Image, format: &BitmapFormat) -> Result<Vec<u8>, BitmapError> {
    let (width, height) = image.validate()?;
    let width_u32 = image.width;
    let height_u32 = image.height;

    if !matches!(format.header_size, 40 | 52 | 56 | 108 | 124) {
        return Err(invalid(
            0,
            format!("unsupported DIB header size {}", format.header_size),
        ));
    }
    let header_size_usize = usize::try_from(format.header_size)
        .map_err(|_| invalid(0, "DIB header size does not fit in usize"))?;
    if header_size_usize > 40 {
        if format.header_extra.len() != header_size_usize - 40 {
            return Err(invalid(
                0,
                format!(
                    "header_extra has {} bytes, expected {} for header size {}",
                    format.header_extra.len(),
                    header_size_usize - 40,
                    format.header_size
                ),
            ));
        }
    } else if !format.header_extra.is_empty() {
        return Err(invalid(
            0,
            "header_extra must be empty for a 40-byte header",
        ));
    }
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
    if let Some(masks) = format.masks {
        if format.header_size == 40 && masks.alpha.is_some() {
            return Err(invalid(0, "a 40-byte header cannot carry an alpha mask"));
        }
        if format.header_size == 52 && masks.alpha.is_some() {
            return Err(invalid(0, "a 52-byte V2 header cannot carry an alpha mask"));
        }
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
    let expected_padding = pad_len
        .checked_mul(height)
        .ok_or_else(|| invalid(0, "bitmap padding size overflows"))?;
    if !format.row_padding.is_empty()
        && (pad_len == 0 || format.row_padding.len() != expected_padding)
    {
        return Err(invalid(
            0,
            format!(
                "row_padding has {} bytes, expected {expected_padding}",
                format.row_padding.len()
            ),
        ));
    }

    let expected_palette = usize::try_from(format.clr_used)
        .map_err(|_| invalid(0, "colour table entry count does not fit in usize"))?
        .checked_mul(4)
        .ok_or_else(|| invalid(0, "colour table size overflows"))?;
    if format.palette.len() != expected_palette {
        return Err(invalid(
            0,
            format!(
                "palette has {} bytes, expected {expected_palette} for clr_used {}",
                format.palette.len(),
                format.clr_used
            ),
        ));
    }

    let total_pixels = width
        .checked_mul(height)
        .ok_or_else(|| invalid(0, "pixel count overflows"))?;
    if effective.residual_mask == 0 {
        if !format.unused_bits.is_empty() {
            return Err(invalid(
                0,
                "unused_bits must be empty when all pixel bits are covered by masks",
            ));
        }
    } else if !format.unused_bits.is_empty() {
        let expected_bits = total_pixels
            .checked_mul(usize::from(effective.residual_width))
            .ok_or_else(|| invalid(0, "residual bitstream size overflows"))?;
        let expected_bytes = expected_bits
            .checked_add(7)
            .ok_or_else(|| invalid(0, "residual bitstream size overflows"))?
            / 8;
        if format.unused_bits.len() != expected_bytes {
            return Err(invalid(
                0,
                format!(
                    "unused_bits has {} bytes, expected {expected_bytes}",
                    format.unused_bits.len()
                ),
            ));
        }
    }
    let mut residual_reader = if effective.residual_mask != 0 && !format.unused_bits.is_empty() {
        Some(BitReader::new(&format.unused_bits))
    } else {
        None
    };

    let mask_bytes_after_header = if format.header_size == 40 && format.compression == BI_BITFIELDS
    {
        12usize
    } else {
        0
    };
    let total_len = header_size_usize
        .checked_add(mask_bytes_after_header)
        .and_then(|n| n.checked_add(format.palette.len()))
        .and_then(|n| n.checked_add(pixel_len))
        .and_then(|n| n.checked_add(format.trailing_bytes.len()))
        .ok_or_else(|| invalid(0, "DIB output size overflows"))?;
    let mut out = Vec::with_capacity(total_len);

    out.extend_from_slice(&format.header_size.to_le_bytes());
    let width_i32 =
        i32::try_from(width_u32).map_err(|_| invalid(0, "bitmap width does not fit in i32"))?;
    let height_i32 =
        i32::try_from(height_u32).map_err(|_| invalid(0, "bitmap height does not fit in i32"))?;
    let stored_height = if format.top_down {
        -height_i32
    } else {
        height_i32
    };
    out.extend_from_slice(&width_i32.to_le_bytes());
    out.extend_from_slice(&stored_height.to_le_bytes());
    out.extend_from_slice(&format.planes.to_le_bytes());
    out.extend_from_slice(&format.bit_depth.to_le_bytes());
    out.extend_from_slice(&format.compression.to_le_bytes());
    out.extend_from_slice(&format.size_image.to_le_bytes());
    out.extend_from_slice(&format.x_pels_per_meter.to_le_bytes());
    out.extend_from_slice(&format.y_pels_per_meter.to_le_bytes());
    out.extend_from_slice(&format.clr_used.to_le_bytes());
    out.extend_from_slice(&format.clr_important.to_le_bytes());

    if header_size_usize > 40 {
        let mut header_tail = format.header_extra.clone();
        if format.compression == BI_BITFIELDS {
            let masks = format
                .masks
                .ok_or_else(|| invalid(0, "BI_BITFIELDS bitmap has no channel masks"))?;
            write_u32_at(&mut header_tail, 0, masks.red)?;
            write_u32_at(&mut header_tail, 4, masks.green)?;
            write_u32_at(&mut header_tail, 8, masks.blue)?;
            if header_size_usize >= 56 {
                write_u32_at(&mut header_tail, 12, masks.alpha.unwrap_or(0))?;
            }
        }
        out.extend_from_slice(&header_tail);
    } else if format.compression == BI_BITFIELDS {
        let masks = format
            .masks
            .ok_or_else(|| invalid(0, "BI_BITFIELDS bitmap has no channel masks"))?;
        out.extend_from_slice(&masks.red.to_le_bytes());
        out.extend_from_slice(&masks.green.to_le_bytes());
        out.extend_from_slice(&masks.blue.to_le_bytes());
    }
    out.extend_from_slice(&format.palette);

    for stored_row in 0..height {
        let image_y = if format.top_down {
            stored_row
        } else {
            height - 1 - stored_row
        };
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
            if effective.residual_mask != 0 {
                let compressed = match residual_reader.as_mut() {
                    Some(reader) => reader.next(effective.residual_width)?,
                    None => 0,
                };
                raw |= expand_bits(compressed, effective.residual_mask);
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
            if format.row_padding.is_empty() {
                out.resize(out.len() + pad_len, 0);
            } else {
                let start = stored_row * pad_len;
                let padding = format
                    .row_padding
                    .get(start..start + pad_len)
                    .ok_or_else(|| invalid(start, "row_padding is too short"))?;
                out.extend_from_slice(padding);
            }
        }
    }
    out.extend_from_slice(&format.trailing_bytes);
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
        assert_eq!(format.header_size, 40);
        assert_eq!(format.bit_depth, 24);
        assert_eq!(format.compression, BI_RGB);
        assert!(!format.top_down);
        assert_eq!(format.planes, 1);
        assert_eq!(BitmapFormat::default(), format);

        let image = rgba(2, 1, vec![1, 2, 3, 4, 5, 6, 7, 8]);
        let dib = encode_dib(&image, &format).expect("encode default DIB");
        let (decoded, decoded_format) = decode_dib(&dib).expect("decode default DIB");
        assert_eq!(decoded, rgba(2, 1, vec![1, 2, 3, 255, 5, 6, 7, 255]));
        assert_eq!(decoded_format, format);
    }

    #[test]
    fn hand_built_16bpp_rgb555_round_trips_with_padding_and_high_bit() {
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
        dib.extend_from_slice(&123u32.to_le_bytes()); // odd biSizeImage is preserved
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
        assert_eq!(format.row_padding, vec![1, 2, 3, 4]);
        assert!(!format.unused_bits.is_empty());
        assert_eq!(format.size_image, 123);
        assert_eq!(format.x_pels_per_meter, 2835);
        assert_eq!(format.y_pels_per_meter, 5906);
        assert_eq!(encode_dib(&image, &format).expect("encode"), dib);
    }

    #[test]
    fn hand_built_16bpp_bitfields_565_and_top_down() {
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
        assert!(format.top_down);
        assert_eq!(
            format.masks,
            Some(BitfieldMasks {
                red: 0xF800,
                green: 0x07E0,
                blue: 0x001F,
                alpha: None
            })
        );
        assert!(format.unused_bits.is_empty());
        assert_eq!(&image.pixels[0..4], &[255, 0, 0, 255]);
        assert_eq!(&image.pixels[4..8], &[0, 255, 0, 255]);
        assert_eq!(&image.pixels[8..12], &[0, 0, 255, 255]);
        assert_eq!(&image.pixels[12..16], &[255, 255, 255, 255]);
        assert_eq!(encode_dib(&image, &format).expect("encode"), dib);
    }

    #[test]
    fn hand_built_24bpp_rgb_round_trips() {
        // 1x1, bottom-up, one row padded with 1 nonzero byte.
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
        assert_eq!(format.row_padding, vec![99]);
        assert_eq!(format.trailing_bytes, vec![0xAA, 0xBB]);
        assert_eq!(encode_dib(&image, &format).expect("encode"), dib);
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
        assert!(format.unused_bits.is_empty());
        assert_eq!(encode_dib(&image, &format).expect("encode"), dib);
    }

    #[test]
    fn hand_built_v4_header_with_alpha_mask_round_trips() {
        // V4 header (108 bytes), 16-bpp 4-4-4-4 BI_BITFIELDS, top-down.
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
        // Some arbitrary V4 tail field bytes must survive verbatim.
        dib[56..60].copy_from_slice(&0x1234_5678u32.to_le_bytes());
        dib.extend_from_slice(&0xFF0Fu16.to_le_bytes()); // R=15, A=15, G=0, B=15
        dib.extend_from_slice(&[0, 0]); // row padding to 4 bytes
        let (image, format) = decode_dib(&dib).expect("decode V4");
        assert_eq!(format.header_size, 108);
        assert_eq!(format.header_extra.len(), 68);
        assert_eq!(&image.pixels, &[255, 0, 255, 255]);
        assert_eq!(encode_dib(&image, &format).expect("encode"), dib);
    }

    #[test]
    fn hand_built_palette_bytes_are_preserved() {
        // A (technically unusual) 24-bpp DIB with two palette entries.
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
        assert_eq!(format.palette.len(), 8);
        assert_eq!(encode_dib(&image, &format).expect("encode"), dib);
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
        format.header_extra = vec![0; 4];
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
        format.top_down = true;
        format.size_image = 42;
        format.x_pels_per_meter = -7;
        format.y_pels_per_meter = 9;
        format.masks = Some(BitfieldMasks {
            red: 0xF800,
            green: 0x07E0,
            blue: 0x001F,
            alpha: None,
        });
        format.row_padding = vec![1, 2, 3];
        format.unused_bits = vec![0xFF];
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
        assert_eq!(
            rebuilt,
            dib,
            "DIB round trip differs for {} id {}",
            file.display(),
            resource.id
        );

        let png = crate::png::encode_png(&image);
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
        assert_eq!(
            from_png,
            dib,
            "PNG->DIB round trip differs for {} id {}",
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
        let mut nonzero_padding = 0usize;
        let mut unused_bit_bitmaps = 0usize;
        let mut trailing_byte_bitmaps = 0usize;
        for file in files {
            let bytes = std::fs::read(&file).expect("read egf");
            let info = crate::inspect(&bytes)
                .unwrap_or_else(|error| panic!("{}: {error}", file.display()));
            for resource in &info.bitmaps {
                let dib = resource.data(&bytes).expect("bitmap resource data");
                let (_, format) = decode_dib(dib).expect("decode bitmap");
                *counts
                    .entry((resource.bit_depth, resource.compression))
                    .or_default() += 1;
                if !format.row_padding.is_empty() {
                    nonzero_padding += 1;
                }
                if !format.unused_bits.is_empty() {
                    unused_bit_bitmaps += 1;
                }
                if !format.trailing_bytes.is_empty() {
                    trailing_byte_bitmaps += 1;
                }
                round_trip_bitmap(&file, &bytes, resource);
                total += 1;
            }
        }
        assert_eq!(total, 15_580);
        eprintln!("bitmap counts:");
        for ((bpp, compression), count) in &counts {
            eprintln!("  bpp={bpp} compression={compression}: {count}");
        }
        eprintln!(
            "non-zero row padding bitmaps: {nonzero_padding}; unused-bit residuals: {unused_bit_bitmaps}; trailing bytes: {trailing_byte_bitmaps}"
        );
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
        assert_eq!(encode_dib(&image24, &format24).expect("encode"), dib24);

        // 32-bpp BI_BITFIELDS with no alpha mask: the unused fourth byte is
        // preserved in unused_bits, while the image alpha stays opaque.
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
        assert_eq!(format32.unused_bits, vec![0x7F]);
        assert_eq!(encode_dib(&image32, &format32).expect("encode"), dib32);
    }

    #[test]
    fn hand_built_v5_header_round_trips() {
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
        assert_eq!(format.header_size, 124);
        assert_eq!(format.header_extra.len(), 84);
        assert_eq!(&image.pixels, &[10, 20, 30, 255, 40, 50, 60, 255]);
        assert_eq!(encode_dib(&image, &format).expect("encode"), dib);
    }
}
