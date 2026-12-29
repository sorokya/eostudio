//! Scene types shared by scene builders and both renderers (M4 Wave 2).

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

/// The client clears the game view to RGB (8, 8, 8)
/// (`Gfx_game.cpp:82`; `TMainForm.cpp:1543`, `docs/rendering/map.md` §5.1).
pub const CLIENT_CLEAR: [u8; 3] = [8, 8, 8];

/// Synthetic graphics library used for CPU-composed sprite cells (player
/// sheets, see [`ComposeCache`]). Real EGF libraries are numbered from 0 to
/// a few dozen, so `u16::MAX` never collides with a project bitmap.
pub const CHARACTER_CELL_GFX: u16 = u16::MAX;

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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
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
    /// Per-layer sheet composition rule used when the hat layer is copied onto
    /// the hidden 68x84 player sheet: the source bitmap's pixel `(1, 32)` is
    /// skipped instead of pure black, while every other pixel (including pure
    /// black) is copied opaque (`K/Gfx_player.cpp:123-159`,
    /// `K/Gfxtransfers.cpp:49-59`, `docs/rendering/actors.md` §0.1, §2.2).
    ///
    /// The finished sheet cell is not drawn with this mode: the client blits
    /// the composed cell with the black source colour key (`Blend::Keyed`,
    /// `Blend::Alpha` or `Blend::Half`), so black pixels in the hat cut away
    /// what is underneath instead of showing a black box (`K/Gfx_player.cpp:
    /// 78-83`, `K/Gfx_global_sprites.cpp:1239-1300`).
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

/// One layer of a CPU-composed sprite cell. The layer is blitted onto an
/// opaque black `width` x `height` cell in order; `pixel_keyed` uses the
/// source bitmap's `(1, 32)` colour as the transparent key, otherwise pure
/// black is the key. Every non-keyed pixel, including pure black in a
/// pixel-keyed layer, overwrites the cell opaque (the client's player sheet
/// compositor, `docs/rendering/actors.md` §2.2).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ComposeLayer {
    pub src: BitmapRef,
    pub src_rect: Option<IRect>,
    pub dst: (i32, i32),
    pub pixel_keyed: bool,
}

