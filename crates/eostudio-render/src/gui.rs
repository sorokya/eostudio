//! Painter for GUI draw items at 1x into an RGBA image.
//!
//! Sprite cut-outs use the same [`BitmapSource`] as the map/actor renderers,
//! the client's black colour key and the alpha blend of `Gfx_alpha.cpp`.
//! Text goes through [`TextRenderer`]; [`GuiFonts`] supplies a small built-in
//! `.bvf` strike reader for the tests and the CLI.

use std::collections::HashMap;
use std::sync::Arc;

use eostudio_core::gui::{
    Align, DrawFigure, DrawFill, DrawGraphic, DrawItem, DrawKind, DrawSpecial, DrawSprite,
    DrawText, GuiValue, Transparent,
};

use crate::types::{BitmapRef, BitmapSource, CaptchaSheets, Rgba8};

/// The text part of GUI painting: measuring and drawing one line of text.
pub trait TextRenderer {
    /// Returns `(width, line_height)` in pixels for one line of regular text.
    fn measure(&self, text: &str, face: &str, size: i32) -> (i32, i32);

    /// Returns `(width, line_height)` in pixels for one line, choosing the bold
    /// face when `bold` is set (or emboldening it when the face has no bold
    /// strike, like Windows' GDI).
    fn measure_weight(&self, text: &str, face: &str, size: i32, bold: bool) -> (i32, i32) {
        let _ = bold;
        self.measure(text, face, size)
    }

    /// Draws one line of regular text with its top-left at `(x, y)`.
    #[allow(clippy::too_many_arguments)]
    fn draw_line(
        &self,
        image: &mut Rgba8,
        text: &str,
        face: &str,
        size: i32,
        color: [u8; 3],
        underline: bool,
        x: i32,
        y: i32,
    );

    /// Draws one line with the requested weight.
    #[allow(clippy::too_many_arguments)]
    fn draw_line_weight(
        &self,
        image: &mut Rgba8,
        text: &str,
        face: &str,
        size: i32,
        color: [u8; 3],
        bold: bool,
        underline: bool,
        x: i32,
        y: i32,
    ) {
        let _ = bold;
        self.draw_line(image, text, face, size, color, underline, x, y);
    }

    /// Draws one line with alpha and an optional screen clip rectangle.
    #[allow(clippy::too_many_arguments)]
    fn draw_line_styled(
        &self,
        image: &mut Rgba8,
        text: &str,
        face: &str,
        size: i32,
        color: [u8; 3],
        underline: bool,
        x: i32,
        y: i32,
        _clip: Option<[i32; 4]>,
        alpha: u8,
    ) {
        let _ = alpha;
        self.draw_line(image, text, face, size, color, underline, x, y);
    }

    /// Draws one weighted line with alpha and an optional screen clip rectangle.
    #[allow(clippy::too_many_arguments)]
    fn draw_line_styled_weight(
        &self,
        image: &mut Rgba8,
        text: &str,
        face: &str,
        size: i32,
        color: [u8; 3],
        bold: bool,
        underline: bool,
        x: i32,
        y: i32,
        clip: Option<[i32; 4]>,
        alpha: u8,
    ) {
        let _ = bold;
        self.draw_line_styled(image, text, face, size, color, underline, x, y, clip, alpha);
    }
}

/// Parses one `.bvf` font into its strikes (see `bevel/crates/bevel/src/text/font.rs`).
#[derive(Debug, Clone)]
pub struct BvfFont {
    strikes: Vec<BvfStrike>,
}

#[derive(Debug, Clone)]
struct BvfStrike {
    point_size: u16,
    height: u16,
    ascent: u16,
    bits: u8,
    scale: u8,
    weight: u16,
    glyphs: HashMap<char, BvfGlyph>,
    data: Vec<u8>,
    kerning: HashMap<(char, char), i16>,
}

#[derive(Debug, Clone, Copy)]
struct BvfGlyph {
    advance: u16,
    left: i16,
    top: i16,
    width: u16,
    height: u16,
    offset: u32,
}

struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, len: usize) -> Result<&'a [u8], String> {
        let end = self
            .pos
            .checked_add(len)
            .filter(|end| *end <= self.bytes.len())
            .ok_or_else(|| "font file is truncated".to_owned())?;
        let slice = &self.bytes[self.pos..end];
        self.pos = end;
        Ok(slice)
    }

    fn u8(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }

    fn u16(&mut self) -> Result<u16, String> {
        let bytes = self.take(2)?;
        Ok(u16::from_le_bytes([bytes[0], bytes[1]]))
    }

    fn i16(&mut self) -> Result<i16, String> {
        Ok(self.u16()? as i16)
    }

    fn u32(&mut self) -> Result<u32, String> {
        let bytes = self.take(4)?;
        Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }
}

impl BvfFont {
    /// Parses a `.bvf` font file; malformed files return a plain message.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        let mut reader = Reader { bytes, pos: 0 };
        if reader.take(4)? != b"BVLF" {
            return Err("not a bevel font (.bvf) file".to_owned());
        }
        let version = reader.u8()?;
        if version != 1 && version != 2 {
            return Err(format!("unsupported .bvf version {version}"));
        }
        let count = reader.u8()?;
        let mut strikes = Vec::with_capacity(count as usize);
        for _ in 0..count {
            let name_len = reader.u16()? as usize;
            let _name = std::str::from_utf8(reader.take(name_len)?)
                .map_err(|_| "font name is not UTF-8".to_owned())?;
            let point_size = reader.u16()?;
            let height = reader.u16()?;
            let ascent = reader.u16()?;
            let bits = reader.u8()?;
            if bits != 1 && bits != 8 {
                return Err(format!("unsupported glyph bit depth {bits}"));
            }
            let (scale, weight) = if version == 2 {
                let scale = reader.u8()?;
                let weight = reader.u16()?;
                (scale.max(1), weight)
            } else {
                (1, 400)
            };
            let glyph_count = reader.u32()?;
            let mut glyphs = HashMap::new();
            for _ in 0..glyph_count {
                let codepoint = reader.u32()?;
                let advance = reader.u16()?;
                let left = reader.i16()?;
                let top = reader.i16()?;
                let width = reader.u16()?;
                let height = reader.u16()?;
                let offset = reader.u32()?;
                if let Some(ch) = char::from_u32(codepoint) {
                    glyphs.insert(
                        ch,
                        BvfGlyph {
                            advance,
                            left,
                            top,
                            width,
                            height,
                            offset,
                        },
                    );
                }
            }
            let data_len = reader.u32()? as usize;
            let data = reader.take(data_len)?.to_vec();
            let mut kerning = HashMap::new();
            if version == 2 {
                let kern_count = reader.u32()?;
                for _ in 0..kern_count {
                    let left = reader.u32()?;
                    let right = reader.u32()?;
                    let amount = reader.i16()?;
                    if let (Some(left), Some(right)) = (char::from_u32(left), char::from_u32(right))
                    {
                        kerning.insert((left, right), amount);
                    }
                }
            }
            strikes.push(BvfStrike {
                point_size,
                height,
                ascent,
                bits,
                scale,
                weight,
                glyphs,
                data,
                kerning,
            });
        }
        if strikes.is_empty() {
            return Err("font has no strikes".to_owned());
        }
        Ok(Self { strikes })
    }

    /// Chooses the strike for `size` and weight. Windows' bold is a real bold
    /// face when the font has one, and GDI's synthetic emboldening (one extra
    /// pixel per advance and one per string, per the recorder's `.eofont`
    /// overhang) when it does not (MS Sans Serif from Wine's bitmap font).
    fn strike(&self, size: i32, bold: bool) -> (&BvfStrike, bool) {
        let requested = size.clamp(0, i32::from(u16::MAX)) as u16;
        let weight = if bold { 700 } else { 400 };
        let (strike, synthetic_bold) = self
            .strikes
            .iter()
            .map(|strike| (strike, bold && strike.weight != 700))
            .min_by_key(|(strike, _)| {
                (
                    strike.point_size.abs_diff(requested),
                    strike.weight.abs_diff(weight),
                    strike.scale,
                )
            })
            .unwrap_or((&self.strikes[0], false));
        (strike, synthetic_bold)
    }
}

fn logical(value: i32, scale: u8) -> i32 {
    let scale = i32::from(scale.max(1));
    if value >= 0 {
        (value + scale / 2) / scale
    } else {
        -((-value + scale / 2) / scale)
    }
}

