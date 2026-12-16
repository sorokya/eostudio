//! Map scene builder (M4 R2), following `docs/rendering/map.md`.
//!
//! Builds an ordered [`Scene`] in the 0.3.29K client's exact draw order
//! (`docs/rendering/map.md` §4; `../eo-verity/client/game-0.3.29k/TMainForm.cpp:1500-2389`):
//! clear colour, ground pass (including the fill tile and animated ground),
//! shadow pass alpha 48, the row/diagonal pass with per-cell sub-draws,
//! overlay2, post-map hooks and optional editor marker sprites.
//!
//! Coordinates in the scene are client view-space pixels (`map.md` §2.2).
//! [`tile_to_view`] and [`view_to_tile`] expose the projection and its
//! diamond-footprint inverse for the editor.

pub mod projection;

#[cfg(test)]
mod tests;

use std::collections::{HashMap, HashSet};

use eostudio_core::map::{ProjectMap, tile_spec_name};

use crate::clock::Clock;
use crate::types::{BitmapRef, BitmapSource, Blend, IRect, Line, Scene, Sprite};

pub use projection::{
    TILE_HEIGHT, TILE_WIDTH, VIEW_ORIGIN_X, VIEW_ORIGIN_Y, default_view_center, map_view_origin,
    tile_diamond_contains, tile_to_view, view_scroll_offset, view_to_tile,
};

/// Graphics library numbers for map layers (`Fileprotection.h:21-53`;
/// `docs/rendering/map.md` §1.1).
pub const GFX_MAP_TILES: u16 = 3;
pub const GFX_MAP_OBJECTS: u16 = 4;
pub const GFX_MAP_MASKS: u16 = 5;
pub const GFX_MAP_WALLS: u16 = 6;
pub const GFX_MAP_TOPS: u16 = 7;
pub const GFX_SHADOWS: u16 = 22;

/// Indices into [`MapRenderOptions::layers`], in EMF file order
/// (`crates/eostudio-core/src/map.rs:21-31`; `Mapprotection.h:54-63`).
pub const LAYER_GROUND: usize = 0;
pub const LAYER_OBJECTS: usize = 1;
pub const LAYER_OVERLAY: usize = 2;
pub const LAYER_DOWN_WALL: usize = 3;
pub const LAYER_RIGHT_WALL: usize = 4;
pub const LAYER_ROOF: usize = 5;
pub const LAYER_TOP: usize = 6;
pub const LAYER_SHADOW: usize = 7;
pub const LAYER_OVERLAY2: usize = 8;

/// Synthetic [`BitmapRef::gfx`] value used for editor overlay marker sprites.
/// These are flags for the application: no bitmap with this library number
/// exists in the graphics store, so the CPU rasteriser skips them. See
/// [`EditorOverlayKind::marker_ref`], [`spec_marker_ref`] and
/// [`stack_badge_ref`].
pub const EDITOR_MARKER_GFX: u16 = 0;

/// The client's tile cursor (`InterfaceBitmap_TileCursor = 124` in `gfx002`,
/// `Gfxprotection.h:41`, `Gfxprotection.cpp:643`, `Fileprotection.h:25`).
pub const CURSOR_GFX: u16 = 2;
pub const CURSOR_RESOURCE: u32 = 124;
/// `GetWideCellRect(frame)` crops 64x32 frames at `x = 64 * frame`
/// (`Gfx_interface.cpp:640-648`).
pub const CURSOR_FRAME_WIDTH: i32 = 64;
pub const CURSOR_FRAME_HEIGHT: i32 = 32;

/// Resource id base for synthetic tile-spec overlay bitmaps inside
/// [`EDITOR_MARKER_GFX`] (`200 + spec value`).
pub const SPEC_MARKER_BASE: u32 = 200;
/// Resource id base for synthetic stack count badges (`1000 + count`).
pub const STACK_BADGE_BASE: u32 = 1000;
/// Above this many entries on a tile, a stack gets a count badge.
pub const STACK_BADGE_THRESHOLD: usize = 1;

/// Visual style of a tile spec in the editor's Specs layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpecStyle {
    pub color: [u8; 3],
    pub glyph: char,
}

/// Colour and glyph for a stored tile spec value (`crates/eostudio-core/src/map.rs`
/// `TILE_SPECS`, `docs/rendering/map.md` §7.3).
pub fn spec_style(value: i32) -> SpecStyle {
    let style = |color: [u8; 3], glyph: char| SpecStyle { color, glyph };
    match value {
        0 => style([96, 116, 156], '#'),
        1 => style([222, 146, 48], 'V'),
        2 => style([222, 146, 48], 'L'),
        3 => style([222, 146, 48], 'R'),
        4 => style([222, 146, 48], 'U'),
        5 => style([222, 146, 48], 'D'),
        6 => style([222, 146, 48], 'Z'),
        7 => style([222, 146, 48], 'X'),
        8 => style([196, 86, 60], 'D'),
        9 => style([214, 170, 60], 'T'),
        10..=15 => style([140, 140, 140], '?'),
        16 => style([176, 118, 216], 'B'),
        17 => style([80, 190, 150], 'N'),
        18 => style([156, 156, 156], 'E'),
        19 => style([120, 120, 72], 'F'),
        20 => style([176, 138, 88], '1'),
        21 => style([176, 138, 88], '2'),
        22 => style([176, 138, 88], '3'),
        23 => style([176, 138, 88], '4'),
        24 => style([176, 138, 88], '5'),
        25 => style([176, 138, 88], '6'),
        26 => style([176, 138, 88], '7'),
        27 => style([176, 138, 88], '8'),
        28 => style([224, 86, 154], 'J'),
        29 => style([74, 192, 214], '^'),
        30 => style([56, 124, 222], '~'),
        31 => style([130, 130, 130], '?'),
        32 => style([214, 68, 86], 'A'),
        33 => style([146, 214, 78], 'S'),
        34 => style([236, 78, 78], '!'),
        35 => style([204, 56, 56], 'X'),
        36 => style([154, 48, 48], 'x'),
        _ => style([170, 170, 170], '?'),
    }
}

/// Display name of a tile spec for tooltips and the legend; spec 8 is the
/// client's `MapTileSpec_Door` (`Mapobject.h:14`; `map.md` §7.1) although the
/// protocol XML calls it `reserved8`.
pub fn spec_name(value: i32) -> String {
    if value == 8 {
        return "door".to_owned();
    }
    tile_spec_name(value)
        .map(str::to_owned)
        .unwrap_or_else(|| format!("spec {value}"))
}

/// Synthetic bitmap reference for one tile spec's coloured diamond and glyph.
pub fn spec_marker_ref(value: i32) -> BitmapRef {
    let id = SPEC_MARKER_BASE + u32::try_from(value.max(0)).unwrap_or(0);
    BitmapRef::new(EDITOR_MARKER_GFX, id)
}

