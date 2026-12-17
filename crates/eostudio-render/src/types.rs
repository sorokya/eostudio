//! Scene types shared by scene builders and both renderers (M4 Wave 2).

use std::sync::Arc;

/// The client clears the game view to RGB (8, 8, 8)
/// (`Gfx_game.cpp:82`; `TMainForm.cpp:1543`, `docs/rendering/map.md` §5.1).
pub const CLIENT_CLEAR: [u8; 3] = [8, 8, 8];

/// Identifies one bitmap in a graphics file: `gfx` is the EGF library number
/// (`gfx021` is `21`) and `id` is the resource id inside it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct BitmapRef {
    pub gfx: u16,
    pub id: u32,
}

impl BitmapRef {
    pub const fn new(gfx: u16, id: u32) -> Self {
        Self { gfx, id }
    }
}

/// An integer rectangle with top-left `(x, y)` and positive extents when
/// non-empty. Source and destination rectangles use `[x, x + width)` and
/// `[y, y + height)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct IRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl IRect {
    pub const fn new(x: i32, y: i32, width: i32, height: i32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub const fn right(self) -> i32 {
        self.x.saturating_add(self.width)
    }

    pub const fn bottom(self) -> i32 {
        self.y.saturating_add(self.height)
    }

    pub const fn is_empty(self) -> bool {
        self.width <= 0 || self.height <= 0
    }
}

/// A top-down RGBA8 image: `pixels` is tightly packed `width * height` pixels,
/// four bytes per pixel in R, G, B, A order (the same layout as
/// `eostudio-egf`'s `Rgba8Image` and the PNG store).
///
/// Drawing in the client ignores the source alpha byte and uses the RGB black
/// colour key instead; the rasteriser writes opaque (alpha 255) pixels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rgba8 {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

impl Rgba8 {
    /// Creates an image filled with one RGBA colour.
    pub fn filled(width: u32, height: u32, color: [u8; 4]) -> Self {
        let count = (width as usize).saturating_mul(height as usize);
        let mut pixels = Vec::with_capacity(count.saturating_mul(4));
        for _ in 0..count {
            pixels.extend_from_slice(&color);
        }
        Self {
            width,
            height,
            pixels,
        }
    }

    /// Returns one pixel, or `None` when `(x, y)` is out of bounds.
    pub fn pixel(&self, x: u32, y: u32) -> Option<[u8; 4]> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let at = ((y as usize) * (self.width as usize) + (x as usize)) * 4;
        let slice = self.pixels.get(at..at + 4)?;
        Some([slice[0], slice[1], slice[2], slice[3]])
    }

    /// Sets one pixel when `(x, y)` is in bounds.
    pub fn set_pixel(&mut self, x: u32, y: u32, color: [u8; 4]) {
        if x >= self.width || y >= self.height {
            return;
        }
        let at = ((y as usize) * (self.width as usize) + (x as usize)) * 4;
        if let Some(slice) = self.pixels.get_mut(at..at + 4) {
            slice.copy_from_slice(&color);
        }
    }

    pub fn row_stride(&self) -> usize {
        self.width as usize * 4
    }
}

/// The three client blend modes (M4 Wave 2; `docs/rendering/map.md` §5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Blend {
    /// `BlitClipped` / `DDBLTFAST_SRCCOLORKEY`: pure black is skipped and every
    /// other pixel is copied opaque (`map.md` §5.1, `Gfx_game.cpp:410-429`).
    Keyed,
    /// `BlitClippedAlpha`: black is skipped; per channel
    /// `d + (((s - d) * a) >> 8)` with signed arithmetic (`map.md` §5.2,
    /// `Gfx_alpha.cpp:2892-2918`).
    Alpha(u8),
    /// `BlitClippedHalfBlend`: black is skipped; per channel
    /// `(d >> 1) + (s >> 1)` (`map.md` §5.3, `Gfx_alpha.cpp:3162-3185`).
    Half,
    /// `DrawFrontLayerPixelKeyed` / `DrawBackLayerPixelKeyed`: the hat layers are
    /// transparent on the source bitmap's pixel `(1, 32)` instead of pure black
    /// (`docs/rendering/actors.md` §0.1, §2.2; `K/Gfx_player.cpp:123-159`;
    /// `K/Gfxtransfers.cpp:49-59`). Every other pixel is copied opaque.
    PixelKeyed,
}

/// One sprite draw in client order. There is no depth key: the order of
/// [`Scene::sprites`] is the painter's order (M4 Wave 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sprite {
    pub src: BitmapRef,
    /// Source crop. `None` uses the whole bitmap. The crop is intersected with
    /// the bitmap bounds without moving the uncropped pixels inside `dst`.
    pub src_rect: Option<IRect>,
    /// Top-left destination in client view-space pixels (before the camera).
    pub dst: (i32, i32),
    /// Horizontal mirror, applied within the full (unclipped) source rectangle
    /// like the client's `DDBLT_DDFX` `FX = 2` blit.
    pub flip_x: bool,
    pub blend: Blend,
}