impl BvfStrike {
    fn coverage(&self, glyph: &BvfGlyph, x: u16, y: u16) -> u8 {
        if x >= glyph.width || y >= glyph.height {
            return 0;
        }
        let offset = glyph.offset as usize;
        match self.bits {
            1 => {
                let stride = usize::from(glyph.width).div_ceil(8);
                let Some(index) = offset
                    .checked_add(usize::from(y) * stride)
                    .and_then(|base| base.checked_add(usize::from(x) / 8))
                else {
                    return 0;
                };
                let Some(byte) = self.data.get(index) else {
                    return 0;
                };
                if byte & (0x80 >> (x % 8)) != 0 {
                    0xff
                } else {
                    0
                }
            }
            _ => {
                let Some(index) = offset
                    .checked_add(usize::from(y) * usize::from(glyph.width))
                    .and_then(|base| base.checked_add(usize::from(x)))
                else {
                    return 0;
                };
                self.data.get(index).copied().unwrap_or(0)
            }
        }
    }

    fn logical_height(&self) -> i32 {
        logical(i32::from(self.height), self.scale)
    }

    fn logical_ascent(&self) -> i32 {
        logical(i32::from(self.ascent), self.scale)
    }

    fn logical_advance(&self, glyph: &BvfGlyph) -> i32 {
        logical(i32::from(glyph.advance), self.scale)
    }

    fn logical_kerning(&self, left: char, right: char) -> i32 {
        self.kerning
            .get(&(left, right))
            .map(|value| logical(i32::from(*value), self.scale))
            .unwrap_or(0)
    }
}

fn set_pixel(image: &mut Rgba8, x: i32, y: i32, color: [u8; 3], coverage: u8) {
    if x < 0 || y < 0 || x >= image.width as i32 || y >= image.height as i32 || coverage == 0 {
        return;
    }
    let at = (y as usize * image.width as usize + x as usize) * 4;
    let Some(pixel) = image.pixels.get_mut(at..at + 4) else {
        return;
    };
    if coverage == 255 {
        pixel[0] = color[0];
        pixel[1] = color[1];
        pixel[2] = color[2];
    } else {
        let coverage = i32::from(coverage);
        for channel in 0..3 {
            let dst = i32::from(pixel[channel]);
            let src = i32::from(color[channel]);
            pixel[channel] = (dst + (((src - dst) * coverage) >> 8)) as u8;
        }
    }
    pixel[3] = 255;
}

fn find_glyph(strike: &BvfStrike, ch: char) -> Option<(char, &BvfGlyph)> {
    [ch, '?', ' '].into_iter().find_map(|candidate| {
        strike
            .glyphs
            .get(&candidate)
            .map(|glyph| (candidate, glyph))
    })
}

fn measure_with_font(font: &BvfFont, text: &str, size: i32, bold: bool) -> (i32, i32) {
    let (strike, synthetic_bold) = font.strike(size, bold);
    let extra = i32::from(synthetic_bold);
    let mut pen = 0i32;
    let mut previous = None;
    for ch in text.chars() {
        let Some((glyph_ch, glyph)) = find_glyph(strike, ch) else {
            continue;
        };
        if let Some(previous) = previous {
            pen += strike.logical_kerning(previous, glyph_ch);
        }
        pen += strike.logical_advance(glyph) + extra;
        previous = Some(glyph_ch);
    }
    if synthetic_bold && !text.is_empty() {
        // GDI's synthetic bold reports one pixel of overhang per string
        // (tmOverhang, see eo-verity client/tools/fontgen/FontGen.cpp:252-260
        // and platform/src/text/FontLibrary.cpp:46-55).
        pen += 1;
    }
    (pen, strike.logical_height())
}

#[allow(clippy::too_many_arguments)]
fn draw_with_font(
    font: &BvfFont,
    image: &mut Rgba8,
    text: &str,
    size: i32,
    color: [u8; 3],
    bold: bool,
    underline: bool,
    x: i32,
    y: i32,
    clip: Option<[i32; 4]>,
    alpha: u8,
) {
    let (strike, synthetic_bold) = font.strike(size, bold);
    let scale = i32::from(strike.scale.max(1));
    let extra = i32::from(synthetic_bold);
    let mut pen = 0i32;
    let mut previous = None;
    for ch in text.chars() {
        let Some((glyph_ch, glyph)) = find_glyph(strike, ch) else {
            continue;
        };
        if let Some(previous) = previous {
            pen += strike.logical_kerning(previous, glyph_ch);
        }
        let gx = x + pen + logical(i32::from(glyph.left), strike.scale);
        let gy = y + logical(i32::from(glyph.top), strike.scale);
        let gw = i32::from(glyph.width) + extra * scale;
        let gh = i32::from(glyph.height);
        for py in 0..gh {
            for px in 0..gw {
                let mut coverage = if px < i32::from(glyph.width) {
                    strike.coverage(glyph, px as u16, py as u16)
                } else {
                    0
                };
                if synthetic_bold && px >= scale {
                    let left = (px - scale) as u16;
                    if i32::from(left) < i32::from(glyph.width) {
                        coverage = coverage.max(strike.coverage(glyph, left, py as u16));
                    }
                }
                if coverage == 0 {
                    continue;
                }
                // Scale 2 strikes are sampled every other pixel at 96 DPI.
                if scale > 1 && (px % scale != 0 || py % scale != 0) {
                    continue;
                }
                let dx = gx + px / scale;
                let dy = gy + py / scale;
                if let Some([cx, cy, cw, ch]) = clip
                    && (dx < cx || dy < cy || dx >= cx + cw || dy >= cy + ch)
                {
                    continue;
                }
                let coverage = ((u16::from(coverage) * u16::from(alpha) + 127) / 255) as u8;
                set_pixel(image, dx, dy, color, coverage);
            }
        }
        pen += strike.logical_advance(glyph) + extra;
        previous = Some(glyph_ch);
    }
    if underline {
        let width = measure_with_font(font, text, size, bold).0;
        let line_y = y + strike.logical_ascent() + 1;
        for px in 0..width.max(1) {
            let dx = x + px;
            if let Some([cx, cy, cw, ch]) = clip
                && (dx < cx || line_y < cy || dx >= cx + cw || line_y >= cy + ch)
            {
                continue;
            }
            set_pixel(image, dx, line_y, color, alpha);
        }
    }
}

impl TextRenderer for BvfFont {
    fn measure(&self, text: &str, _face: &str, size: i32) -> (i32, i32) {
        measure_with_font(self, text, size, false)
    }

    fn measure_weight(&self, text: &str, _face: &str, size: i32, bold: bool) -> (i32, i32) {
        measure_with_font(self, text, size, bold)
    }

    fn draw_line(
        &self,
        image: &mut Rgba8,
        text: &str,
        _face: &str,
        size: i32,
        color: [u8; 3],
        underline: bool,
        x: i32,
        y: i32,
    ) {
        draw_with_font(
            self, image, text, size, color, false, underline, x, y, None, 255,
        )
    }

    fn draw_line_weight(
        &self,
        image: &mut Rgba8,
        text: &str,
        _face: &str,
        size: i32,
        color: [u8; 3],
        bold: bool,
        underline: bool,
        x: i32,
        y: i32,
    ) {
        draw_with_font(
            self, image, text, size, color, bold, underline, x, y, None, 255,
        )
    }

    fn draw_line_styled(
        &self,
        image: &mut Rgba8,
        text: &str,
        _face: &str,
        size: i32,
        color: [u8; 3],
        underline: bool,
        x: i32,
        y: i32,
        clip: Option<[i32; 4]>,
        alpha: u8,
    ) {
        draw_with_font(
            self, image, text, size, color, false, underline, x, y, clip, alpha,
        )
    }

    fn draw_line_styled_weight(
        &self,
        image: &mut Rgba8,
        text: &str,
        _face: &str,
        size: i32,
        color: [u8; 3],
        bold: bool,
        underline: bool,
        x: i32,
        y: i32,
        clip: Option<[i32; 4]>,
        alpha: u8,
    ) {
        draw_with_font(
            self, image, text, size, color, bold, underline, x, y, clip, alpha,
        )
    }
}

/// The client faces: MS Sans Serif uses `wine-ms-sans-serif.bvf` (with GDI
/// synthetic bold where it has no bold strike); Arial uses
/// `bevel-arial-metric.bvf`, Liberation Sans strikes at the client's sizes in
/// regular and bold.
#[derive(Debug, Clone)]
pub struct GuiFonts {
    pub sans: BvfFont,
    pub arial: BvfFont,
}

impl GuiFonts {
    pub fn new(sans: &[u8], arial: &[u8]) -> Result<Self, String> {
        Ok(Self {
            sans: BvfFont::from_bytes(sans)?,
            arial: BvfFont::from_bytes(arial)?,
        })
    }

    fn font_for(&self, face: &str) -> &BvfFont {
        if face.eq_ignore_ascii_case("Arial") || face.to_ascii_lowercase().contains("arial") {
            &self.arial
        } else {
            &self.sans
        }
    }