/// Synthetic bitmap reference for a stack count badge (shown above
/// [`STACK_BADGE_THRESHOLD`] entries).
pub fn stack_badge_ref(count: usize) -> BitmapRef {
    let count = count.clamp(STACK_BADGE_THRESHOLD + 1, 999) as u32;
    BitmapRef::new(EDITOR_MARKER_GFX, STACK_BADGE_BASE + count)
}

/// Eight leaf positions around one tile in view-space pixels, clockwise from
/// the top. They are the eight neighbouring tile centres widened just enough
/// that a standing NPC's feet clear the centre tile, its marker and the other
/// leaves. A single entry stays on the tile anchor; two or more leaves use an
/// evenly spaced subset of these slots, and further entries use outer rings.
const LEAF_RING_OFFSETS: [(i32, i32); 8] = [
    (0, -72),
    (48, -36),
    (96, 0),
    (48, 36),
    (0, 72),
    (-48, 36),
    (-96, 0),
    (-48, -36),
];

/// Deterministic non-overlapping leaf offset for entry `index` of `count`
/// stacked entries on one tile. One entry stays on the tile anchor; two or
/// more leaf evenly around it, never on the centre tile. Up to eight leaves
/// use the neighbouring ring, then a second ring further out.
pub fn stack_offset(index: usize, count: usize) -> (i32, i32) {
    if count <= 1 || index >= count {
        return (0, 0);
    }
    let ring = index / 8;
    let first = ring * 8;
    let ring_count = (count - first).min(8);
    let local = index - first;
    // Spread a partial ring evenly over the eight slots; rounding to the
    // nearest slot keeps opposite sides balanced for even counts.
    let slot = ((local * 8 + ring_count / 2) / ring_count).min(7);
    let (x, y) = LEAF_RING_OFFSETS[slot];
    let scale = 1 + ring as i32;
    (x * scale, y * scale)
}

/// All stack offsets for `count` entries, in deterministic index order.
pub fn stack_offsets(count: usize) -> Vec<(i32, i32)> {
    (0..count).map(|index| stack_offset(index, count)).collect()
}

/// Cursor frame chosen by the client for `tile` (`TMainForm.cpp:1636-1649`):
/// frame 2 when a ground item is present, else frame 1 when the tile has a
/// tile spec or an NPC, else frame 0.
pub fn cursor_frame(map: &ProjectMap, tile: (i32, i32)) -> u8 {
    let (x, y) = tile;
    if map.items.iter().any(|item| item.x == x && item.y == y) {
        return 2;
    }
    let has_spec = map.tile_spec_rows.iter().any(|row| {
        row.y == y
            && row.tiles.iter().any(|entry| {
                entry.x == x
                    && ((1..=16).contains(&entry.tile_spec) || (20..=28).contains(&entry.tile_spec))
            })
    });
    let has_npc = map.npcs.iter().any(|spawn| spawn.x == x && spawn.y == y);
    if has_spec || has_npc { 1 } else { 0 }
}

/// Kinds of optional editor overlay markers, drawn after all client layers
/// when [`MapRenderOptions::show_editor_overlays`] is set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EditorOverlayKind {
    Warp,
    Sign,
    Chest,
    Spawn,
}

impl EditorOverlayKind {
    /// Resource id inside [`EDITOR_MARKER_GFX`] identifying this marker kind.
    pub const fn marker_id(self) -> u32 {
        match self {
            Self::Warp => 1,
            Self::Sign => 2,
            Self::Chest => 3,
            Self::Spawn => 4,
        }
    }

    /// The synthetic [`BitmapRef`] placed in the scene for this marker. An
    /// application can recognise `gfx == EDITOR_MARKER_GFX` and draw its own
    /// marker; the sprite's `dst` is the tile origin (`map.md` §2.2).
    pub const fn marker_ref(self) -> BitmapRef {
        BitmapRef::new(EDITOR_MARKER_GFX, self.marker_id())
    }
}

/// Options for [`map_scene`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapRenderOptions {
    /// Per-layer visibility, indexed by the `LAYER_*` constants / EMF layer
    /// order (`ground, objects, overlay, down_wall, right_wall, roof, top,
    /// shadow, overlay2`).
    pub layers: [bool; 9],
    /// Draw optional editor overlay marker sprites for warps, signs, chests
    /// and NPC spawns after all client layers. Each marker is a synthetic
    /// [`Sprite`] whose `src` is a [`EditorOverlayKind::marker_ref`] and whose
    /// `dst` is the tile origin.
    pub show_editor_overlays: bool,
    /// Animate ground tiles and walls using `clock` (`map.md` §6). When
    /// `false`, tile and wall sheets are frozen on frame 0 (still cropped to
    /// the first quarter frame when the sheet is wider than the client's
    /// animation-split threshold).
    pub animate: bool,
    /// View centre tile `(cx, cy)` for `map.md` §2.2's idle scroll offsets.
    /// `None` means [`default_view_center`] (the midpoint of the map's
    /// inclusive `0..=width` × `0..=height` grid).
    pub center: Option<(i32, i32)>,
    /// Client `map->trap_reveal_timer` (`Mapprotection.cpp:54-59`,
    /// `TMainForm.cpp:1714-1715`). A trap object (stored tile spec 34) is
    /// hidden while this is below 1.
    pub trap_reveal_timer: i32,
    /// Draw the editor "Specs" layer: translucent coloured diamonds with a
    /// glyph for every tile spec in the visible area.
    pub show_specs: bool,
    /// Draw the iso grid overlay: thin diamond lines along tile edges after
    /// every map layer.
    pub show_iso_grid: bool,
    /// Hovered tile the client's `gfx002` resource 124 tile cursor is drawn on.
    pub cursor_tile: Option<(i32, i32)>,
    /// Whether NPC spawns are visible; stacked spawns leaf around one marker
    /// only when their layer is on.
    pub show_npcs: bool,
    /// Whether ground item spawns are visible; stacked items leaf around one
    /// marker only when their layer is on.
    pub show_items: bool,
}

impl Default for MapRenderOptions {
    fn default() -> Self {
        Self {
            layers: [true; 9],
            show_editor_overlays: false,
            animate: true,
            center: None,
            trap_reveal_timer: 0,
            show_specs: false,
            show_iso_grid: false,
            cursor_tile: None,
            show_npcs: true,
            show_items: true,
        }
    }
}

impl MapRenderOptions {
    /// Builder helper: hide or show one layer (`LAYER_*` index).
    pub fn with_layer(mut self, layer: usize, visible: bool) -> Self {
        if let Some(slot) = self.layers.get_mut(layer) {
            *slot = visible;
        }
        self
    }

    /// Builder helper: set the view centre tile.
    pub fn with_center(mut self, x: i32, y: i32) -> Self {
        self.center = Some((x, y));
        self
    }

    /// Builder helper: toggle tile/wall animation.
    pub fn with_animation(mut self, animate: bool) -> Self {
        self.animate = animate;
        self
    }

    /// Builder helper: toggle editor overlay marker sprites.
    pub fn with_editor_overlays(mut self, show: bool) -> Self {
        self.show_editor_overlays = show;
        self
    }