impl Sprite {
    /// A keyed, unflipped sprite using the whole bitmap at `dst`.
    pub const fn new(src: BitmapRef, dst: (i32, i32)) -> Self {
        Self {
            src,
            src_rect: None,
            dst,
            flip_x: false,
            blend: Blend::Keyed,
        }
    }
}

/// One crisp line overlay segment in client view-space pixels. Lines are drawn
/// after every sprite (the iso grid overlay uses them) at one logical pixel
/// wide, so they stay crisp at every zoom level.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Line {
    pub start: (i32, i32),
    pub end: (i32, i32),
    pub color: [u8; 3],
    pub alpha: u8,
}

impl Line {
    pub const fn new(start: (i32, i32), end: (i32, i32), color: [u8; 3], alpha: u8) -> Self {
        Self {
            start,
            end,
            color,
            alpha,
        }
    }
}

/// An ordered list of sprites plus optional line overlays and the view clear
/// colour.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scene {
    pub sprites: Vec<Sprite>,
    /// Line overlays drawn after every sprite, in order.
    pub lines: Vec<Line>,
    /// RGB clear colour; `None` clears to opaque black. The client clears the
    /// game view to `(8, 8, 8)` (`CLIENT_CLEAR`, `map.md` §5.1).
    pub clear: Option<[u8; 3]>,
}

impl Scene {
    /// An empty scene with the client's `(8, 8, 8)` clear colour.
    pub fn new() -> Self {
        Self {
            sprites: Vec::new(),
            lines: Vec::new(),
            clear: Some(CLIENT_CLEAR),
        }
    }

    pub fn push(&mut self, sprite: Sprite) -> &mut Self {
        self.sprites.push(sprite);
        self
    }
}

impl Default for Scene {
    fn default() -> Self {
        Self::new()
    }
}

/// Maps client view-space pixels to screen pixels: the view-space origin
/// `(x, y)` is placed at screen `(0, 0)`, then coordinates are scaled by
/// `zoom_percent / 100` with nearest sampling (integer percentages are pixel
/// replication). The position is fractional so panning stays 1:1 with the
/// pointer at every zoom level.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    pub x: f64,
    pub y: f64,
    /// Zoom percentage: 25, 50, 100, 200, 300 or 400.
    pub zoom_percent: u16,
}

impl Camera {
    /// Integer-factor constructor kept for the existing 1×/2× tests (`zoom` is
    /// a factor: 1 is 100%, 2 is 200%).
    pub const fn new(x: i32, y: i32, zoom: u8) -> Self {
        let factor = if zoom == 0 { 1 } else { zoom };
        Self {
            x: x as f64,
            y: y as f64,
            zoom_percent: factor as u16 * 100,
        }
    }

    /// Camera with an explicit zoom percentage (25..=400) and integer origin.
    pub const fn with_zoom_percent(x: i32, y: i32, zoom_percent: u16) -> Self {
        Self {
            x: x as f64,
            y: y as f64,
            zoom_percent: if zoom_percent == 0 { 100 } else { zoom_percent },
        }
    }

    /// Camera with an explicit zoom percentage and subpixel origin.
    pub const fn at(x: f64, y: f64, zoom_percent: u16) -> Self {
        Self {
            x,
            y,
            zoom_percent: if zoom_percent == 0 { 100 } else { zoom_percent },
        }
    }

    pub const fn identity() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            zoom_percent: 100,
        }
    }

    /// The effective zoom percentage.
    pub const fn zoom_percent(self) -> u16 {
        if self.zoom_percent == 0 {
            100
        } else {
            self.zoom_percent
        }
    }

    /// Approximate integer zoom factor (for labels/legacy callers).
    pub const fn zoom_factor(self) -> i32 {
        let percent = self.zoom_percent() as i32;
        let whole = percent / 100;
        if whole < 1 { 1 } else { whole }
    }
}

impl Default for Camera {
    fn default() -> Self {
        Self::identity()
    }
}

/// Source of decoded bitmaps for the rasteriser and scene builders.
///
/// `size` is called for anchors and source clipping; `pixels` returns the
/// decoded RGBA8 pixels, cached by the source as an [`Arc`].
pub trait BitmapSource {
    fn size(&self, r: BitmapRef) -> Option<(u32, u32)>;
    fn pixels(&self, r: BitmapRef) -> Option<Arc<Rgba8>>;

    /// Returns a synthetic bitmap reference containing `r` scaled with
    /// nearest-neighbour sampling to fit within `max_width × max_height`
    /// (preserving aspect ratio) for editor entity markers. Sources that do
    /// not generate fitted marker bitmaps return `None`.
    fn fitted_marker(&self, _r: BitmapRef, _max_width: u32, _max_height: u32) -> Option<BitmapRef> {
        None
    }
}