    /// The Windows Arial cell has a slightly different ascent than the
    /// metric-compatible strike; align the ink top with the recorded baseline.
    fn baseline_offset(&self, face: &str, size: i32, bold: bool) -> i32 {
        let is_arial =
            face.eq_ignore_ascii_case("Arial") || face.to_ascii_lowercase().contains("arial");
        if !is_arial {
            return 0;
        }
        let (strike, _) = self.arial.strike(size, bold);
        let windows_ascent = match strike.point_size {
            6 => 8,
            7 => 9,
            8 => 11,
            9 => 12,
            10 => 13,
            16 => 19,
            20 => 26,
            _ => return 0,
        };
        windows_ascent - strike.logical_ascent()
    }
}

impl eostudio_core::gui::TextMetrics for GuiFonts {
    fn measure(&self, text: &str, face: &str, size: i32, bold: bool) -> (i32, i32) {
        measure_with_font(self.font_for(face), text, size, bold)
    }
}

impl TextRenderer for GuiFonts {
    fn measure(&self, text: &str, face: &str, size: i32) -> (i32, i32) {
        measure_with_font(self.font_for(face), text, size, false)
    }

    fn measure_weight(&self, text: &str, face: &str, size: i32, bold: bool) -> (i32, i32) {
        measure_with_font(self.font_for(face), text, size, bold)
    }

    fn draw_line(
        &self,
        image: &mut Rgba8,
        text: &str,
        face: &str,
        size: i32,
        color: [u8; 3],
        underline: bool,
        x: i32,
        y: i32,
    ) {
        let y = y + self.baseline_offset(face, size, false);
        draw_with_font(
            self.font_for(face),
            image,
            text,
            size,
            color,
            false,
            underline,
            x,
            y,
            None,
            255,
        );
    }

    fn draw_line_weight(
        &self,
        image: &mut Rgba8,
        text: &str,
        face: &str,
        size: i32,
        color: [u8; 3],
        bold: bool,
        underline: bool,
        x: i32,
        y: i32,
    ) {
        let y = y + self.baseline_offset(face, size, bold);
        draw_with_font(
            self.font_for(face),
            image,
            text,
            size,
            color,
            bold,
            underline,
            x,
            y,
            None,
            255,
        );
    }

    fn draw_line_styled(
        &self,
        image: &mut Rgba8,
        text: &str,
        face: &str,
        size: i32,
        color: [u8; 3],
        underline: bool,
        x: i32,
        y: i32,
        clip: Option<[i32; 4]>,
        alpha: u8,
    ) {
        let y = y + self.baseline_offset(face, size, false);
        draw_with_font(
            self.font_for(face),
            image,
            text,
            size,
            color,
            false,
            underline,
            x,
            y,
            clip,
            alpha,
        );
    }

    fn draw_line_styled_weight(
        &self,
        image: &mut Rgba8,
        text: &str,
        face: &str,
        size: i32,
        color: [u8; 3],
        bold: bool,
        underline: bool,
        x: i32,
        y: i32,
        clip: Option<[i32; 4]>,
        alpha: u8,
    ) {
        let y = y + self.baseline_offset(face, size, bold);
        draw_with_font(
            self.font_for(face),
            image,
            text,
            size,
            color,
            bold,
            underline,
            x,
            y,
            clip,
            alpha,
        );
    }
}

/// A no-op text renderer that only draws measurement-independent underline
/// bars (useful when no font is supplied).
#[derive(Debug, Clone, Copy, Default)]
pub struct NoText;

impl TextRenderer for NoText {
    fn measure(&self, text: &str, _face: &str, size: i32) -> (i32, i32) {
        let char_width = (size.max(6) * 6) / 10;
        (text.chars().count() as i32 * char_width.max(1), size + 3)
    }

    fn draw_line(
        &self,
        image: &mut Rgba8,
        text: &str,
        face: &str,
        size: i32,
        color: [u8; 3],
        underline: bool,
        x: i32,
        y: i32,
    ) {
        if underline {
            let (width, height) = self.measure(text, face, size);
            for px in 0..width.max(1) {
                set_pixel(image, x + px, y + height - 1, color, 255);
            }
        }
    }
}

fn blend_pixel(dst: &mut [u8], src: &[u8], alpha: u8) {
    if alpha == 255 {
        dst[0] = src[0];
        dst[1] = src[1];
        dst[2] = src[2];
    } else if alpha == 128 {
        // ExtBlts::HalfBlendBlt averages the even bits of both pixels:
        // ((dst & 0xFEFEFE) >> 1) + ((src & 0xFEFEFE) >> 1).
        for channel in 0..3 {
            dst[channel] = ((dst[channel] & 0xfe) >> 1) + ((src[channel] & 0xfe) >> 1);
        }
    } else {
        let alpha = i32::from(alpha);
        for channel in 0..3 {
            let d = i32::from(dst[channel]);
            let s = i32::from(src[channel]);
            dst[channel] = (d + (((s - d) * alpha) >> 8)) as u8;
        }
    }
    dst[3] = 255;
}

fn draw_sprite(
    image: &mut Rgba8,
    sprite: &DrawSprite,
    source: &dyn BitmapSource,
    clip: Option<[i32; 4]>,
) {
    let Some(bitmap) = source.pixels(BitmapRef::new(sprite.file as u16, sprite.graphic)) else {
        return;
    };
    if bitmap.width == 0 || bitmap.height == 0 {
        return;
    }
    let src_w = bitmap.width as i64;
    let src_h = bitmap.height as i64;
    let sx = i64::from(sprite.src[0]);
    let sy = i64::from(sprite.src[1]);
    let sw = i64::from(sprite.src[2]);
    let sh = i64::from(sprite.src[3]);
    if sx < 0 || sy < 0 || sw <= 0 || sh <= 0 || sx + sw > src_w || sy + sh > src_h {
        // Clip the source rectangle to the bitmap like the client does.
        let x0 = sx.max(0);
        let y0 = sy.max(0);
        let x1 = (sx + sw).min(src_w);
        let y1 = (sy + sh).min(src_h);
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        return draw_sprite_rect(
            image,
            &bitmap,
            [x0 as i32, y0 as i32, (x1 - x0) as i32, (y1 - y0) as i32],
            sprite,
            clip,
        );
    }
    if let Some(slices) = sprite.slices {
        draw_sprite_nine_slice(image, &bitmap, sprite, slices, clip);
        return;
    }
    draw_sprite_rect(image, &bitmap, sprite.src, sprite, clip);
}