    /// Builder helper: toggle the Specs layer.
    pub fn with_specs(mut self, show: bool) -> Self {
        self.show_specs = show;
        self
    }

    /// Builder helper: toggle the iso grid overlay.
    pub fn with_iso_grid(mut self, show: bool) -> Self {
        self.show_iso_grid = show;
        self
    }

    /// Builder helper: set the hovered cursor tile.
    pub fn with_cursor(mut self, tile: Option<(i32, i32)>) -> Self {
        self.cursor_tile = tile;
        self
    }
}

/// Insertion hooks for the entities the client draws inside the row pass
/// (`docs/rendering/map.md` §4.2).
///
/// Every hook receives the tile coordinate `tile = (x, y)` and the tile's
/// view-space **origin** `anchor = (screen_x, screen_y)` from `map.md` §2.2
/// (also the ground tile top-left). `scene` is appended to immediately, so
/// sprites pushed by a hook appear at the exact point in the client's painter
/// order:
///
/// 1. [`Self::ground_items`] — after path marker/grid cursor and before
///    layer 6 `top` (`TMainForm.cpp:1650-1698`). Ground item anchor is
///    `anchor + (32 - width/2, 16 - height/2)` (`map.md` §3.10,
///    `TMainForm.cpp:1683-1684`).
/// 2. Layer 6 `top` and layer 1 `objects` are appended by the map builder.
/// 3. [`Self::players`] — after objects and before NPCs
///    (`TMainForm.cpp:1738-1990`). The player base anchor is
///    `anchor + (32, -32)` (`map.md` §3.10; `+310/+102` vs `+278/+134` in
///    `Gfx_global_sprites.cpp:464-465`).
/// 4. [`Self::npcs`] — after players and before map effects
///    (`TMainForm.cpp:1991-2193`). The NPC anchor is `anchor + (31, 40)`
///    (`map.md` §3.10; `+309/+174` in `TMainForm.cpp:2084-2085`).
/// 5. [`Self::map_effects`] — after NPCs and before layer 2 `overlay`
///    (`TMainForm.cpp:2194-2238`). The map-effect centre anchor is
///    `anchor + (31, -14)` and the destination is that minus half the effect
///    bitmap size (`map.md` §3.10; `TMainForm.cpp:2209-2214`).
///
/// Layers 2 `overlay`, 3 `down_wall`, 4 `right_wall` and 5 `roof` are then
/// appended for the same cell, so they overdraw hook sprites at that tile;
/// layers drawn in later row-pass cells also overdraw them, while hook sprites
/// overdraw earlier tiles and the ground/shadow passes. After the whole row
/// pass and the layer 8 `overlay2` pass, [`Self::post_map`] is called where
/// the client draws post-map passes (the own-player alpha-100 second draw and
/// screen tints; `map.md` §4.3, §5.5).
pub trait MapHooks {
    /// Ground items at `tile` (`TMainForm.cpp:1650-1698`; `map.md` §4.2 item 3).
    fn ground_items(&mut self, _tile: (i32, i32), _anchor: (i32, i32), _scene: &mut Scene) {}

    /// Players at `tile` (`TMainForm.cpp:1738-1990`; `map.md` §4.2 item 6).
    fn players(&mut self, _tile: (i32, i32), _anchor: (i32, i32), _scene: &mut Scene) {}

    /// NPCs at `tile` (`TMainForm.cpp:1991-2193`; `map.md` §4.2 item 7).
    fn npcs(&mut self, _tile: (i32, i32), _anchor: (i32, i32), _scene: &mut Scene) {}

    /// Map effects at `tile` (`TMainForm.cpp:2194-2238`; `map.md` §4.2 item 8).
    fn map_effects(&mut self, _tile: (i32, i32), _anchor: (i32, i32), _scene: &mut Scene) {}

    /// Whether a visible player is on `tile`, used to decide whether a
    /// hidden-spikes object (stored tile spec 36) is revealed
    /// (`TMainForm.cpp:1712-1717`). The default is `false`, matching a static
    /// map with no players, so hidden spikes stay hidden.
    fn has_player_at(&self, _tile: (i32, i32)) -> bool {
        false
    }

    /// Called after the layer 8 `overlay2` pass, immediately before optional
    /// editor marker sprites. This is where the client's post-map passes
    /// (own-player second draw, tints, labels) belong (`map.md` §4.3).
    fn post_map(&mut self, _scene: &mut Scene) {}
}

struct SizeCache<'a> {
    source: &'a dyn BitmapSource,
    sizes: HashMap<BitmapRef, Option<(u32, u32)>>,
}

impl<'a> SizeCache<'a> {
    fn new(source: &'a dyn BitmapSource) -> Self {
        Self {
            source,
            sizes: HashMap::new(),
        }
    }

    fn size(&mut self, r: BitmapRef) -> Option<(u32, u32)> {
        if let Some(cached) = self.sizes.get(&r) {
            return *cached;
        }
        let size = self.source.size(r);
        self.sizes.insert(r, size);
        size
    }
}

#[derive(Debug, Clone, Copy)]
struct Extents {
    min_x: i32,
    max_x: i32,
    min_y: i32,
    max_y: i32,
}

impl Extents {
    fn new(min_x: i32, max_x: i32, min_y: i32, max_y: i32) -> Self {
        Self {
            min_x,
            max_x,
            min_y,
            max_y,
        }
    }

    fn add(&mut self, min_x: i32, max_x: i32, min_y: i32, max_y: i32) {
        self.min_x = self.min_x.min(min_x);
        self.max_x = self.max_x.max(max_x);
        self.min_y = self.min_y.min(min_y);
        self.max_y = self.max_y.max(max_y);
    }
}

fn dim(u32_value: u32) -> i32 {
    i32::try_from(u32_value).unwrap_or(i32::MAX)
}

fn layer_gfx(layer: usize) -> Option<u16> {
    match layer {
        LAYER_GROUND | LAYER_TOP => Some(GFX_MAP_TILES),
        LAYER_OBJECTS => Some(GFX_MAP_OBJECTS),
        LAYER_OVERLAY | LAYER_OVERLAY2 => Some(GFX_MAP_MASKS),
        LAYER_DOWN_WALL | LAYER_RIGHT_WALL => Some(GFX_MAP_WALLS),
        LAYER_ROOF => Some(GFX_MAP_TOPS),
        LAYER_SHADOW => Some(GFX_SHADOWS),
        _ => None,
    }
}

/// Resource id from a stored EMF graphic value: `g + 100` for every layer
/// (`Gfx_maptiles.cpp:66`, `Gfx_mapobjects.cpp:66`, `Gfx_mapmasks.cpp:66`,
/// `Gfx_mapwalls.cpp:66`, `Gfx_maptops.cpp:66`, `Gfx_mapblends.cpp:66`;
/// `docs/rendering/map.md` §1.1). Stored value `0` and negatives are empty.
fn graphic_ref(layer: usize, graphic: i32) -> Option<BitmapRef> {
    if graphic < 1 {
        return None;
    }
    let gfx = layer_gfx(layer)?;
    let id = graphic.checked_add(100)?;
    let id = u32::try_from(id).ok()?;
    Some(BitmapRef::new(gfx, id))
}

