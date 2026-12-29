//! Painter for GUI draw items at 1x into an RGBA image.
//!
//! Sprite cut-outs use the same [`BitmapSource`] as the map/actor renderers,
//! the client's black colour key and the alpha blend of `Gfx_alpha.cpp`.
//! Text goes through [`TextRenderer`]; [`GuiFonts`] supplies a small built-in
//! `.bvf` strike reader for the tests and the CLI.

use std::collections::HashMap;
use std::sync::Arc;

use eostudio_core::gui::{
    Align, DrawFill, DrawGraphic, DrawItem, DrawKind, DrawSprite, DrawText, Transparent,
};

use crate::types::{BitmapRef, BitmapSource, Rgba8};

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
    draw_sprite_rect(image, &bitmap, sprite.src, sprite, clip);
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

fn outline_box(image: &mut Rgba8, rect: [i32; 4], color: [u8; 3], clip: Option<[i32; 4]>) {
    let mut x0 = rect[0].max(0);
    let mut y0 = rect[1].max(0);
    let mut x1 = (rect[0] + rect[2] - 1).min(image.width as i32 - 1);
    let mut y1 = (rect[1] + rect[3] - 1).min(image.height as i32 - 1);
    if let Some([cx, cy, cw, ch]) = clip {
        x0 = x0.max(cx);
        y0 = y0.max(cy);
        x1 = x1.min(cx + cw - 1);
        y1 = y1.min(cy + ch - 1);
    }
    if x1 < x0 || y1 < y0 {
        return;
    }
    for x in x0..=x1 {
        set_pixel(image, x, y0, color, 255);
        set_pixel(image, x, y1, color, 255);
    }
    for y in y0..=y1 {
        set_pixel(image, x0, y, color, 255);
        set_pixel(image, x1, y, color, 255);
    }
}

fn draw_graphic(
    image: &mut Rgba8,
    graphic: &DrawGraphic,
    renderer: &dyn TextRenderer,
    clip: Option<[i32; 4]>,
) {
    outline_box(image, graphic.rect, [160, 160, 160], clip);
    let label = match &graphic.value {
        eostudio_core::gui::GuiValue::Text(text) => text.clone(),
        eostudio_core::gui::GuiValue::Number(number) => number.to_string(),
        eostudio_core::gui::GuiValue::Flag(flag) => flag.to_string(),
        _ => graphic.key.clone(),
    };
    renderer.draw_line_styled(
        image,
        &label,
        "MS Sans Serif",
        8,
        [220, 220, 220],
        false,
        graphic.rect[0] + 2,
        graphic.rect[1] + 2,
        clip,
        graphic.alpha,
    );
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
            DrawKind::Graphic(graphic) => draw_graphic(image, graphic, text, item.clip),
            DrawKind::Figure(figure) => {
                outline_box(image, figure.rect, [200, 200, 120], item.clip);
                text.draw_line_styled(
                    image,
                    "figure",
                    "MS Sans Serif",
                    8,
                    [220, 220, 220],
                    false,
                    figure.rect[0] + 2,
                    figure.rect[1] + 2,
                    item.clip,
                    255,
                );
            }
            DrawKind::Special(special) => {
                outline_box(image, special.rect, [180, 180, 240], item.clip);
                text.draw_line_styled(
                    image,
                    &special.name,
                    "MS Sans Serif",
                    8,
                    [230, 230, 250],
                    false,
                    special.rect[0] + 2,
                    special.rect[1] + 2,
                    item.clip,
                    255,
                );
            }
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