/// Draws a nine-part sprite: the four corners stay at their native size, while the
/// top and bottom edges repeat across, the left and right edges repeat down, and the
/// centre repeats to fill the frame at its new size.
fn draw_sprite_nine_slice(
    image: &mut Rgba8,
    bitmap: &Arc<Rgba8>,
    sprite: &DrawSprite,
    slices: [i32; 4],
    clip: Option<[i32; 4]>,
) {
    let [sx, sy, sw, sh] = sprite.src;
    let dw = if sprite.width > 0 { sprite.width } else { sw };
    let dh = if sprite.height > 0 { sprite.height } else { sh };
    if sw <= 0 || sh <= 0 || dw <= 0 || dh <= 0 {
        return;
    }
    let left = slices[0].max(0).min(sw).min(dw);
    let right = slices[2].max(0).min(sw - left).min(dw - left);
    let top = slices[1].max(0).min(sh).min(dh);
    let bottom = slices[3].max(0).min(sh - top).min(dh - top);
    let middle_w = sw - left - right;
    let middle_h = sh - top - bottom;
    let dest_middle_w = dw - left - right;
    let dest_middle_h = dh - top - bottom;
    let x = sprite.x;
    let y = sprite.y;
    let mut part = sprite.clone();
    part.slices = None;
    let draw_part = |image: &mut Rgba8,
                     part: &DrawSprite,
                     src: [i32; 4],
                     dx: i32,
                     dy: i32,
                     w: i32,
                     h: i32,
                     clip: Option<[i32; 4]>| {
        if src[2] <= 0 || src[3] <= 0 || w <= 0 || h <= 0 {
            return;
        }
        let mut piece = part.clone();
        piece.src = src;
        piece.x = dx;
        piece.y = dy;
        piece.width = w;
        piece.height = h;
        draw_sprite_rect(image, bitmap, src, &piece, clip);
    };
    // Corners stay fixed at their native size.
    if left > 0 && top > 0 {
        draw_part(image, &part, [sx, sy, left, top], x, y, left, top, clip);
    }
    if right > 0 && top > 0 {
        draw_part(
            image,
            &part,
            [sx + sw - right, sy, right, top],
            x + dw - right,
            y,
            right,
            top,
            clip,
        );
    }
    if left > 0 && bottom > 0 {
        draw_part(
            image,
            &part,
            [sx, sy + sh - bottom, left, bottom],
            x,
            y + dh - bottom,
            left,
            bottom,
            clip,
        );
    }
    if right > 0 && bottom > 0 {
        draw_part(
            image,
            &part,
            [sx + sw - right, sy + sh - bottom, right, bottom],
            x + dw - right,
            y + dh - bottom,
            right,
            bottom,
            clip,
        );
    }
    // Top and bottom edges repeat horizontally.
    if top > 0 && middle_w > 0 && dest_middle_w > 0 {
        let mut dx = left;
        while dx < left + dest_middle_w {
            let w = middle_w.min(left + dest_middle_w - dx);
            draw_part(
                image,
                &part,
                [sx + left, sy, w, top],
                x + dx,
                y,
                w,
                top,
                clip,
            );
            dx += w;
        }
    }
    if bottom > 0 && middle_w > 0 && dest_middle_w > 0 {
        let mut dx = left;
        while dx < left + dest_middle_w {
            let w = middle_w.min(left + dest_middle_w - dx);
            draw_part(
                image,
                &part,
                [sx + left, sy + sh - bottom, w, bottom],
                x + dx,
                y + dh - bottom,
                w,
                bottom,
                clip,
            );
            dx += w;
        }
    }
    // Left and right edges repeat vertically.
    if left > 0 && middle_h > 0 && dest_middle_h > 0 {
        let mut dy = top;
        while dy < top + dest_middle_h {
            let h = middle_h.min(top + dest_middle_h - dy);
            draw_part(
                image,
                &part,
                [sx, sy + top, left, h],
                x,
                y + dy,
                left,
                h,
                clip,
            );
            dy += h;
        }
    }
    if right > 0 && middle_h > 0 && dest_middle_h > 0 {
        let mut dy = top;
        while dy < top + dest_middle_h {
            let h = middle_h.min(top + dest_middle_h - dy);
            draw_part(
                image,
                &part,
                [sx + sw - right, sy + top, right, h],
                x + dw - right,
                y + dy,
                right,
                h,
                clip,
            );
            dy += h;
        }
    }
    // Centre repeats in both directions.
    if middle_w > 0 && middle_h > 0 && dest_middle_w > 0 && dest_middle_h > 0 {
        let mut dy = top;
        while dy < top + dest_middle_h {
            let h = middle_h.min(top + dest_middle_h - dy);
            let mut dx = left;
            while dx < left + dest_middle_w {
                let w = middle_w.min(left + dest_middle_w - dx);
                draw_part(
                    image,
                    &part,
                    [sx + left, sy + top, w, h],
                    x + dx,
                    y + dy,
                    w,
                    h,
                    clip,
                );
                dx += w;
            }
            dy += h;
        }
    }
}

fn draw_sprite_rect(
    image: &mut Rgba8,
    bitmap: &Arc<Rgba8>,
    src: [i32; 4],
    sprite: &DrawSprite,
    clip: Option<[i32; 4]>,
) {
    let key = if sprite.transparent == Transparent::Black {
        Some([0u8, 0, 0])
    } else {
        None
    };
    let dst_w = if sprite.width > 0 {
        sprite.width
    } else {
        src[2]
    };
    let dst_h = if sprite.height > 0 {
        sprite.height
    } else {
        src[3]
    };
    if dst_w <= 0 || dst_h <= 0 || src[2] <= 0 || src[3] <= 0 {
        return;
    }
    for dy in 0..dst_h {
        let py = sprite.y + dy;
        if py < 0 || py >= image.height as i32 {
            continue;
        }
        if let Some([_cx, cy, _cw, ch]) = clip
            && (py < cy || py >= cy + ch)
        {
            continue;
        }
        let src_y = src[1] + dy * src[3] / dst_h;
        if src_y < 0 || src_y >= bitmap.height as i32 {
            continue;
        }
        for dx in 0..dst_w {
            let px = sprite.x + dx;
            if px < 0 || px >= image.width as i32 {
                continue;
            }
            if let Some([cx, _cy, cw, _ch]) = clip
                && (px < cx || px >= cx + cw)
            {
                continue;
            }
            let src_x = src[0] + dx * src[2] / dst_w;
            if src_x < 0 || src_x >= bitmap.width as i32 {
                continue;
            }
            let src_at = (src_y as usize * bitmap.width as usize + src_x as usize) * 4;
            let Some(src_pixel) = bitmap.pixels.get(src_at..src_at + 4) else {
                continue;
            };
            if let Some(key) = key
                && src_pixel[0] == key[0]
                && src_pixel[1] == key[1]
                && src_pixel[2] == key[2]
            {
                continue;
            }
            let dst_at = (py as usize * image.width as usize + px as usize) * 4;
            if let Some(dst_pixel) = image.pixels.get_mut(dst_at..dst_at + 4) {
                blend_pixel(dst_pixel, src_pixel, sprite.alpha);
            }
        }
    }
}

fn draw_fill(image: &mut Rgba8, fill: &DrawFill, clip: Option<[i32; 4]>) {
    let mut x0 = fill.rect[0].max(0);
    let mut y0 = fill.rect[1].max(0);
    let mut x1 = (fill.rect[0] + fill.rect[2]).min(image.width as i32);
    let mut y1 = (fill.rect[1] + fill.rect[3]).min(image.height as i32);
    if let Some([cx, cy, cw, ch]) = clip {
        x0 = x0.max(cx);
        y0 = y0.max(cy);
        x1 = x1.min(cx + cw);
        y1 = y1.min(cy + ch);
    }
    for y in y0..y1 {
        for x in x0..x1 {
            let at = (y as usize * image.width as usize + x as usize) * 4;
            if let Some(pixel) = image.pixels.get_mut(at..at + 4) {
                blend_pixel(
                    pixel,
                    &[fill.color[0], fill.color[1], fill.color[2], 255],
                    fill.alpha,
                );
            }
        }
    }
}

fn draw_text(
    image: &mut Rgba8,
    text: &DrawText,
    renderer: &dyn TextRenderer,
    clip: Option<[i32; 4]>,
) {
    let (width, _height) = renderer.measure_weight(&text.text, &text.face, text.size, text.bold);
    let left = match text.align {
        Align::Center => text.x - width / 2,
        Align::Right => text.x - width,
        _ => text.x,
    };
    renderer.draw_line_styled_weight(
        image,
        &text.text,
        &text.face,
        text.size,
        text.color,
        text.bold,
        text.underline,
        left,
        text.y,
        clip,
        text.alpha,
    );
}

fn graphic_number(value: &GuiValue) -> Option<i64> {
    match value {
        GuiValue::Number(number) => Some(*number),
        GuiValue::Text(text) => text.trim().parse().ok(),
        GuiValue::Flag(flag) => Some(i64::from(*flag)),
        _ => None,
    }
}