/// Per-sprite offset box relative to a tile origin, for one layer.
///
/// Layer 4's box is relative to the stored tile's own origin (`screen_x + 32`
/// and `screen_y + 31 - height`): the client draws `walls_next_row[x][y]`
/// while visiting cell `(x, y - 1)` at the same position
/// (`docs/rendering/map.md` §3.5; `TMainForm.cpp:2283-2288`).
fn layer_extents(layer: usize, width: i32, height: i32) -> Extents {
    match layer {
        LAYER_GROUND => Extents::new(0, width, 0, height),
        LAYER_OBJECTS | LAYER_OVERLAY | LAYER_OVERLAY2 => {
            let x = 30 - width / 2;
            let y = 30 - height;
            Extents::new(x, x + width, y, y + height)
        }
        LAYER_DOWN_WALL => Extents::new(0, width, 31 - height, 31),
        LAYER_RIGHT_WALL => Extents::new(32, 32 + width, 31 - height, 31),
        LAYER_ROOF => Extents::new(0, width, -64, height - 64),
        LAYER_TOP => Extents::new(0, width, -32, height - 32),
        LAYER_SHADOW => Extents::new(-24, width - 24, -12, height - 12),
        _ => Extents::new(0, width, 0, height),
    }
}

fn map_extents(map: &ProjectMap, sizes: &mut SizeCache) -> Extents {
    let width = map.header.width;
    let height = map.header.height;
    let mut extents = Extents::new(0, TILE_WIDTH, 0, TILE_HEIGHT);
    let fill = map.header.fill_tile;
    if fill >= 1
        && width >= 0
        && height >= 0
        && let Some(reference) = graphic_ref(LAYER_GROUND, fill)
        && let Some((w, h)) = sizes.size(reference)
    {
        let box_ = layer_extents(LAYER_GROUND, dim(w), dim(h));
        extents.add(box_.min_x, box_.max_x, box_.min_y, box_.max_y);
    }
    for (layer, graphics) in map.graphic_layers.iter().enumerate() {
        for row in &graphics.rows {
            if row.y < 0 || row.y > height {
                continue;
            }
            for tile in &row.tiles {
                if tile.x < 0 || tile.x > width {
                    continue;
                }
                let Some(reference) = graphic_ref(layer, tile.graphic) else {
                    continue;
                };
                let Some((w, h)) = sizes.size(reference) else {
                    continue;
                };
                let box_ = layer_extents(layer, dim(w), dim(h));
                extents.add(box_.min_x, box_.max_x, box_.min_y, box_.max_y);
            }
        }
    }
    extents
}

struct VisibleGrid {
    x0: i32,
    y0: i32,
    width: i32,
    height: i32,
    layers: [Vec<i32>; 9],
    specs: Vec<i32>,
}

impl VisibleGrid {
    fn build(map: &ProjectMap, x0: i32, x1: i32, y0: i32, y1: i32) -> Self {
        let width = (i64::from(x1) - i64::from(x0) + 1).clamp(0, i64::from(i32::MAX)) as i32;
        let height = (i64::from(y1) - i64::from(y0) + 1).clamp(0, i64::from(i32::MAX)) as i32;
        let len = width as usize * height as usize;
        let mut layers: [Vec<i32>; 9] = std::array::from_fn(|_| vec![0; len]);
        layers[LAYER_GROUND].fill(map.header.fill_tile);
        for (layer_index, layer) in map.graphic_layers.iter().enumerate() {
            if width == 0 || height == 0 {
                break;
            }
            for row in &layer.rows {
                if row.y < y0 || row.y > y1 {
                    continue;
                }
                let gy = (row.y - y0) as usize;
                for tile in &row.tiles {
                    if tile.x < x0 || tile.x > x1 {
                        continue;
                    }
                    let gx = (tile.x - x0) as usize;
                    layers[layer_index][gy * width as usize + gx] = tile.graphic;
                }
            }
        }
        let mut specs = vec![-1; len];
        if width > 0 && height > 0 {
            for row in &map.tile_spec_rows {
                if row.y < y0 || row.y > y1 {
                    continue;
                }
                let gy = (row.y - y0) as usize;
                for tile in &row.tiles {
                    if tile.x < x0 || tile.x > x1 {
                        continue;
                    }
                    let gx = (tile.x - x0) as usize;
                    specs[gy * width as usize + gx] = tile.tile_spec;
                }
            }
        }
        Self {
            x0,
            y0,
            width,
            height,
            layers,
            specs,
        }
    }

    fn layer(&self, layer: usize, x: i32, y: i32) -> i32 {
        let gx = x - self.x0;
        let gy = y - self.y0;
        if gx < 0 || gy < 0 || gx >= self.width || gy >= self.height {
            return 0;
        }
        self.layers[layer][gy as usize * self.width as usize + gx as usize]
    }

    fn spec(&self, x: i32, y: i32) -> Option<i32> {
        let gx = x - self.x0;
        let gy = y - self.y0;
        if gx < 0 || gy < 0 || gx >= self.width || gy >= self.height {
            return None;
        }
        let value = self.specs[gy as usize * self.width as usize + gx as usize];
        (value >= 0).then_some(value)
    }
}

fn intersects_view(dst: (i32, i32), width: i32, height: i32, view: IRect) -> bool {
    if width <= 0 || height <= 0 || view.is_empty() {
        return false;
    }
    let left = i64::from(dst.0);
    let top = i64::from(dst.1);
    let right = left + i64::from(width);
    let bottom = top + i64::from(height);
    let view_left = i64::from(view.x);
    let view_top = i64::from(view.y);
    let view_right = view_left + i64::from(view.width);
    let view_bottom = view_top + i64::from(view.height);
    left < view_right && right > view_left && top < view_bottom && bottom > view_top
}

fn tile_origin(scroll_x: i32, scroll_y: i32, x: i32, y: i32) -> (i32, i32) {
    (
        scroll_x + (32 * x - 32 * y) + VIEW_ORIGIN_X,
        scroll_y + (16 * x + 16 * y) + VIEW_ORIGIN_Y,
    )
}

fn div_floor(value: i64, divisor: i64) -> i64 {
    value.div_euclid(divisor)
}

fn div_ceil(value: i64, divisor: i64) -> i64 {
    -((-value).div_euclid(divisor))
}