impl ComposeLayer {
    pub const fn new(
        src: BitmapRef,
        src_rect: Option<IRect>,
        dst: (i32, i32),
        pixel_keyed: bool,
    ) -> Self {
        Self {
            src,
            src_rect,
            dst,
            pixel_keyed,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct ComposeKey {
    width: u32,
    height: u32,
    layers: Vec<ComposeLayer>,
}

#[derive(Debug)]
struct CachedCompose {
    id: u32,
    inputs: Vec<Option<Arc<Rgba8>>>,
}

/// CPU cache of composed sprite cells, keyed by their layer list and the
/// current source image identities. Reusing the same layers while none of
/// their source bitmaps changed returns the same synthetic [`BitmapRef`] and
/// avoids rebuilding; editing one of the layers allocates a fresh id so GPU
/// atlas entries and scene equality notice the new pixels.
#[derive(Debug, Default)]
pub struct ComposeCache {
    entries: HashMap<ComposeKey, CachedCompose>,
    images: HashMap<u32, Arc<Rgba8>>,
    order: VecDeque<u32>,
    next_id: u32,
}

impl ComposeCache {
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns a stable synthetic bitmap reference for the composed cell,
    /// rebuilding it only when its layers or any input bitmap changed.
    pub fn resolve(
        &mut self,
        width: u32,
        height: u32,
        layers: &[ComposeLayer],
        inputs: &[Option<Arc<Rgba8>>],
    ) -> Option<BitmapRef> {
        if width == 0 || height == 0 {
            return None;
        }
        let key = ComposeKey {
            width,
            height,
            layers: layers.to_vec(),
        };
        if let Some(existing) = self.entries.get(&key)
            && existing.inputs.len() == inputs.len()
            && existing
                .inputs
                .iter()
                .zip(inputs)
                .all(|(old, new)| match (old, new) {
                    (None, None) => true,
                    (Some(old), Some(new)) => Arc::ptr_eq(old, new),
                    _ => false,
                })
            && self.images.contains_key(&existing.id)
        {
            return Some(BitmapRef::new(CHARACTER_CELL_GFX, existing.id));
        }
        let image = Arc::new(compose_cell_image(width, height, layers, inputs));
        self.next_id = self.next_id.wrapping_add(1);
        if self.next_id == 0 {
            self.next_id = 1;
        }
        while self.images.contains_key(&self.next_id) {
            self.next_id = self.next_id.wrapping_add(1);
            if self.next_id == 0 {
                self.next_id = 1;
            }
        }
        let id = self.next_id;
        self.images.insert(id, image);
        self.order.push_back(id);
        self.entries.insert(
            key,
            CachedCompose {
                id,
                inputs: inputs.to_vec(),
            },
        );
        // Keep old ids available briefly for viewports still holding an old
        // scene, while bounding the memory used by long paint sessions.
        while self.images.len() > 512 {
            let Some(old_id) = self.order.pop_front() else {
                break;
            };
            if old_id == id {
                self.order.push_back(old_id);
                break;
            }
            if self.images.remove(&old_id).is_some() {
                self.entries.retain(|_, entry| entry.id != old_id);
            }
        }
        Some(BitmapRef::new(CHARACTER_CELL_GFX, id))
    }

    /// Looks up one previously composed cell image.
    pub fn pixels(&self, r: BitmapRef) -> Option<Arc<Rgba8>> {
        if r.gfx != CHARACTER_CELL_GFX {
            return None;
        }
        self.images.get(&r.id).cloned()
    }

    /// Size of one previously composed cell image.
    pub fn size(&self, r: BitmapRef) -> Option<(u32, u32)> {
        self.pixels(r).map(|image| (image.width, image.height))
    }
}

fn compose_cell_image(
    width: u32,
    height: u32,
    layers: &[ComposeLayer],
    inputs: &[Option<Arc<Rgba8>>],
) -> Rgba8 {
    let mut cell = Rgba8::filled(width, height, [0, 0, 0, 255]);
    for (layer, input) in layers.iter().zip(inputs) {
        let Some(source) = input else {
            continue;
        };
        let (rect_x, rect_y, rect_w, rect_h) = match layer.src_rect {
            Some(rect) => (rect.x, rect.y, rect.width, rect.height),
            None => (
                0,
                0,
                i32::try_from(source.width).unwrap_or(i32::MAX),
                i32::try_from(source.height).unwrap_or(i32::MAX),
            ),
        };
        if rect_w <= 0 || rect_h <= 0 {
            continue;
        }
        let key = if layer.pixel_keyed {
            source_pixel_key(source)
        } else {
            [0, 0, 0]
        };
        let src_w = source.width as i64;
        let src_h = source.height as i64;
        let dst_x = i64::from(layer.dst.0);
        let dst_y = i64::from(layer.dst.1);
        let y_start = dst_y.max(0);
        let y_end = (dst_y + i64::from(rect_h)).min(i64::from(height));
        let x_start = dst_x.max(0);
        let x_end = (dst_x + i64::from(rect_w)).min(i64::from(width));
        if x_start >= x_end || y_start >= y_end {
            continue;
        }
        for dy in y_start..y_end {
            let local_y = dy - dst_y;
            let src_y = i64::from(rect_y) + local_y;
            if src_y < 0 || src_y >= src_h {
                continue;
            }
            for dx in x_start..x_end {
                let local_x = dx - dst_x;
                let src_x = i64::from(rect_x) + local_x;
                if src_x < 0 || src_x >= src_w {
                    continue;
                }
                let at = ((src_y as usize * source.width as usize) + src_x as usize) * 4;
                let Some(pixel) = source.pixels.get(at..at + 4) else {
                    continue;
                };
                let keyed = pixel[0] == key[0] && pixel[1] == key[1] && pixel[2] == key[2];
                if keyed {
                    continue;
                }
                let dst_at = ((dy as usize * width as usize) + dx as usize) * 4;
                if let Some(slot) = cell.pixels.get_mut(dst_at..dst_at + 4) {
                    slot.copy_from_slice(&[pixel[0], pixel[1], pixel[2], 255]);
                }
            }
        }
    }
    cell
}

/// The client's `PixelKeyed` transparent colour: the source bitmap's pixel
/// `(1, 32)`, or pure black when the bitmap is smaller than 2 x 33
/// (`docs/rendering/actors.md` §0.1, `K/Gfx_player.cpp:123-159`).
pub fn source_pixel_key(image: &Rgba8) -> [u8; 3] {
    if image.width > 1 && image.height > 32 {
        image
            .pixel(1, 32)
            .map(|pixel| [pixel[0], pixel[1], pixel[2]])
            .unwrap_or([0, 0, 0])
    } else {
        [0, 0, 0]
    }
}

/// Source of decoded bitmaps for the rasteriser and scene builders.
///
/// `size` is called for anchors and source clipping; `pixels` returns the
/// decoded RGBA8 pixels, cached by the source as an [`Arc`].
/// The two grey captcha sheets decoded from the client's `dat013.edf` captcha data.
#[derive(Debug, Clone)]
pub struct CaptchaSheets {
    /// 220x201 noise picture used for the background strip (`row` 0..159, `shift` 0..29).
    pub background: Arc<Vec<u8>>,
    /// 883x37 letter strip; each capital letter is a 33x37 cell at 34 * index.
    pub letters: Arc<Vec<u8>>,
}

pub trait BitmapSource {
    fn size(&self, r: BitmapRef) -> Option<(u32, u32)>;
    fn pixels(&self, r: BitmapRef) -> Option<Arc<Rgba8>>;

    /// The decoded `dat013.edf` captcha sheets, when the source has the client data folder.
    fn captcha_sheets(&self) -> Option<CaptchaSheets> {
        None
    }

    /// The editable client drawing tables used by scene builders. The default
    /// is the 0.3.x client's table set; sources tied to a project return the
    /// project's shared table.
    fn client_tables(&self) -> Arc<eostudio_core::client_tables::ClientTables> {
        eostudio_core::client_tables::defaults_03x_shared()
    }

    /// Returns a synthetic bitmap reference containing `r` scaled with
    /// nearest-neighbour sampling to fit within `max_width × max_height`
    /// (preserving aspect ratio) for editor entity markers. Sources that do
    /// not generate fitted marker bitmaps return `None`.
    fn fitted_marker(&self, _r: BitmapRef, _max_width: u32, _max_height: u32) -> Option<BitmapRef> {
        None
    }

    /// Composes `layers` onto an opaque black `width` x `height` cell and
    /// returns a synthetic bitmap reference whose pixels are served by
    /// [`BitmapSource::pixels`]. Sources cache the result by layer list and
    /// input pixels; the default returns `None` for sources that only serve
    /// decoded files.
    fn compose_cell(
        &self,
        _width: u32,
        _height: u32,
        _layers: &[ComposeLayer],
    ) -> Option<BitmapRef> {
        None
    }
}