fn draw_graphic(
    image: &mut Rgba8,
    graphic: &DrawGraphic,
    bitmaps: &dyn BitmapSource,
    clip: Option<[i32; 4]>,
) {
    let Some(number) = graphic_number(&graphic.value) else {
        return;
    };
    if number <= 0 || graphic.picture.graphic == 0 {
        return;
    }
    let resource = number
        .checked_mul(i64::from(graphic.picture.multiply))
        .and_then(|value| value.checked_add(i64::from(graphic.picture.add)));
    let Some(resource) = resource.and_then(|value| u32::try_from(value).ok()) else {
        return;
    };
    let Ok(file) = u16::try_from(graphic.picture.graphic) else {
        return;
    };
    let reference = BitmapRef::new(file, resource);
    let Some((bitmap_w, bitmap_h)) = bitmaps.size(reference) else {
        return;
    };
    let base = graphic
        .picture
        .crop
        .unwrap_or([0, 0, bitmap_w as i32, bitmap_h as i32]);
    let step = graphic.picture.frame_width.unwrap_or(base[2]);
    let src = [
        base[0] + (graphic.frame as i32) * step,
        base[1],
        base[2],
        base[3],
    ];
    let src_w = src[2];
    let src_h = src[3];
    if src_w <= 0 || src_h <= 0 {
        return;
    }
    let (draw_src, draw_w, draw_h, dst_x, dst_y) = if let Some(anchor) = graphic.picture.anchor {
        let mut draw_src = src;
        let mut draw_w = src_w;
        let mut draw_h = src_h;
        let mut dst_x;
        let mut dst_y;
        if let Some([max_w, max_h]) = graphic.picture.fit {
            // An anchored preview cut to fit: centres the frame, keeps it inside
            // the top and trims excess from the centre (Ctrl_memo.cpp:293-385).
            let frame_w = src_w;
            let frame_h = src_h;
            dst_x = graphic.rect[0] + anchor[0] - frame_w / 2;
            dst_y = graphic.rect[1] + (anchor[1] - frame_h / 2).max(0);
            if frame_h > max_h {
                let excess = frame_h - max_h;
                let steps = if graphic.picture.trim_every > 0 {
                    ((excess - 1) / graphic.picture.trim_every).min(graphic.picture.trim_steps)
                } else {
                    0
                };
                let top = steps * graphic.picture.trim_step;
                draw_src[1] += top;
                draw_h = max_h;
            }
            if frame_w > max_w {
                let trim = (frame_w - max_w) / 2;
                draw_src[0] += trim;
                draw_w = max_w;
                dst_x = graphic.rect[0];
            }
        } else {
            dst_x = graphic.rect[0] + anchor[0] - src_w / 2;
            dst_y = graphic.rect[1] + anchor[1] - src_h / 2;
        }
        if let Some([view_w, view_h]) = graphic.picture.view {
            // Keep an anchored preview inside its view area (Ctrl_memo.cpp:249-289).
            let clip_left = graphic.rect[0];
            let clip_top = graphic.rect[1];
            let clip_right = clip_left + view_w;
            let clip_bottom = clip_top + view_h;
            let mut cut_left = 0;
            if dst_x < clip_left {
                cut_left = clip_left - dst_x;
            }
            let mut cut_top = 0;
            if dst_y < clip_top {
                cut_top = clip_top - dst_y;
            }
            let over_right = (dst_x + draw_w - clip_right).max(0);
            let over_bottom = (dst_y + draw_h - clip_bottom).max(0);
            if cut_left > 0 {
                draw_src[0] += cut_left;
                draw_w -= cut_left;
                dst_x = clip_left;
            }
            if cut_top > 0 {
                draw_src[1] += cut_top;
                draw_h -= cut_top;
                dst_y = clip_top;
            }
            draw_w -= over_right;
            draw_h -= over_bottom;
        }
        (draw_src, draw_w.max(0), draw_h.max(0), dst_x, dst_y)
    } else {
        let (dst_x, dst_y) = match graphic.align {
            Align::Center => (
                graphic.rect[0] + graphic.rect[2] / 2 - src_w / 2,
                graphic.rect[1] + graphic.rect[3] / 2 - src_h / 2,
            ),
            _ => (graphic.rect[0], graphic.rect[1]),
        };
        (src, src_w, src_h, dst_x, dst_y)
    };
    if draw_w <= 0 || draw_h <= 0 {
        return;
    }
    let mut draw_src = draw_src;
    draw_src[2] = draw_w;
    draw_src[3] = draw_h;
    let sprite = DrawSprite {
        file: u32::from(file),
        graphic: resource,
        src: draw_src,
        x: dst_x,
        y: dst_y,
        width: draw_w,
        height: draw_h,
        transparent: Transparent::Black,
        alpha: graphic.alpha,
        sprite_key: graphic.key.clone(),
        state: None,
        frame: graphic.frame,
        slices: None,
    };
    draw_sprite(image, &sprite, bitmaps, clip);
}

fn figure_number(map: &std::collections::BTreeMap<String, GuiValue>, keys: &[&str]) -> i64 {
    for key in keys {
        let direct = map.get(*key).or_else(|| map.get(&format!("item.{key}")));
        let value = direct.or_else(|| {
            map.iter()
                .find(|(name, _)| {
                    name.as_str() == *key
                        || name
                            .strip_suffix(key)
                            .is_some_and(|prefix| prefix.ends_with('.'))
                })
                .map(|(_, value)| value)
        });
        if let Some(value) = value {
            if let Some(number) = graphic_number(value) {
                return number;
            }
            if let GuiValue::Text(text) = value
                && let Ok(number) = text.trim().parse::<i64>()
            {
                return number;
            }
        }
    }
    0
}

fn direction_number(value: &GuiValue) -> u8 {
    match value {
        GuiValue::Number(number) => u8::try_from(*number).unwrap_or(0),
        GuiValue::Text(text) => text.trim().parse().unwrap_or(0),
        _ => 0,
    }
}

fn draw_figure(
    image: &mut Rgba8,
    figure: &DrawFigure,
    bitmaps: &dyn BitmapSource,
    clip: Option<[i32; 4]>,
) {
    use crate::actors::{
        Appearance, CharacterAction, Direction, DollGraphic, EquipSlot, Equipment, Gender,
        character_sprites,
    };
    let GuiValue::Map(map) = &figure.value else {
        return;
    };
    let gender = if figure_number(map, &["gender"]) == 1 {
        Gender::Male
    } else {
        Gender::Female
    };
    let appearance = Appearance {
        gender,
        skin: figure_number(map, &["skin"]),
        hair_style: figure_number(map, &["hair_style", "style"]),
        hair_color: figure_number(map, &["hair_color", "color"]),
    };
    let doll = |keys: &[&str], slot: EquipSlot| {
        let value = figure_number(map, keys);
        (value > 0).then(|| DollGraphic::with_slot(value, slot))
    };
    let equipment = Equipment {
        weapon: doll(&["weapon_doll", "weapon"], EquipSlot::Weapon),
        shield: doll(&["shield_doll", "shield"], EquipSlot::Shield),
        armor: doll(&["armor_doll", "armor"], EquipSlot::Armor),
        hat: doll(&["hat_doll", "hat"], EquipSlot::Hat),
        boots: doll(&["boots_doll", "boots"], EquipSlot::Boots),
    };
    let direction =
        Direction::from_u8(direction_number(&figure.direction)).unwrap_or(Direction::Down);
    let sprites = character_sprites(
        appearance,
        equipment,
        direction,
        CharacterAction::Stand,
        0,
        (0, 0),
        bitmaps,
    );
    let Some(sprite) = sprites.first() else {
        return;
    };
    let Some(cell) = bitmaps.pixels(sprite.src) else {
        return;
    };
    let left = figure.rect[0]
        + if matches!(direction, Direction::Up | Direction::Right) {
            18
        } else {
            0
        };
    let top = figure.rect[1];
    let mut x0 = left.max(0);
    let mut y0 = top.max(0);
    let mut x1 = (left + cell.width as i32).min(image.width as i32);
    let mut y1 = (top + cell.height as i32).min(image.height as i32);
    if let Some([cx, cy, cw, ch]) = clip {
        x0 = x0.max(cx);
        y0 = y0.max(cy);
        x1 = x1.min(cx + cw);
        y1 = y1.min(cy + ch);
    }
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    for py in y0..y1 {
        let cy = (py - top) as u32;
        for px in x0..x1 {
            let cx = (px - left) as u32;
            let sx = if sprite.flip_x {
                cell.width.saturating_sub(1 + cx)
            } else {
                cx
            };
            let Some(pixel) = cell.pixel(sx, cy) else {
                continue;
            };
            if pixel[0] == 0 && pixel[1] == 0 && pixel[2] == 0 {
                continue;
            }
            let at = ((py as u32 * image.width + px as u32) * 4) as usize;
            if let Some(target) = image.pixels.get_mut(at..at + 4) {
                target.copy_from_slice(&pixel);
            }
        }
    }
}