/// Tile-coordinate bounds whose origin can lie in the view expanded by
/// `extents`, using the inverse of `map.md` §2.2.
fn candidate_tile_bounds(
    view: IRect,
    origin: (i32, i32),
    extents: Extents,
) -> (i32, i32, i32, i32) {
    let view_left = i64::from(view.x);
    let view_top = i64::from(view.y);
    let view_right = view_left + i64::from(view.width);
    let view_bottom = view_top + i64::from(view.height);
    // A sprite at tile origin u covers [u + min_x, u + max_x); overlap with
    // [view_left, view_right) requires u + max_x > view_left and
    // u + min_x < view_right.
    let u_min = view_left - i64::from(extents.max_x) + 1;
    let u_max = view_right - i64::from(extents.min_x) - 1;
    let v_min = view_top - i64::from(extents.max_y) + 1;
    let v_max = view_bottom - i64::from(extents.min_y) - 1;
    let ox = i64::from(origin.0);
    let oy = i64::from(origin.1);
    // x = (u - ox)/64 + (v - oy)/32, y = (v - oy)/32 - (u - ox)/64.
    let x_min_num = (u_min - ox) + 2 * (v_min - oy);
    let x_max_num = (u_max - ox) + 2 * (v_max - oy);
    let y_min_num = 2 * (v_min - oy) - (u_max - ox);
    let y_max_num = 2 * (v_max - oy) - (u_min - ox);
    let x_min = div_ceil(x_min_num, 64).clamp(i64::from(i32::MIN), i64::from(i32::MAX));
    let x_max = div_floor(x_max_num, 64).clamp(i64::from(i32::MIN), i64::from(i32::MAX));
    let y_min = div_ceil(y_min_num, 64).clamp(i64::from(i32::MIN), i64::from(i32::MAX));
    let y_max = div_floor(y_max_num, 64).clamp(i64::from(i32::MIN), i64::from(i32::MAX));
    (x_min as i32, x_max as i32, y_min as i32, y_max as i32)
}

fn tile_src_rect(width: u32, height: u32, threshold: u32, frame: u8) -> Option<IRect> {
    // `GetFrameRect`: split a sheet wider than the threshold into 4 equal
    // quarter-width frames; the trailing remainder columns are never used.
    // `Gfx_tile.cpp:33-53`, `Gfx_wall.cpp:33-53`; `map.md` §6.1.
    if width > threshold {
        let frame_width = (width / 4) as i32;
        let frame_height = dim(height);
        if frame_width > 0 && frame_height > 0 {
            return Some(IRect::new(
                frame_width * i32::from(frame % 4),
                0,
                frame_width,
                frame_height,
            ));
        }
    }
    None
}

#[allow(clippy::too_many_arguments)]
fn push_layer_sprite(
    scene: &mut Scene,
    view: IRect,
    sizes: &mut SizeCache,
    layer: usize,
    graphic: i32,
    dst: (i32, i32),
    src_rect: Option<IRect>,
    blend: Blend,
) {
    let Some(src) = graphic_ref(layer, graphic) else {
        return;
    };
    let Some((bitmap_w, bitmap_h)) = sizes.size(src) else {
        return;
    };
    let (w, h) = match src_rect {
        Some(rect) => (rect.width, rect.height),
        None => (dim(bitmap_w), dim(bitmap_h)),
    };
    if !intersects_view(dst, w, h, view) {
        return;
    }
    scene.sprites.push(Sprite {
        src,
        src_rect,
        dst,
        flip_x: false,
        blend,
    });
}

fn object_hidden(
    grid: &VisibleGrid,
    options: &MapRenderOptions,
    hooks: &dyn MapHooks,
    tile: (i32, i32),
) -> bool {
    let Some(spec) = grid.spec(tile.0, tile.1) else {
        return false;
    };
    // The client's loader clears `objects[x][y]` while reading spec rows
    // (`Mapprotection.cpp:248-267`), but the nine graphic layers are read
    // *after* the spec rows (`Mapprotection.cpp:307-436`), so a nonzero object
    // layer is loaded again and drawn. Chests and banks therefore render
    // through the normal object layer (`gfx004`, stored graphic + 100 at
    // `TMainForm.cpp:1709-1736`); see `map.md` §7.2 / open question 4.
    //
    // Only the runtime viewport hiding for traps and hidden spikes applies:
    // stored spec 34 is internal TileSpec_Trap (33) and 36 is internal
    // TileSpec_HiddenSpikes (35) (`Mapobject.h:57-58`; `map.md` §7.3).
    (spec == 34 && options.trap_reveal_timer < 1) || (spec == 36 && !hooks.has_player_at(tile))
}

/// Builds the ordered map scene for `view` (a rectangle in client view-space
/// pixels; pass the 620×300 game view `IRect::new(0, 0, 620, 300)` for a
/// client-sized frame, or a larger rect for a whole-map editor render).
///
/// Only tiles whose sprites can touch `view` are visited. Candidate bounds
/// use the real bitmap sizes from `source` for every layer anchor (ground,
/// shadows, objects/masks, tall walls, roofs and tops) so tall graphics whose
/// tile origin is off-screen are still found; each sprite's exact view
/// intersection is checked before it is appended.
///
/// The order follows `docs/rendering/map.md` §4.1-4.2:
/// 1. ground pass (fill tile prefill, explicit zero overwrite, frame crops),
/// 2. shadow pass (`Blend::Alpha(48)`, `(-24, -12)`),
/// 3. row pass `n` then `x` with per-cell order: ground items hook, layer 6
///    `top` (`y - 32`), layer 1 `objects` (`+30 - w/2, +30 - h`), players
///    hook, NPCs hook, map-effects hook, layer 2 `overlay`, layer 3
///    `down_wall` (`+31 - h`), layer 4 `right_wall` from cell `y + 1`
///    (`+31 - h + 16`), layer 5 `roof` (`y - 64`),
/// 4. layer 8 `overlay2` pass,
/// 5. [`MapHooks::post_map`],
/// 6. optional editor overlay markers (`show_editor_overlays`).
pub fn map_scene(
    map: &ProjectMap,
    view: IRect,
    clock: &Clock,
    source: &dyn BitmapSource,
    options: &MapRenderOptions,
    hooks: &mut dyn MapHooks,
) -> Scene {
    let mut scene = Scene::new();
    if view.is_empty() {
        return scene;
    }

    let width = map.header.width;
    let height = map.header.height;
    if width < 0 || height < 0 {
        hooks.post_map(&mut scene);
        return scene;
    }

    let center = options.center.unwrap_or_else(|| default_view_center(map));
    let (scroll_x, scroll_y) = view_scroll_offset(center);
    let map_origin = tile_to_view(center, (0, 0));
    let mut sizes = SizeCache::new(source);
    let extents = map_extents(map, &mut sizes);
    let (candidate_x0, candidate_x1, candidate_y0, candidate_y1) =
        candidate_tile_bounds(view, map_origin, extents);

    let x0 = candidate_x0.max(0);
    let x1 = candidate_x1.min(width);
    if x0 > x1 {
        hooks.post_map(&mut scene);
        return scene;
    }
    let row_n_min = candidate_y0.saturating_sub(1).max(-1);
    let row_n_max = candidate_y1.min(height);
    if row_n_min > row_n_max {
        hooks.post_map(&mut scene);
        return scene;
    }
    let grid_y0 = candidate_y0.max(0);
    let grid_y1 = candidate_y1.min(height);
    let grid = if grid_y0 <= grid_y1 {
        VisibleGrid::build(map, x0, x1, grid_y0, grid_y1)
    } else {
        VisibleGrid::build(map, x0, x1, 0, -1)
    };

    let tile_frame = if options.animate {
        clock.map_tile_frame()
    } else {
        0
    };
    let wall_frame = if options.animate {
        clock.map_wall_frame()
    } else {
        0
    };

    // Pass 1: ground, including the fill tile prefill and explicit zeros
    // (`Mapprotection.cpp:183-188,308-322`; `TMainForm.cpp:1556-1583`).
    if options.layers[LAYER_GROUND] {
        let y0 = candidate_y0.max(0);
        let y1 = candidate_y1.min(height);
        for y in y0..=y1 {
            for x in x0..=x1 {
                let graphic = grid.layer(LAYER_GROUND, x, y);
                if graphic < 1 {
                    continue;
                }
                let Some(reference) = graphic_ref(LAYER_GROUND, graphic) else {
                    continue;
                };
                let Some((bitmap_w, bitmap_h)) = sizes.size(reference) else {
                    continue;
                };
                let frame = if options.animate && Clock::tile_is_animated(bitmap_w) {
                    tile_frame
                } else {
                    0
                };
                let src_rect = tile_src_rect(bitmap_w, bitmap_h, 250, frame);
                let origin = tile_origin(scroll_x, scroll_y, x, y);
                push_layer_sprite(
                    &mut scene,
                    view,
                    &mut sizes,
                    LAYER_GROUND,
                    graphic,
                    origin,
                    src_rect,
                    Blend::Keyed,
                );
            }
        }
    }

    // Pass 2: shadows, alpha 48 at (-24, -12), over ground and under the row
    // pass (`TMainForm.cpp:1584-1612`; `map.md` §3.8, §5.2).
    if options.layers[LAYER_SHADOW] {
        let y0 = candidate_y0.max(0);
        let y1 = candidate_y1.min(height);
        for y in y0..=y1 {
            for x in x0..=x1 {
                let graphic = grid.layer(LAYER_SHADOW, x, y);
                if graphic < 1 {
                    continue;
                }
                let origin = tile_origin(scroll_x, scroll_y, x, y);
                push_layer_sprite(
                    &mut scene,
                    view,
                    &mut sizes,
                    LAYER_SHADOW,
                    graphic,
                    (origin.0 - 24, origin.1 - 12),
                    None,
                    Blend::Alpha(48),
                );
            }
        }
    }

    // Pass 3: row/diagonal pass (`TMainForm.cpp:1613-2307`). The client
    // starts one row early for `walls_next_row[ii][n + 1]`.
    for n in row_n_min..=row_n_max {
        for x in x0..=x1 {
            let origin = tile_origin(scroll_x, scroll_y, x, n);
            if n >= 0 {
                let hooks_in_candidate = n >= candidate_y0 && n <= candidate_y1;
                if hooks_in_candidate {
                    // 3. ground items (TMainForm.cpp:1650-1698).
                    hooks.ground_items((x, n), origin, &mut scene);
                }

                // 4. layer 6 `top` / client `overlay_tiles`, from gfx003
                // (`TMainForm.cpp:1699-1708`; `map.md` §3.7).
                if options.layers[LAYER_TOP] {
                    let graphic = grid.layer(LAYER_TOP, x, n);
                    if graphic >= 1 {
                        push_layer_sprite(
                            &mut scene,
                            view,
                            &mut sizes,
                            LAYER_TOP,
                            graphic,
                            (origin.0, origin.1 - 32),
                            None,
                            Blend::Keyed,
                        );
                    }
                }

                // 5. layer 1 `objects` / client `objects`, gfx004
                // (`TMainForm.cpp:1709-1736`; `map.md` §3.2).
                if options.layers[LAYER_OBJECTS] {
                    let graphic = grid.layer(LAYER_OBJECTS, x, n);
                    if graphic >= 1
                        && !object_hidden(&grid, options, hooks, (x, n))
                        && let Some(reference) = graphic_ref(LAYER_OBJECTS, graphic)
                        && let Some((bitmap_w, bitmap_h)) = sizes.size(reference)
                    {
                        let dst = (
                            origin.0 + 30 - dim(bitmap_w) / 2,
                            origin.1 + 30 - dim(bitmap_h),
                        );
                        push_layer_sprite(
                            &mut scene,
                            view,
                            &mut sizes,
                            LAYER_OBJECTS,
                            graphic,
                            dst,
                            None,
                            Blend::Keyed,
                        );
                    }
                }

                // 6-8. players, NPCs and map effects hooks, in that order
                // (`TMainForm.cpp:1738-2238`; `map.md` §4.2).
                if hooks_in_candidate {
                    hooks.players((x, n), origin, &mut scene);
                    hooks.npcs((x, n), origin, &mut scene);
                    hooks.map_effects((x, n), origin, &mut scene);
                }

                // 9-12. layer 2 overlay, layer 3 down wall, layer 4 right wall
                // (from cell n + 1) and layer 5 roof.
                push_overlay_and_walls(
                    &mut scene,
                    &grid,
                    &mut sizes,
                    &view,
                    options,
                    x,
                    n,
                    origin,
                    height,
                    wall_frame,
                    Some(n),
                );
            } else {
                // n == -1 is only visited for `walls_next_row[x][0]`
                // (`TMainForm.cpp:2275-2295`).
                push_overlay_and_walls(
                    &mut scene, &grid, &mut sizes, &view, options, x, n, origin, height,
                    wall_frame, None,
                );
            }
        }
    }

    // Pass 4: layer 8 `overlay2` / client `top_masks`, gfx005, after the whole
    // row pass (`TMainForm.cpp:2308-2336`; `map.md` §3.9).
    if options.layers[LAYER_OVERLAY2] {
        for n in row_n_min..=row_n_max {
            if n < 0 {
                continue;
            }
            for x in x0..=x1 {
                let graphic = grid.layer(LAYER_OVERLAY2, x, n);
                if graphic < 1 {
                    continue;
                }
                let Some(reference) = graphic_ref(LAYER_OVERLAY2, graphic) else {
                    continue;
                };
                let Some((bitmap_w, bitmap_h)) = sizes.size(reference) else {
                    continue;
                };
                let origin = tile_origin(scroll_x, scroll_y, x, n);
                let dst = (
                    origin.0 + 30 - dim(bitmap_w) / 2,
                    origin.1 + 30 - dim(bitmap_h),
                );
                push_layer_sprite(
                    &mut scene,
                    view,
                    &mut sizes,
                    LAYER_OVERLAY2,
                    graphic,
                    dst,
                    None,
                    Blend::Keyed,
                );
            }
        }
    }

    // Post-map hook (own-player second draw etc.; `map.md` §4.3).
    hooks.post_map(&mut scene);

    // Optional editor overlays, after every client layer.
    if options.show_editor_overlays {
        push_editor_overlays(&mut scene, map, options, view, scroll_x, scroll_y);
    }

    // Editor Specs layer: translucent coloured diamonds with glyphs.
    if options.show_specs {
        push_spec_overlay(&mut scene, &grid, view, scroll_x, scroll_y);
    }

    // Iso grid overlay lines, after all map layers and sprites.
    if options.show_iso_grid {
        push_iso_grid(&mut scene, map, view, scroll_x, scroll_y);
    }

    // Client tile cursor (gfx002 resource 124) on the hovered tile.
    if let Some(tile) = options.cursor_tile {
        push_cursor(&mut scene, map, tile, scroll_x, scroll_y);
    }

    scene
}