fn setting_number(settings: &eostudio_core::gui::SettingMap, key: &str) -> i64 {
    match settings.get(key) {
        Some(eostudio_core::gui::SettingValue::Number(number)) => *number,
        Some(eostudio_core::gui::SettingValue::Text(text)) => text.trim().parse().unwrap_or(0),
        Some(eostudio_core::gui::SettingValue::Flag(flag)) => i64::from(*flag),
        _ => 0,
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_hair_layer(
    image: &mut Rgba8,
    bitmaps: &dyn BitmapSource,
    file: u16,
    resource: u32,
    src_top: i32,
    src_height: i32,
    dst_x: i32,
    dst_y: i32,
    clip: Option<[i32; 4]>,
) {
    let reference = BitmapRef::new(file, resource);
    let Some(bitmap) = bitmaps.pixels(reference) else {
        return;
    };
    if bitmap.width < 28 || bitmap.height < (src_top + src_height) as u32 {
        return;
    }
    let mut x0 = dst_x.max(0);
    let mut y0 = dst_y.max(0);
    let mut x1 = (dst_x + 28).min(image.width as i32);
    let mut y1 = (dst_y + src_height).min(image.height as i32);
    if let Some([cx, cy, cw, ch]) = clip {
        x0 = x0.max(cx);
        y0 = y0.max(cy);
        x1 = x1.min(cx + cw);
        y1 = y1.min(cy + ch);
    }
    for py in y0..y1 {
        let sy = src_top + (py - dst_y);
        if sy < 0 || sy >= bitmap.height as i32 {
            continue;
        }
        for px in x0..x1 {
            let sx = px - dst_x;
            if !(0..28).contains(&sx) {
                continue;
            }
            let at = ((sy as u32 * bitmap.width + sx as u32) * 4) as usize;
            let Some(source) = bitmap.pixels.get(at..at + 4) else {
                continue;
            };
            if source[0] == 0 && source[1] == 0 && source[2] == 0 {
                continue;
            }
            let dst = ((py as u32 * image.width + px as u32) * 4) as usize;
            if let Some(target) = image.pixels.get_mut(dst..dst + 4) {
                target.copy_from_slice(source);
            }
        }
    }
}

fn draw_head(
    image: &mut Rgba8,
    bitmaps: &dyn BitmapSource,
    gender: i64,
    skin: i64,
    dst_x: i32,
    dst_y: i32,
    clip: Option<[i32; 4]>,
) {
    let reference = BitmapRef::new(8, 101);
    let Some(bitmap) = bitmaps.pixels(reference) else {
        return;
    };
    let skin = skin.clamp(0, 11) as i32;
    let gender = i64::from(gender != 0) as i32;
    let sx0 = 36 * gender;
    let sy0 = 58 * skin;
    let width = 15;
    let height = if gender == 0 { 22 } else { 20 };
    let mut x0 = dst_x.max(0);
    let mut y0 = dst_y.max(0);
    let mut x1 = (dst_x + width).min(image.width as i32);
    let mut y1 = (dst_y + height).min(image.height as i32);
    if let Some([cx, cy, cw, ch]) = clip {
        x0 = x0.max(cx);
        y0 = y0.max(cy);
        x1 = x1.min(cx + cw);
        y1 = y1.min(cy + ch);
    }
    for py in y0..y1 {
        let sy = sy0 + (py - dst_y);
        for px in x0..x1 {
            let sx = sx0 + (px - dst_x);
            if sx < 0 || sy < 0 || sx >= bitmap.width as i32 || sy >= bitmap.height as i32 {
                continue;
            }
            let at = ((sy as u32 * bitmap.width + sx as u32) * 4) as usize;
            let Some(source) = bitmap.pixels.get(at..at + 4) else {
                continue;
            };
            if source[0] == 0 && source[1] == 0 && source[2] == 0 {
                continue;
            }
            let dst = ((py as u32 * image.width + px as u32) * 4) as usize;
            if let Some(target) = image.pixels.get_mut(dst..dst + 4) {
                target.copy_from_slice(source);
            }
        }
    }
}

fn draw_hair_styles(
    image: &mut Rgba8,
    special: &DrawSpecial,
    bitmaps: &dyn BitmapSource,
    clip: Option<[i32; 4]>,
) {
    let gender = setting_number(&special.settings, "gender");
    let skin = setting_number(&special.settings, "skin");
    let hair_color = setting_number(&special.settings, "hair_color").clamp(0, 9);
    let file = if gender == 1 { 9u16 } else { 10u16 };
    let hair_height = if gender == 0 { 29 } else { 27 };
    let single = special.rect[2] <= 31;
    let (start_style, style_count, page, columns) = if single {
        (
            setting_number(&special.settings, "style"),
            setting_number(&special.settings, "style").max(0) + 1,
            0i64,
            1i64,
        )
    } else {
        let page = setting_number(&special.settings, "hair_page");
        let count = setting_number(&special.settings, "style_count");
        (page * 8, count.max(page * 8), page, 8i64)
    };
    for shown in 0..columns {
        let style = start_style + shown;
        if style >= style_count {
            break;
        }
        let Some(back) = style
            .checked_mul(40)
            .and_then(|value| value.checked_add(hair_color * 4))
            .and_then(|value| value.checked_add(101))
            .and_then(|value| u32::try_from(value).ok())
        else {
            continue;
        };
        let front = back + 1;
        let cell_x = if single {
            special.rect[0]
        } else {
            special.rect[0] + 31 * shown as i32
        };
        let top = special.rect[1] + 2 * gender as i32;
        draw_hair_layer(
            image,
            bitmaps,
            file,
            back,
            5,
            hair_height,
            cell_x + 6,
            top,
            clip,
        );
        draw_head(image, bitmaps, gender, skin, cell_x + 12, top + 7, clip);
        draw_hair_layer(
            image,
            bitmaps,
            file,
            front,
            5,
            hair_height,
            cell_x + 6,
            top,
            clip,
        );
        let _ = page;
    }
}

fn draw_document(
    image: &mut Rgba8,
    special: &DrawSpecial,
    bitmaps: &dyn BitmapSource,
    clip: Option<[i32; 4]>,
) {
    let graphic = setting_number(&special.settings, "graphic");
    let library = setting_number(&special.settings, "library").max(26) as u16;
    if graphic <= 0 {
        draw_fill(
            image,
            &DrawFill {
                rect: special.rect,
                color: [8, 8, 8],
                alpha: 255,
            },
            clip,
        );
        return;
    }
    let reference = BitmapRef::new(library, graphic as u32);
    let Some(size) = bitmaps.size(reference) else {
        draw_fill(
            image,
            &DrawFill {
                rect: special.rect,
                color: [8, 8, 8],
                alpha: 255,
            },
            clip,
        );
        return;
    };
    let view_left = setting_number(&special.settings, "view_left").max(0) as i32;
    let view_top = setting_number(&special.settings, "view_top").max(0) as i32;
    let view_width = setting_number(&special.settings, "view_width").max(0) as i32;
    let view_height = setting_number(&special.settings, "view_height").max(0) as i32;
    let mut image_width = setting_number(&special.settings, "image_width") as i32;
    let mut image_height = setting_number(&special.settings, "image_height") as i32;
    if image_width <= 0 {
        image_width = size.0 as i32;
    }
    if image_height <= 0 {
        image_height = size.1 as i32;
    }
    let scroll_x = setting_number(&special.settings, "scroll_x") as i32;
    let scroll_y = setting_number(&special.settings, "scroll_y") as i32;
    let scrolls_x = setting_number(&special.settings, "scrolls_x") != 0;
    let scrolls_y = setting_number(&special.settings, "scrolls_y") != 0;
    let window_x = special.rect[0] - view_left;
    let window_y = special.rect[1] - view_top;
    let (dst_x, src_x, width) = if !scrolls_x {
        (view_left + window_x + scroll_x, 0, image_width)
    } else {
        (
            view_left + window_x,
            scroll_x,
            view_width.min(special.rect[2]),
        )
    };
    let (dst_y, src_y, height) = if !scrolls_y {
        (view_top + window_y + scroll_y, 0, image_height)
    } else {
        (
            view_top + window_y,
            scroll_y,
            view_height.min(special.rect[3]),
        )
    };
    if width <= 0 || height <= 0 {
        return;
    }
    let sprite = DrawSprite {
        file: u32::from(library),
        graphic: graphic as u32,
        src: [src_x, src_y, width, height],
        x: dst_x,
        y: dst_y,
        width,
        height,
        transparent: Transparent::Black,
        alpha: 255,
        sprite_key: "document".to_owned(),
        state: None,
        frame: 0,
        slices: None,
    };
    draw_sprite(image, &sprite, bitmaps, clip);
}

#[allow(clippy::too_many_arguments)]
fn draw_gray_source(
    image: &mut Rgba8,
    source: &[u8],
    source_width: i32,
    source_height: i32,
    src_x: i32,
    src_y: i32,
    width: i32,
    height: i32,
    dst_x: i32,
    dst_y: i32,
    alpha: u8,
    clip: Option<[i32; 4]>,
) {
    if width <= 0 || height <= 0 {
        return;
    }
    let mut x0 = dst_x.max(0);
    let mut y0 = dst_y.max(0);
    let mut x1 = (dst_x + width).min(image.width as i32);
    let mut y1 = (dst_y + height).min(image.height as i32);
    if let Some([cx, cy, cw, ch]) = clip {
        x0 = x0.max(cx);
        y0 = y0.max(cy);
        x1 = x1.min(cx + cw);
        y1 = y1.min(cy + ch);
    }
    for py in y0..y1 {
        let sy = src_y + (py - dst_y);
        if sy < 0 || sy >= source_height {
            continue;
        }
        for px in x0..x1 {
            let sx = src_x + (px - dst_x);
            if sx < 0 || sx >= source_width {
                continue;
            }
            let shade = source[(sy * source_width + sx) as usize];
            if shade == 0 {
                continue;
            }
            let at = ((py as u32 * image.width + px as u32) * 4) as usize;
            if let Some(pixel) = image.pixels.get_mut(at..at + 4) {
                blend_pixel(pixel, &[shade, shade, shade, 255], alpha);
            }
        }
    }
}

fn captcha_letter_index(ch: char) -> i32 {
    if ch.is_ascii_uppercase() {
        i32::from(ch as u8 - b'A')
    } else {
        0
    }
}

fn draw_captcha_picture(
    image: &mut Rgba8,
    special: &DrawSpecial,
    bitmaps: &dyn BitmapSource,
    clip: Option<[i32; 4]>,
) {
    let Some(sheets) = bitmaps.captcha_sheets() else {
        return;
    };
    draw_captcha_with_sheets(image, special, &sheets, clip);
}

fn draw_captcha_with_sheets(
    image: &mut Rgba8,
    special: &DrawSpecial,
    sheets: &CaptchaSheets,
    clip: Option<[i32; 4]>,
) {
    let noise_x = setting_number(&special.settings, "noise_x");
    let noise_y = setting_number(&special.settings, "noise_y");
    let window_x = special.rect[0] - noise_x as i32;
    let window_y = special.rect[1] - noise_y as i32;
    let noise_width = setting_number(&special.settings, "noise_width") as i32;
    let noise_height = setting_number(&special.settings, "noise_height") as i32;
    let noise_row = setting_number(&special.settings, "noise_row") as i32;
    let noise_shift = setting_number(&special.settings, "noise_offset") as i32;
    let frame = setting_number(&special.settings, "frame");
    let mut sway = frame / 10;
    if sway > 6 {
        sway = 12 - sway;
    }
    sway += 8;
    // Background strip: a 191x37 piece of the 220x201 noise sheet.
    draw_gray_source(
        image,
        &sheets.background,
        220,
        201,
        noise_shift,
        noise_row,
        noise_width,
        noise_height,
        window_x + noise_x as i32,
        window_y + noise_y as i32,
        255,
        clip,
    );
    let answer = match special.settings.get("answer") {
        Some(eostudio_core::gui::SettingValue::Text(text)) => text.clone(),
        _ => String::new(),
    };
    let hidden = setting_number(&special.settings, "hidden_letter");
    let second_hidden = setting_number(&special.settings, "second_hidden_letter");
    let letter_x = noise_x as i32;
    let letter_y = noise_y as i32;
    let pitch = setting_number(&special.settings, "letter_pitch") as i32;
    let y_sub = setting_number(&special.settings, "letter_y_sub") as i32;
    let letter_width = setting_number(&special.settings, "letter_width") as i32;
    let letter_height = setting_number(&special.settings, "letter_height") as i32;
    let offsets: Vec<i64> = match special.settings.get("letter_offsets") {
        Some(eostudio_core::gui::SettingValue::List(items)) => items
            .iter()
            .map(|entry| match entry {
                eostudio_core::gui::SettingValue::Number(number) => *number,
                _ => 0,
            })
            .collect(),
        _ => Vec::new(),
    };
    for (position, ch) in answer.chars().take(5).enumerate() {
        let i = position as i64 + 1;
        if i == hidden || i == second_hidden {
            continue;
        }
        let offset = offsets.get(position + 1).copied().unwrap_or(0);
        draw_gray_source(
            image,
            &sheets.letters,
            883,
            37,
            captcha_letter_index(ch) * 34,
            0,
            letter_width,
            letter_height,
            window_x + letter_x + sway as i32 + pitch * (position as i32),
            window_y + letter_y + offset as i32 - y_sub,
            255,
            clip,
        );
    }
    if let Some(eostudio_core::gui::SettingValue::Text(decoy)) =
        special.settings.get("decoy_letter")
        && let Some(ch) = decoy.chars().next()
    {
        let decoy_slot = setting_number(&special.settings, "decoy_slot") as i32;
        let decoy_y = setting_number(&special.settings, "decoy_y") as i32;
        let decoy_alpha = setting_number(&special.settings, "decoy_alpha") as u8;
        let letter = captcha_letter_index(ch.to_ascii_uppercase());
        draw_gray_source(
            image,
            &sheets.letters,
            883,
            37,
            letter * 34,
            0,
            letter_width,
            letter_height,
            window_x
                + setting_number(&special.settings, "decoy_x_base") as i32
                + setting_number(&special.settings, "decoy_x_pitch") as i32 * decoy_slot,
            window_y + letter_y + decoy_y,
            decoy_alpha,
            clip,
        );
    }
}

fn draw_special(
    image: &mut Rgba8,
    special: &DrawSpecial,
    bitmaps: &dyn BitmapSource,
    clip: Option<[i32; 4]>,
) {
    match special.name.as_str() {
        "map-view" => draw_fill(
            image,
            &DrawFill {
                rect: special.rect,
                color: [8, 8, 8],
                alpha: 255,
            },
            clip,
        ),
        "hair-styles" => draw_hair_styles(image, special, bitmaps, clip),
        "document-picture" => draw_document(image, special, bitmaps, clip),
        "captcha-picture" => draw_captcha_picture(image, special, bitmaps, clip),
        // Map-only overlays (minimap, balloons, damage) are painted by the map
        // scene, which the pixel comparison excludes.
        _ => {}
    }
}

/// Paints the draw items in order onto a fresh opaque black `width` × `height`
/// RGBA image at 1x.
pub fn paint(
    items: &[DrawItem],
    width: u32,
    height: u32,
    bitmaps: &dyn BitmapSource,
    text: &dyn TextRenderer,
) -> Rgba8 {
    let mut image = Rgba8::filled(width, height, [0, 0, 0, 255]);
    paint_over(&mut image, items, bitmaps, text);
    image
}

/// Paints draw items over an existing picture, keeping what is already there
/// outside transparent sprites and fills.
pub fn paint_over(
    image: &mut Rgba8,
    items: &[DrawItem],
    bitmaps: &dyn BitmapSource,
    text: &dyn TextRenderer,
) {
    for item in items {
        match &item.kind {
            DrawKind::Sprite(sprite) => draw_sprite(image, sprite, bitmaps, item.clip),
            DrawKind::Fill(fill) => draw_fill(image, fill, item.clip),
            DrawKind::Text(draw_text) => draw_text_item(image, draw_text, text, item.clip),
            DrawKind::Graphic(graphic) => draw_graphic(image, graphic, bitmaps, item.clip),
            DrawKind::Figure(figure) => draw_figure(image, figure, bitmaps, item.clip),
            DrawKind::Special(special) => draw_special(image, special, bitmaps, item.clip),
        }
    }
}

fn draw_text_item(
    image: &mut Rgba8,
    text: &DrawText,
    renderer: &dyn TextRenderer,
    clip: Option<[i32; 4]>,
) {
    draw_text(image, text, renderer, clip);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::MemoryBitmapSource;
    use eostudio_core::gui::{DrawFill, DrawItem, DrawKind, DrawText};

    const SANS: &[u8] = include_bytes!("../../../../bevel/assets/fonts/wine-ms-sans-serif.bvf");
    const ARIAL: &[u8] = include_bytes!("../../../../bevel/assets/fonts/bevel-arial-metric.bvf");

    #[test]
    fn paints_sprite_fill_text_and_alpha_with_client_rules() {
        let mut bitmap = Rgba8::filled(2, 2, [255, 0, 0, 255]);
        bitmap.set_pixel(0, 0, [0, 0, 0, 255]); // black key
        let source = MemoryBitmapSource::new().with(BitmapRef::new(1, 5), bitmap);
        let fonts = GuiFonts::new(SANS, ARIAL).expect("fonts");
        let items = vec![
            DrawItem {
                element: "sprite".to_owned(),
                list_entry: None,
                clip: None,
                kind: DrawKind::Sprite(DrawSprite {
                    file: 1,
                    graphic: 5,
                    src: [0, 0, 2, 2],
                    x: 10,
                    y: 10,
                    width: 2,
                    height: 2,
                    transparent: Transparent::Black,
                    alpha: 255,
                    sprite_key: "test".to_owned(),
                    state: None,
                    frame: 0,
                    slices: None,
                }),
            },
            DrawItem {
                element: "fill".to_owned(),
                list_entry: None,
                clip: None,
                kind: DrawKind::Fill(DrawFill {
                    rect: [20, 20, 3, 2],
                    color: [0, 0, 255],
                    alpha: 255,
                }),
            },
            DrawItem {
                element: "text".to_owned(),
                list_entry: None,
                clip: None,
                kind: DrawKind::Text(DrawText {
                    text: "AB".to_owned(),
                    face: "MS Sans Serif".to_owned(),
                    size: 8,
                    color: [255, 255, 255],
                    alpha: 255,
                    underline: true,
                    bold: false,
                    content: false,
                    x: 30,
                    y: 5,
                    width: 20,
                    height: 12,
                    align: Align::Left,
                }),
            },
            DrawItem {
                element: "alpha".to_owned(),
                list_entry: None,
                clip: None,
                kind: DrawKind::Sprite(DrawSprite {
                    file: 1,
                    graphic: 5,
                    src: [1, 0, 1, 1],
                    x: 25,
                    y: 10,
                    width: 1,
                    height: 1,
                    transparent: Transparent::Black,
                    alpha: 128,
                    sprite_key: "test".to_owned(),
                    state: None,
                    frame: 0,
                    slices: None,
                }),
            },
        ];
        let image = paint(&items, 60, 40, &source, &fonts);
        // Black-keyed pixel skipped, red pixel drawn opaque.
        assert_eq!(image.pixel(10, 10), Some([0, 0, 0, 255]));
        assert_eq!(image.pixel(11, 10), Some([255, 0, 0, 255]));
        assert_eq!(image.pixel(11, 11), Some([255, 0, 0, 255]));
        assert_eq!(image.pixel(22, 21), Some([0, 0, 255, 255]));
        // Alpha blend 128 of red over black: floor(255*128/256)=127.
        assert_eq!(image.pixel(25, 10), Some([127, 0, 0, 255]));
        // Text draws ink and an underline.
        let mut inked = false;
        let mut underline = false;
        for y in 5..20 {
            for x in 30..55 {
                if let Some(pixel) = image.pixel(x, y) {
                    if pixel[0] == 255 && pixel[1] == 255 && pixel[2] == 255 {
                        inked = true;
                    }
                    if y >= 14 && pixel[0] == 255 {
                        underline = true;
                    }
                }
            }
        }
        assert!(inked && underline);
    }

    #[test]
    fn nine_part_sprites_keep_corners_and_repeat_sides_and_center() {
        let mut bitmap = Rgba8::filled(3, 3, [0, 0, 0, 255]);
        for y in 0..3 {
            for x in 0..3 {
                let index = (y * 3 + x) as u8;
                bitmap.set_pixel(x as u32, y as u32, [index, 10, 20, 255]);
            }
        }
        let source = MemoryBitmapSource::new().with(BitmapRef::new(2, 5), bitmap);
        let fonts = GuiFonts::new(SANS, ARIAL).expect("fonts");
        let items = vec![DrawItem {
            element: "frame".to_owned(),
            list_entry: None,
            clip: None,
            kind: DrawKind::Sprite(DrawSprite {
                file: 2,
                graphic: 5,
                src: [0, 0, 3, 3],
                x: 2,
                y: 2,
                width: 5,
                height: 5,
                transparent: Transparent::None,
                alpha: 255,
                sprite_key: "demo.frame".to_owned(),
                state: None,
                frame: 0,
                slices: Some([1, 1, 1, 1]),
            }),
        }];
        let image = paint(&items, 12, 12, &source, &fonts);
        let expected = [
            [0, 1, 1, 1, 2],
            [3, 4, 4, 4, 5],
            [3, 4, 4, 4, 5],
            [3, 4, 4, 4, 5],
            [6, 7, 7, 7, 8],
        ];
        for (y, row) in expected.iter().enumerate() {
            for (x, want) in row.iter().enumerate() {
                assert_eq!(
                    image.pixel(2 + x as u32, 2 + y as u32),
                    Some([*want, 10, 20, 255]),
                    "at {x},{y}"
                );
            }
        }
    }

    #[test]
    fn text_measure_and_arial_selection_work() {
        let fonts = GuiFonts::new(SANS, ARIAL).expect("fonts");
        let (w, h) = fonts.measure("Hello", "MS Sans Serif", 8);
        assert!(w > 0 && h > 0);
        let (aw, ah) = fonts.measure("Hello", "Arial", 10);
        assert!(aw > 0 && ah > 0);
        assert!(BvfFont::from_bytes(b"nope").is_err());
    }

    #[test]
    fn fonts_match_client_metrics_for_made_up_sentences() {
        let fonts = GuiFonts::new(SANS, ARIAL).expect("fonts");
        // Expected values are the Windows GDI widths of the client's Arial
        // (Liberation Sans in the Arial cell) and MS Sans Serif faces, taken
        // from the eo-verity .eofont metrics used for the reference captures;
        // heights are this renderer's line cells (Arial's Windows cell is
        // 1 to 2 px taller at 7-10 and 20 pt).
        let sentences = [
            "Sphinx of black quartz, judge my vow.",
            "Pack my box with five dozen liquor jugs.",
        ];
        let arial = [
            (6, false, [(123, 9), (131, 9)]),
            (6, true, [(140, 9), (148, 9)]),
            (7, false, [(161, 11), (170, 11)]),
            (7, true, [(175, 11), (186, 11)]),
            (8, false, [(185, 13), (194, 13)]),
            (8, true, [(207, 13), (221, 13)]),
            (9, false, [(201, 14), (214, 14)]),
            (9, true, [(212, 14), (225, 14)]),
            (10, false, [(219, 15), (232, 15)]),
            (10, true, [(244, 15), (258, 15)]),
            (16, false, [(346, 24), (368, 24)]),
            (16, true, [(383, 24), (405, 24)]),
            (20, false, [(455, 31), (480, 31)]),
            (20, true, [(503, 31), (534, 31)]),
        ];
        for (size, bold, expected) in arial {
            for (sentence, want) in sentences.iter().zip(expected) {
                assert_eq!(
                    fonts.measure_weight(sentence, "Arial", size, bold),
                    want,
                    "Arial {size} pt {}: {sentence:?}",
                    if bold { "bold" } else { "regular" }
                );
            }
        }
        let sans = [
            (8, false, [(179, 13), (188, 13)]),
            (8, true, [(217, 13), (229, 13)]),
            (10, false, [(220, 16), (233, 16)]),
            (10, true, [(258, 16), (274, 16)]),
            (12, false, [(262, 20), (275, 20)]),
            (12, true, [(300, 20), (316, 20)]),
        ];
        for (size, bold, expected) in sans {
            for (sentence, want) in sentences.iter().zip(expected) {
                assert_eq!(
                    fonts.measure_weight(sentence, "MS Sans Serif", size, bold),
                    want,
                    "MS Sans Serif {size} pt {}: {sentence:?}",
                    if bold { "bold" } else { "regular" }
                );
            }
        }
        // 0.0.28's 7 pt MS Sans Serif requests Windows' 8 pt bitmap strike.
        assert_eq!(
            fonts.measure_weight(sentences[0], "MS Sans Serif", 7, false),
            (179, 13)
        );
        // Bold selection uses the real bold strike for Arial and GDI's
        // +1 px advance plus +1 px overhang for MS Sans Serif.
        assert!(
            fonts.measure_weight("Text", "Arial", 10, true).0
                > fonts.measure("Text", "Arial", 10).0
        );
        let regular = fonts.measure_weight("Text", "MS Sans Serif", 8, false);
        let bold = fonts.measure_weight("Text", "MS Sans Serif", 8, true);
        assert_eq!(bold.0, regular.0 + "Text".len() as i32 + 1);
        assert_eq!(bold.1, regular.1);
    }

    #[test]
    fn bold_and_underline_draw_expected_pixels() {
        let fonts = GuiFonts::new(SANS, ARIAL).expect("fonts");
        let mut image = Rgba8::filled(64, 32, [0, 0, 0, 255]);
        fonts.draw_line_weight(
            &mut image,
            "AB",
            "MS Sans Serif",
            8,
            [255, 255, 255],
            true,
            true,
            2,
            2,
        );
        let width = fonts.measure_weight("AB", "MS Sans Serif", 8, true).0 as u32;
        let mut ink = 0;
        for y in 0..32u32 {
            for x in 0..64u32 {
                if let Some(pixel) = image.pixel(x, y)
                    && pixel[0] == 255
                {
                    if y == 14 {
                        assert!((2..2 + width).contains(&x));
                    } else {
                        ink += 1;
                    }
                }
            }
        }
        assert!(ink > 0, "bold glyphs draw ink");
        for x in 2..2 + width {
            assert_eq!(
                image.pixel(x, 14),
                Some([255, 255, 255, 255]),
                "underline covers bold overhang at x {x}"
            );
        }
        let mut arial = Rgba8::filled(64, 32, [0, 0, 0, 255]);
        fonts.draw_line_weight(
            &mut arial,
            "AB",
            "Arial",
            10,
            [255, 255, 255],
            true,
            false,
            2,
            2,
        );
        let mut arial_ink = 0;
        for y in 0..32u32 {
            for x in 0..64u32 {
                if let Some(pixel) = arial.pixel(x, y)
                    && pixel[0] == 255
                {
                    arial_ink += 1;
                }
            }
        }
        assert!(arial_ink > 0, "Arial bold draws ink");
    }
}