#[allow(clippy::too_many_arguments)]
fn push_overlay_and_walls(
    scene: &mut Scene,
    grid: &VisibleGrid,
    sizes: &mut SizeCache,
    view: &IRect,
    options: &MapRenderOptions,
    x: i32,
    n: i32,
    origin: (i32, i32),
    height: i32,
    wall_frame: u8,
    cell_n: Option<i32>,
) {
    if let Some(n) = cell_n {
        // 9. layer 2 overlay / client masks, gfx005, object anchor
        // (`TMainForm.cpp:2239-2252`; `map.md` §3.3).
        if options.layers[LAYER_OVERLAY] {
            let graphic = grid.layer(LAYER_OVERLAY, x, n);
            if graphic >= 1
                && let Some(reference) = graphic_ref(LAYER_OVERLAY, graphic)
                && let Some((bitmap_w, bitmap_h)) = sizes.size(reference)
            {
                let dst = (
                    origin.0 + 30 - dim(bitmap_w) / 2,
                    origin.1 + 30 - dim(bitmap_h),
                );
                push_layer_sprite(
                    scene,
                    *view,
                    sizes,
                    LAYER_OVERLAY,
                    graphic,
                    dst,
                    None,
                    Blend::Keyed,
                );
            }
        }

        // 10. layer 3 down wall / client walls, gfx006, bottom anchor
        // (`TMainForm.cpp:2253-2273`; `map.md` §3.4).
        if options.layers[LAYER_DOWN_WALL] {
            let graphic = grid.layer(LAYER_DOWN_WALL, x, n);
            if graphic >= 1
                && let Some(reference) = graphic_ref(LAYER_DOWN_WALL, graphic)
                && let Some((bitmap_w, bitmap_h)) = sizes.size(reference)
            {
                let frame = if options.animate && Clock::wall_is_animated(bitmap_w) {
                    wall_frame
                } else {
                    0
                };
                let src_rect = tile_src_rect(bitmap_w, bitmap_h, 120, frame);
                let dst = (origin.0, origin.1 + 31 - dim(bitmap_h));
                push_layer_sprite(
                    scene,
                    *view,
                    sizes,
                    LAYER_DOWN_WALL,
                    graphic,
                    dst,
                    src_rect,
                    Blend::Keyed,
                );
            }
        }
    }

    // 11. layer 4 right wall / client walls_next_row[x][n + 1], gfx006.
    // Culled with IsWallInDrawRange on (x, n + 1) and drawn at
    // `(screen_x, screen_y + 31 - height + 16)` for the current (x, n)
    // (`TMainForm.cpp:2275-2295`; `map.md` §3.5).
    if n < height && options.layers[LAYER_RIGHT_WALL] {
        let y = n + 1;
        let graphic = grid.layer(LAYER_RIGHT_WALL, x, y);
        if graphic >= 1
            && let Some(reference) = graphic_ref(LAYER_RIGHT_WALL, graphic)
            && let Some((bitmap_w, bitmap_h)) = sizes.size(reference)
        {
            let frame = if options.animate && Clock::wall_is_animated(bitmap_w) {
                wall_frame
            } else {
                0
            };
            let src_rect = tile_src_rect(bitmap_w, bitmap_h, 120, frame);
            let dst = (origin.0, origin.1 + 31 - dim(bitmap_h) + 16);
            push_layer_sprite(
                scene,
                *view,
                sizes,
                LAYER_RIGHT_WALL,
                graphic,
                dst,
                src_rect,
                Blend::Keyed,
            );
        }
    }

    if let Some(n) = cell_n {
        // 12. layer 5 roof / client top_tiles, gfx007, 64 px above tile origin
        // (`TMainForm.cpp:2296-2305`; `map.md` §3.6).
        if options.layers[LAYER_ROOF] {
            let graphic = grid.layer(LAYER_ROOF, x, n);
            if graphic >= 1 {
                push_layer_sprite(
                    scene,
                    *view,
                    sizes,
                    LAYER_ROOF,
                    graphic,
                    (origin.0, origin.1 - 64),
                    None,
                    Blend::Keyed,
                );
            }
        }
    }
}

fn push_editor_overlays(
    scene: &mut Scene,
    map: &ProjectMap,
    options: &MapRenderOptions,
    view: IRect,
    scroll_x: i32,
    scroll_y: i32,
) {
    type Marker = (i32, i32, EditorOverlayKind, (i32, i32), u32);
    let mut markers: Vec<Marker> = Vec::new();
    for (row_index, row) in map.warp_rows.iter().enumerate() {
        for (tile_index, tile) in row.tiles.iter().enumerate() {
            markers.push((
                tile.x,
                row.y,
                EditorOverlayKind::Warp,
                (0, 0),
                (row_index as u32) << 8 | tile_index as u32,
            ));
        }
    }
    for (index, sign) in map.signs.iter().enumerate() {
        markers.push((
            sign.x,
            sign.y,
            EditorOverlayKind::Sign,
            (0, 0),
            index as u32,
        ));
    }
    let mut spawn_tiles: std::collections::BTreeMap<(i32, i32), Vec<usize>> =
        std::collections::BTreeMap::new();
    for (index, spawn) in map.npcs.iter().enumerate() {
        spawn_tiles
            .entry((spawn.x, spawn.y))
            .or_default()
            .push(index);
    }
    // One chest marker per chest tile, covering both EMF chest records and
    // chest tile specs without an item record.
    let mut chest_tiles: HashSet<(i32, i32)> = HashSet::new();
    for chest in &map.items {
        chest_tiles.insert((chest.x, chest.y));
    }
    for row in &map.tile_spec_rows {
        for tile in &row.tiles {
            if tile.tile_spec == 9 {
                chest_tiles.insert((tile.x, row.y));
            }
        }
    }
    let mut chest_tiles: Vec<(i32, i32)> = chest_tiles.into_iter().collect();
    chest_tiles.sort_by_key(|&(x, y)| (y, x));
    for (index, (x, y)) in chest_tiles.into_iter().enumerate() {
        markers.push((x, y, EditorOverlayKind::Chest, (0, 0), index as u32));
    }
    // One NPC spawn marker per spawn tile, drawn on the actual tile. Spawns
    // sharing the tile leaf around it (see the connector lines below).
    for ((x, y), indices) in &spawn_tiles {
        markers.push((
            *x,
            *y,
            EditorOverlayKind::Spawn,
            (0, 0),
            indices.first().copied().unwrap_or(0) as u32,
        ));
    }
    // Thin connector lines from the tile centre to each leafed spawn/item so
    // it is clear every leaf belongs to that single tile. Offsets match the
    // map hooks' leaf layout: items first after the visible spawns, then NPCs.
    let mut item_tiles: std::collections::BTreeMap<(i32, i32), Vec<usize>> =
        std::collections::BTreeMap::new();
    for (index, item) in map.items.iter().enumerate() {
        item_tiles.entry((item.x, item.y)).or_default().push(index);
    }
    let mut stack_tiles: std::collections::BTreeMap<(i32, i32), (usize, usize)> =
        std::collections::BTreeMap::new();
    for ((x, y), indices) in &spawn_tiles {
        let visible = if options.show_npcs { indices.len() } else { 0 };
        stack_tiles.entry((*x, *y)).or_insert((0, 0)).0 = visible;
    }
    if options.show_items {
        for ((x, y), indices) in &item_tiles {
            stack_tiles.entry((*x, *y)).or_insert((0, 0)).1 = indices.len();
        }
    }
    for ((x, y), (spawn_count, item_count)) in stack_tiles {
        let total = spawn_count + item_count;
        if total <= 1 {
            continue;
        }
        let origin = tile_origin(scroll_x, scroll_y, x, y);
        let center = (origin.0 + TILE_WIDTH / 2, origin.1 + TILE_HEIGHT / 2);
        let spawn_indices = if options.show_npcs {
            spawn_tiles.get(&(x, y)).map_or(&[][..], Vec::as_slice)
        } else {
            &[]
        };
        let item_indices = if options.show_items {
            item_tiles.get(&(x, y)).map_or(&[][..], Vec::as_slice)
        } else {
            &[]
        };
        for position in 0..total {
            let is_item = position >= spawn_count;
            let entry_index = if is_item {
                item_indices.get(position - spawn_count)
            } else {
                spawn_indices.get(position)
            };
            let valid = match entry_index {
                Some(index) if is_item => map.items.get(*index).is_some_and(|item| {
                    matches!(item.item, eostudio_core::record::RefValue::Key(_))
                }),
                Some(index) => map.npcs.get(*index).is_some_and(|spawn| {
                    matches!(spawn.npc, eostudio_core::record::RefValue::Key(_))
                }),
                None => false,
            };
            if !valid {
                continue;
            }
            let offset = stack_offset(position, total);
            let color = if is_item {
                [255, 236, 158]
            } else {
                [216, 255, 196]
            };
            // Ground items sit at the shifted tile centre; NPCs are anchored
            // at their feet (tile origin + (31, 40)).
            let end = if is_item {
                (center.0 + offset.0, center.1 + offset.1)
            } else {
                (origin.0 + offset.0 + 31, origin.1 + offset.1 + 40)
            };
            scene.lines.push(Line::new(center, end, color, 220));
        }
    }
    // Deterministic order: traversal order (y, x), then marker kind.
    markers.sort_by_key(|&(x, y, kind, _, order)| (y, x, kind.marker_id(), order));
    for (x, y, kind, offset, _) in markers {
        let origin = tile_origin(scroll_x, scroll_y, x, y);
        if !intersects_view(origin, TILE_WIDTH, TILE_HEIGHT, view) {
            continue;
        }
        let mut sprite = Sprite::new(
            kind.marker_ref(),
            (origin.0 + offset.0, origin.1 + offset.1),
        );
        sprite.blend = Blend::Keyed;
        scene.sprites.push(sprite);
    }
}

fn push_spec_overlay(
    scene: &mut Scene,
    grid: &VisibleGrid,
    view: IRect,
    scroll_x: i32,
    scroll_y: i32,
) {
    for gy in 0..grid.height {
        for gx in 0..grid.width {
            let x = grid.x0 + gx;
            let y = grid.y0 + gy;
            let Some(spec) = grid.spec(x, y) else {
                continue;
            };
            let origin = tile_origin(scroll_x, scroll_y, x, y);
            if !intersects_view(origin, TILE_WIDTH, TILE_HEIGHT, view) {
                continue;
            }
            scene.sprites.push(Sprite {
                src: spec_marker_ref(spec),
                src_rect: None,
                dst: origin,
                flip_x: false,
                blend: Blend::Alpha(150),
            });
        }
    }
}

fn push_iso_grid(scene: &mut Scene, map: &ProjectMap, view: IRect, scroll_x: i32, scroll_y: i32) {
    let width = map.header.width;
    let height = map.header.height;
    if width < 0 || height < 0 {
        return;
    }
    let origin = (
        scroll_x.saturating_add(VIEW_ORIGIN_X),
        scroll_y.saturating_add(VIEW_ORIGIN_Y),
    );
    let extents = Extents::new(0, TILE_WIDTH, 0, TILE_HEIGHT);
    let (x_min, x_max, y_min, y_max) = candidate_tile_bounds(view, origin, extents);
    let x0 = x_min.max(0);
    let x1 = x_max.min(width);
    let y0 = y_min.max(0);
    let y1 = y_max.min(height);
    if x0 > x1 || y0 > y1 {
        return;
    }
    const GRID_COLOR: [u8; 3] = [140, 172, 232];
    const GRID_ALPHA: u8 = 150;
    // Two edges per diamond (top-left and top-right) cover every shared edge
    // of the diamond lattice exactly once.
    for y in y0..=y1 {
        for x in x0..=x1 {
            let (ox, oy) = tile_origin(scroll_x, scroll_y, x, y);
            let top = (ox + TILE_WIDTH / 2, oy);
            let left = (ox, oy + TILE_HEIGHT / 2);
            let right = (ox + TILE_WIDTH, oy + TILE_HEIGHT / 2);
            scene
                .lines
                .push(Line::new(top, left, GRID_COLOR, GRID_ALPHA));
            scene
                .lines
                .push(Line::new(top, right, GRID_COLOR, GRID_ALPHA));
        }
    }
}

fn push_cursor(
    scene: &mut Scene,
    map: &ProjectMap,
    tile: (i32, i32),
    scroll_x: i32,
    scroll_y: i32,
) {
    if tile.0 < 0 || tile.1 < 0 || tile.0 > map.header.width || tile.1 > map.header.height {
        return;
    }
    let frame = i32::from(cursor_frame(map, tile));
    let origin = tile_origin(scroll_x, scroll_y, tile.0, tile.1);
    scene.sprites.push(Sprite {
        src: BitmapRef::new(CURSOR_GFX, CURSOR_RESOURCE),
        src_rect: Some(IRect::new(
            CURSOR_FRAME_WIDTH * frame,
            0,
            CURSOR_FRAME_WIDTH,
            CURSOR_FRAME_HEIGHT,
        )),
        dst: origin,
        flip_x: false,
        blend: Blend::Keyed,
    });
}
