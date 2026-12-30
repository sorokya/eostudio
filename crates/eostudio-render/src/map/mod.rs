//! Map scene builder (M4 R2), following `docs/rendering/map.md`.
//!
//! Builds an ordered [`Scene`] in the 0.3.29K client's exact draw order
//! (`docs/rendering/map.md` §4; `../eo-verity/client/game-0.3.29k/TMainForm.cpp:1500-2389`):
//! clear colour, ground pass (including the fill tile and animated ground),
//! shadow pass, the row/diagonal pass with per-cell sub-draws, overlay2,
//! post-map hooks and optional editor marker sprites.
//!
//! Coordinates in the scene are client view-space pixels (`map.md` §2.2).
//! [`tile_to_view`] and [`view_to_tile`] expose the projection and its
//! diamond-footprint inverse for the editor. Every layer's library, offsets,
//! anchor, animation rule and pass come from the project's map schema.

mod markers;
pub mod projection;
mod spec;
mod warps;

pub use markers::{
    FITTED_MARKER_BASE, GROUP_VISIBLE_LIMIT, fit_within, fitted_marker_image, group_marker_sprite,
    is_fitted_marker, marker_group_box, marker_sprite, scale_nearest, stack_offset, stack_offsets,
};
pub use spec::{
    BUILTIN_SYMBOLS, ChairFacing, SpecGlyph, SpecStyle, is_builtin_symbol, spec_bitmap, spec_name,
    spec_style, symbol_bitmap,
};
pub use warps::{
    WARP_FILL_LOCAL_MARKER, WARP_FILL_OTHER_MARKER, WARP_HIGHLIGHT_FADED_ALPHA,
    WARP_HIGHLIGHT_FILL_ALPHA, WARP_HIGHLIGHT_LOCAL_COLOR, WARP_HIGHLIGHT_OTHER_COLOR,
    WARP_HIGHLIGHT_OUTLINE_MARKER, WARP_HIGHLIGHT_POINTED_ALPHA, WARP_HIGHLIGHT_WEAK_ALPHA,
    WARP_INVALID_COLOR, WARP_INVALID_MARKER, WARP_LANDING_OUTLINE_MARKER, WARP_LOCAL_COLOR,
    WARP_LOCAL_MARKER, WARP_OTHER_COLOR, WARP_OTHER_MARKER, WarpEntry, WarpGroup, WarpGroups,
    WarpHighlight, WarpMarkerKind, WarpPointKind, warp_marker_ref,
};

#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, HashMap};

use eostudio_core::map_model::{
    MapDocument, entity_coord, entity_layer_by_role, entity_layer_records, enum_value_i32,
    layer_fill_tile, map_height, map_width, spec_attr_int, spec_grid, spec_i32_at,
};
use eostudio_core::record::Record;
use eostudio_core::schema::{Anchor, AnimationRule, DrawPass, GraphicLayerDef, Schema};

use crate::actors::Direction;
use crate::clock::Clock;
use crate::types::{BitmapRef, BitmapSource, Blend, IRect, Line, Scene, Sprite};

pub use projection::{
    TILE_HEIGHT, TILE_WIDTH, VIEW_ORIGIN_X, VIEW_ORIGIN_Y, default_view_center, map_view_origin,
    tile_diamond_contains, tile_to_view, view_scroll_offset, view_to_tile,
};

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

/// Alpha of the tile-spec overlay and its preview, light enough to keep the
/// map art readable when Specs is on by default.
pub const SPEC_OVERLAY_ALPHA: u8 = 96;
/// Default opacity percentages for the map editor's overlay sliders.
pub const SPEC_OPACITY_DEFAULT: u8 = 35;
pub const MARKER_OPACITY_DEFAULT: u8 = 70;
/// Range of the opacity sliders, in percent.
pub const OPACITY_MIN: u8 = 10;
pub const OPACITY_MAX: u8 = 100;

/// Converts an opacity percentage to the 0..=255 alpha used by blends.
pub fn opacity_to_alpha(percent: u8) -> u8 {
    let percent = u32::from(percent.clamp(OPACITY_MIN, OPACITY_MAX));
    ((percent * 255 + 50) / 100) as u8
}

/// Effective spec-layer opacity: somewhat stronger while Specs is the active
/// layer, while still following the slider.
pub fn effective_spec_opacity(percent: u8, specs_active: bool) -> u8 {
    let percent = percent.clamp(OPACITY_MIN, OPACITY_MAX);
    if specs_active {
        (percent + percent / 3).min(OPACITY_MAX)
    } else {
        percent
    }
}

/// Applies the Markers opacity percentage to a sprite blend.
pub fn marker_blend(blend: Blend, opacity: u8) -> Blend {
    let opacity = opacity.clamp(OPACITY_MIN, OPACITY_MAX);
    if opacity >= OPACITY_MAX {
        return blend;
    }
    let alpha = opacity_to_alpha(opacity);
    match blend {
        Blend::Alpha(base) => {
            Blend::Alpha(((u16::from(base) * u16::from(alpha) / 255).max(1)) as u8)
        }
        _ => Blend::Alpha(alpha),
    }
}

/// Resource id base for synthetic tile-spec overlay bitmaps inside
/// [`EDITOR_MARKER_GFX`] (`200 + spec value`).
pub const SPEC_MARKER_BASE: u32 = 200;
/// Resource id base for synthetic stack count badges (`1000 + count`).
pub const STACK_BADGE_BASE: u32 = 1000;
/// Synthetic marker id for the background-coloured tile previewing the
/// Ground layer's blank (explicit 0, no ground) palette tile.
pub const BLANK_PREVIEW_MARKER: u32 = 3;
/// First synthetic resource id for custom object-layer markers (one per
/// `[[map.entity_layers]]` index: `ENTITY_MARKER_BASE + index`).
pub const ENTITY_MARKER_BASE: u32 = 4000;
/// Above this many entries on a tile, some members are hidden and the stack
/// gets a count badge.
pub const STACK_BADGE_THRESHOLD: usize = GROUP_VISIBLE_LIMIT;

/// Row-pass draw order where the client's actor hooks (players, NPCs, map
/// effects) run between the early row layers (top/objects) and the later ones
/// (`TMainForm.cpp:1738-2238`). Schema orders place the early layers at 10-20
/// and the late layers at 30-60.
const ENTITY_HOOK_ORDER: i64 = 25;

/// Synthetic bitmap reference for one tile spec's coloured diamond and glyph.
pub fn spec_marker_ref(value: i32) -> BitmapRef {
    let id = SPEC_MARKER_BASE + u32::try_from(value.max(0)).unwrap_or(0);
    BitmapRef::new(EDITOR_MARKER_GFX, id)
}

/// Synthetic bitmap reference for the background-coloured blank Ground tile
/// preview (a 64x32 diamond filled with the map background colour).
pub fn blank_preview_ref() -> BitmapRef {
    BitmapRef::new(EDITOR_MARKER_GFX, BLANK_PREVIEW_MARKER)
}

/// Synthetic bitmap reference for a stack count badge (shown above
/// [`STACK_BADGE_THRESHOLD`] entries).
pub fn stack_badge_ref(count: usize) -> BitmapRef {
    let count = count.clamp(1, 999) as u32;
    BitmapRef::new(EDITOR_MARKER_GFX, STACK_BADGE_BASE + count)
}

/// First synthetic resource id for walkability tint diamonds inside
/// [`EDITOR_MARKER_GFX`].
pub const WALKABILITY_MARKER_BASE: u32 = 3000;
/// Synthetic resource ids for the three walkability overlay categories.
pub const WALKABILITY_BLOCKED_MARKER: u32 = WALKABILITY_MARKER_BASE;
pub const WALKABILITY_NPCS_BLOCKED_MARKER: u32 = WALKABILITY_MARKER_BASE + 1;
pub const WALKABILITY_UNREACHABLE_MARKER: u32 = WALKABILITY_MARKER_BASE + 2;
/// Alpha of the walkability tint overlay (keeps the map readable).
pub const WALKABILITY_OVERLAY_ALPHA: u8 = 112;

/// The three walkability overlay categories shown by the map editor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WalkabilityKind {
    Blocked,
    NpcsBlocked,
    Unreachable,
}

impl WalkabilityKind {
    pub const ALL: [WalkabilityKind; 3] = [
        WalkabilityKind::Blocked,
        WalkabilityKind::NpcsBlocked,
        WalkabilityKind::Unreachable,
    ];

    pub const fn marker_ref(self) -> BitmapRef {
        let id = match self {
            Self::Blocked => WALKABILITY_BLOCKED_MARKER,
            Self::NpcsBlocked => WALKABILITY_NPCS_BLOCKED_MARKER,
            Self::Unreachable => WALKABILITY_UNREACHABLE_MARKER,
        };
        BitmapRef::new(EDITOR_MARKER_GFX, id)
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Blocked => "Blocked",
            Self::NpcsBlocked => "NPCs blocked",
            Self::Unreachable => "Unreachable",
        }
    }

    pub const fn color(self) -> [u8; 3] {
        match self {
            Self::Blocked => [0xd8, 0x3a, 0x3a],
            Self::NpcsBlocked => [0xe6, 0xa0, 0x20],
            Self::Unreachable => [0x3a, 0x78, 0xe0],
        }
    }
}

/// Precomputed walkability tint cells passed to the scene builder.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WalkabilityOverlay {
    pub cells: Vec<((i32, i32), WalkabilityKind)>,
}

/// Cursor frame chosen by the client for `tile` (`TMainForm.cpp:1636-1649`):
/// frame 2 when a ground item is present, else frame 1 when the tile has a
/// cursor-marked tile spec or an NPC spawn, else frame 0.
pub fn cursor_frame(map: &MapDocument, schema: &Schema, tile: (i32, i32)) -> u8 {
    let has_item = !entity_records_at(map, schema, "item_spawn", tile).is_empty();
    if has_item {
        return 2;
    }
    let has_spec = spec_i32_at(map, schema, tile.0, tile.1)
        .and_then(|value| spec_attr_int(schema, value, "cursor"))
        .is_some_and(|value| value != 0);
    let has_npc = !entity_records_at(map, schema, "npc_spawn", tile).is_empty();
    if has_spec || has_npc { 1 } else { 0 }
}

fn entity_records_at<'a>(
    map: &'a MapDocument,
    schema: &Schema,
    role: &str,
    tile: (i32, i32),
) -> Vec<&'a Record> {
    let Some(layer) = entity_layer_by_role(schema, role) else {
        return Vec::new();
    };
    entity_layer_records(map, &layer.key)
        .iter()
        .filter(|record| entity_coord(&layer.fields, record) == Some(tile))
        .collect()
}

/// Kinds of synthetic editor overlay markers (warp and sign tiles). Item and
/// NPC spawn markers draw the real entity graph: singles at full game scale,
/// stacks fanned out and scaled down (see [`group_marker_sprite`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EditorOverlayKind {
    Warp,
    Sign,
}

impl EditorOverlayKind {
    /// Resource id inside [`EDITOR_MARKER_GFX`] identifying this marker kind.
    pub const fn marker_id(self) -> u32 {
        match self {
            Self::Warp => WARP_LOCAL_MARKER,
            Self::Sign => 2,
        }
    }

    /// The synthetic [`BitmapRef`] placed in the scene for this marker.
    pub const fn marker_ref(self) -> BitmapRef {
        BitmapRef::new(EDITOR_MARKER_GFX, self.marker_id())
    }
}

/// Default alpha for the map editor cursor preview (D35). At `255` a preview
/// renders exactly like the placed result.
pub const PREVIEW_ALPHA: u8 = 160;

/// Blends a preview sprite: alpha `255` keeps the placed blend so previews at
/// full alpha are pixel-identical to the placed render.
pub fn preview_blend(blend: Blend, alpha: u8) -> Blend {
    if alpha == 255 {
        blend
    } else {
        Blend::Alpha(alpha)
    }
}

/// Which entity sprite a cursor preview draws (D35).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PreviewEntityKind {
    Npc,
    Item,
}

/// One graphic-layer cell of the cursor preview (D35).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewGraphic {
    /// Index into the schema's `graphic_layers`.
    pub layer: usize,
    /// Stored tile coordinate.
    pub tile: (i32, i32),
    /// Stored graphic value to place. `0` previews Ground's blank override
    /// as a background-coloured tile over the cell.
    pub graphic: i32,
}

/// One grid-layer cell of the cursor preview (the spec marker).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewGrid {
    pub tile: (i32, i32),
    /// Stored enum value (spec id).
    pub value: i32,
}

/// One entity-layer marker cell of the cursor preview (warp/sign).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewMarker {
    pub tile: (i32, i32),
    pub kind: EditorOverlayKind,
    /// Warp marker kind; `None` uses the kind's default marker.
    pub warp_kind: Option<WarpMarkerKind>,
}

/// One NPC or item spawn sprite of the cursor preview, including its stack
/// leaf offset.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewEntity {
    pub tile: (i32, i32),
    pub kind: PreviewEntityKind,
    pub graphic: i64,
    pub amount: i64,
    pub is_gold: bool,
    pub offset: (i32, i32),
    /// Facing direction for an NPC preview (static NPC spawns use the time
    /// field as direction, eo-verity server/src/game/Npccontrol.cpp:88-94).
    pub direction: Direction,
}

/// Cursor preview overlay built by the map editor (D35) and drawn by
/// [`map_scene`] in the same passes and with the same placement code as the
/// placed result.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MapPreview {
    pub alpha: u8,
    pub graphics: Vec<PreviewGraphic>,
    pub grid: Vec<PreviewGrid>,
    pub markers: Vec<PreviewMarker>,
    pub entities: Vec<PreviewEntity>,
    /// Empty client cursor tiles shown by the Eraser.
    pub cursors: Vec<(i32, i32)>,
}

/// Options for [`map_scene`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapRenderOptions {
    /// Per-layer visibility, indexed by the schema's `graphic_layers` order.
    /// A missing entry defaults to visible.
    pub layers: Vec<bool>,
    pub show_editor_overlays: bool,
    pub animate: bool,
    pub center: Option<(i32, i32)>,
    pub trap_reveal_timer: i32,
    pub show_specs: bool,
    pub show_iso_grid: bool,
    pub cursor_tile: Option<(i32, i32)>,
    pub show_npcs: bool,
    pub show_items: bool,
    /// Cursor preview overlay (D35), drawn with the placed render's placement
    /// code at the layer's pass.
    pub preview: Option<MapPreview>,
    /// Schema entity layer keys hidden while rendering. The spatial index
    /// omits their records instead of cloning the whole map.
    pub hidden_entity_layers: Vec<String>,
    /// Walkability tint overlay, when the View toggle is on.
    pub walkability: Option<std::sync::Arc<WalkabilityOverlay>>,
    /// Grouped warps of this map (cached per map revision by the app).
    pub warp_groups: Option<std::sync::Arc<WarpGroups>>,
    /// Whether the Warps layer is visible in the editor overlay.
    pub warp_visible: bool,
    /// Highlighted warp groups (pointing, picked group or brush destination).
    pub warp_highlight: Option<WarpHighlight>,
    /// Moved local landing tiles shown as a preview during a landing drag.
    pub warp_landing_preview: Vec<(i32, i32)>,
    /// Tile-spec overlay opacity percentage (10..=100).
    pub spec_opacity: u8,
    /// Warp, sign and spawn marker opacity percentage (10..=100).
    pub marker_opacity: u8,
}

impl Default for MapRenderOptions {
    fn default() -> Self {
        Self {
            layers: Vec::new(),
            show_editor_overlays: false,
            animate: true,
            center: None,
            trap_reveal_timer: 0,
            show_specs: false,
            show_iso_grid: false,
            cursor_tile: None,
            show_npcs: true,
            show_items: true,
            preview: None,
            hidden_entity_layers: Vec::new(),
            walkability: None,
            warp_groups: None,
            warp_visible: true,
            warp_highlight: None,
            warp_landing_preview: Vec::new(),
            spec_opacity: SPEC_OPACITY_DEFAULT,
            marker_opacity: MARKER_OPACITY_DEFAULT,
        }
    }
}

impl MapRenderOptions {
    /// Whether graphic layer `index` is visible (missing entries are visible).
    pub fn layer_visible(&self, index: usize) -> bool {
        self.layers.get(index).copied().unwrap_or(true)
    }

    /// Builder helper: hide or show one graphic layer by schema order.
    pub fn with_layer(mut self, layer: usize, visible: bool) -> Self {
        if self.layers.len() <= layer {
            self.layers.resize(layer + 1, true);
        }
        self.layers[layer] = visible;
        self
    }

    pub fn with_center(mut self, x: i32, y: i32) -> Self {
        self.center = Some((x, y));
        self
    }

    pub fn with_animation(mut self, animate: bool) -> Self {
        self.animate = animate;
        self
    }

    pub fn with_editor_overlays(mut self, show: bool) -> Self {
        self.show_editor_overlays = show;
        self
    }

    pub fn with_specs(mut self, show: bool) -> Self {
        self.show_specs = show;
        self
    }

    pub fn with_iso_grid(mut self, show: bool) -> Self {
        self.show_iso_grid = show;
        self
    }

    pub fn with_cursor(mut self, tile: Option<(i32, i32)>) -> Self {
        self.cursor_tile = tile;
        self
    }

    pub fn with_preview(mut self, preview: Option<MapPreview>) -> Self {
        self.preview = preview;
        self
    }

    pub fn with_hidden_entity_layers(mut self, hidden: Vec<String>) -> Self {
        self.hidden_entity_layers = hidden;
        self
    }

    pub fn with_walkability(mut self, overlay: Option<std::sync::Arc<WalkabilityOverlay>>) -> Self {
        self.walkability = overlay;
        self
    }

    pub fn with_warp_groups(mut self, groups: Option<std::sync::Arc<WarpGroups>>) -> Self {
        self.warp_groups = groups;
        self
    }

    pub fn with_warp_visible(mut self, visible: bool) -> Self {
        self.warp_visible = visible;
        self
    }

    pub fn with_warp_highlight(mut self, highlight: Option<WarpHighlight>) -> Self {
        self.warp_highlight = highlight;
        self
    }

    pub fn with_opacity(mut self, specs: u8, markers: u8) -> Self {
        self.spec_opacity = specs.clamp(OPACITY_MIN, OPACITY_MAX);
        self.marker_opacity = markers.clamp(OPACITY_MIN, OPACITY_MAX);
        self
    }
}

/// Insertion hooks for the entities the client draws inside the row pass
/// (`docs/rendering/map.md` §4.2).
pub trait MapHooks {
    fn ground_items(&mut self, _tile: (i32, i32), _anchor: (i32, i32), _scene: &mut Scene) {}
    fn players(&mut self, _tile: (i32, i32), _anchor: (i32, i32), _scene: &mut Scene) {}
    fn npcs(&mut self, _tile: (i32, i32), _anchor: (i32, i32), _scene: &mut Scene) {}
    fn map_effects(&mut self, _tile: (i32, i32), _anchor: (i32, i32), _scene: &mut Scene) {}
    fn has_player_at(&self, _tile: (i32, i32)) -> bool {
        false
    }
    /// Called for each visible map graphic layer cell before its normal
    /// sprite is drawn. Returning `true` tells the renderer the hook drew
    /// that cell itself (for a live client preview replacing the map cell).
    fn cell_override(
        &mut self,
        _layer_index: usize,
        _layer: &GraphicLayerDef,
        _tile: (i32, i32),
        _origin: (i32, i32),
        _scene: &mut Scene,
    ) -> bool {
        false
    }
    fn post_map(&mut self, _scene: &mut Scene) {}
}

struct SizeCache<'a> {
    source: &'a dyn BitmapSource,
    sizes: &'a mut HashMap<BitmapRef, Option<(u32, u32)>>,
}

impl<'a> SizeCache<'a> {
    fn new(
        source: &'a dyn BitmapSource,
        sizes: &'a mut HashMap<BitmapRef, Option<(u32, u32)>>,
    ) -> Self {
        Self { source, sizes }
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

    fn shift(&self, dx: i32, dy: i32) -> Self {
        Self {
            min_x: self.min_x + dx,
            max_x: self.max_x + dx,
            min_y: self.min_y + dy,
            max_y: self.max_y + dy,
        }
    }
}

impl Default for Extents {
    fn default() -> Self {
        Self::new(0, TILE_WIDTH, 0, TILE_HEIGHT)
    }
}

fn dim(u32_value: u32) -> i32 {
    i32::try_from(u32_value).unwrap_or(i32::MAX)
}

fn layer_gfx_number(layer: &GraphicLayerDef) -> Option<u16> {
    let digits = layer.gfx.strip_prefix("gfx")?;
    digits.parse().ok()
}

/// Resource id from a stored EMF graphic value using the layer's schema
/// library and `resource_offset` (`docs/rendering/map.md` §1.1).
fn graphic_ref(layer: &GraphicLayerDef, graphic: i32) -> Option<BitmapRef> {
    if graphic < 1 {
        return None;
    }
    let gfx = layer_gfx_number(layer)?;
    let id = graphic.checked_add(layer.resource_offset)?;
    let id = u32::try_from(id).ok()?;
    Some(BitmapRef::new(gfx, id))
}

/// Destination top-left pixel of a layer sprite for a tile origin.
fn layer_dst(layer: &GraphicLayerDef, origin: (i32, i32), width: i32, height: i32) -> (i32, i32) {
    match layer.anchor {
        Anchor::TopLeft => (origin.0 + layer.offset_x, origin.1 + layer.offset_y),
        Anchor::BottomCenter => (
            origin.0 + layer.offset_x - width / 2,
            origin.1 + layer.offset_y - height,
        ),
        Anchor::BottomLeft => (
            origin.0 + layer.offset_x,
            origin.1 + layer.offset_y - height,
        ),
    }
}

/// Bounding box of a layer sprite relative to the tile origin it is drawn at.
fn layer_extents(layer: &GraphicLayerDef, width: i32, height: i32) -> Extents {
    match layer.anchor {
        Anchor::TopLeft => Extents::new(
            layer.offset_x,
            layer.offset_x + width,
            layer.offset_y,
            layer.offset_y + height,
        ),
        Anchor::BottomCenter => {
            let x = layer.offset_x - width / 2;
            Extents::new(x, x + width, layer.offset_y - height, layer.offset_y)
        }
        Anchor::BottomLeft => Extents::new(
            layer.offset_x,
            layer.offset_x + width,
            layer.offset_y - height,
            layer.offset_y,
        ),
    }
}

/// Bounding box relative to the stored tile origin, accounting for layers
/// drawn while visiting a neighbouring cell (`cell_offset_y`).
fn layer_extents_stored(layer: &GraphicLayerDef, width: i32, height: i32) -> Extents {
    let box_ = layer_extents(layer, width, height);
    if layer.cell_offset_y == 0 {
        box_
    } else {
        // Stored tile (x, y) is drawn while visiting cell (x, y - dy).
        box_.shift(32 * layer.cell_offset_y, -16 * layer.cell_offset_y)
    }
}

#[derive(Debug, Clone, Default)]
struct TileRecords {
    rows: BTreeMap<i32, Vec<(i32, usize)>>,
}

impl TileRecords {
    fn insert(&mut self, tile: (i32, i32), record_index: usize) {
        self.rows
            .entry(tile.1)
            .or_default()
            .push((tile.0, record_index));
    }

    fn sort(&mut self) {
        for row in self.rows.values_mut() {
            row.sort_unstable();
        }
    }

    fn at(&self, tile: (i32, i32)) -> &[(i32, usize)] {
        let Some(row) = self.rows.get(&tile.1) else {
            return &[];
        };
        let start = row.partition_point(|&(x, _)| x < tile.0);
        let len = row[start..]
            .iter()
            .take_while(|&&(x, _)| x == tile.0)
            .count();
        &row[start..start + len]
    }

    fn for_each_in(
        &self,
        x0: i32,
        x1: i32,
        y0: i32,
        y1: i32,
        mut visit: impl FnMut((i32, i32), usize),
    ) {
        if x0 > x1 || y0 > y1 {
            return;
        }
        for (&y, row) in self.rows.range(y0..=y1) {
            let start = row.partition_point(|&(x, _)| x < x0);
            for &(x, index) in &row[start..] {
                if x > x1 {
                    break;
                }
                visit((x, y), index);
            }
        }
    }
}

/// A precomputed spatial index of one map's drawable overlay data. Building it
/// scans the map once; each scene build then only visits tiles inside the view.
#[derive(Debug, Clone, Default)]
pub struct MapSpatialIndex {
    prepared: bool,
    extents: Extents,
    warps: TileRecords,
    signs: TileRecords,
    spawns: TileRecords,
    items: TileRecords,
}

impl MapSpatialIndex {
    fn role_records(&self, role: &str) -> &TileRecords {
        match role {
            "warp" => &self.warps,
            "sign" => &self.signs,
            "npc_spawn" => &self.spawns,
            "item_spawn" => &self.items,
            _ => &EMPTY_TILE_RECORDS,
        }
    }

    /// Indices of `role`'s records at `tile`, in record order.
    pub fn entity_indices_at(
        &self,
        role: &str,
        tile: (i32, i32),
    ) -> impl Iterator<Item = usize> + '_ {
        self.role_records(role)
            .at(tile)
            .iter()
            .map(|&(_, index)| index)
    }

    /// Number of `role`'s records at `tile`.
    pub fn entity_count_at(&self, role: &str, tile: (i32, i32)) -> usize {
        self.role_records(role).at(tile).len()
    }
}

static EMPTY_TILE_RECORDS: TileRecords = TileRecords {
    rows: BTreeMap::new(),
};

/// Per-map scene-build cache: the spatial index (map extents and visible
/// overlay queries). The map document keeps one and invalidates it when map
/// data changes, so panning does not rescan the whole map on every mouse move.
#[derive(Debug, Default)]
pub struct MapSceneCache {
    index: MapSpatialIndex,
}

impl MapSceneCache {
    pub fn new() -> Self {
        Self::default()
    }

    /// Clears the map-dependent index after a map edit.
    pub fn invalidate(&mut self) {
        self.index = MapSpatialIndex::default();
    }

    /// Rebuilds the index once for this map and schema. Repeated calls are
    /// nearly free because an already prepared index is reused.
    pub fn prepare(&mut self, map: &MapDocument, schema: &Schema, source: &dyn BitmapSource) {
        self.prepare_with_hidden(map, schema, source, &[]);
    }

    /// Like [`Self::prepare`], skipping entity layers named in `hidden` so
    /// hiding a layer masks its records without cloning the map.
    pub fn prepare_with_hidden(
        &mut self,
        map: &MapDocument,
        schema: &Schema,
        source: &dyn BitmapSource,
        hidden: &[String],
    ) {
        if self.index.prepared {
            return;
        }
        let hidden_role = |role: &str| {
            entity_layer_by_role(schema, role)
                .is_some_and(|layer| hidden.iter().any(|key| key == &layer.key))
        };
        let mut bitmap_sizes = HashMap::new();
        let extents = {
            let mut sizes = SizeCache::new(source, &mut bitmap_sizes);
            map_extents(map, schema, &mut sizes)
        };
        let mut warps = TileRecords::default();
        if !hidden_role("warp")
            && let Some(layer) = entity_layer_by_role(schema, "warp")
        {
            for (index, record) in entity_layer_records(map, &layer.key).iter().enumerate() {
                if let Some(tile) = entity_coord(&layer.fields, record) {
                    warps.insert(tile, index);
                }
            }
        }
        let mut signs = TileRecords::default();
        if !hidden_role("sign")
            && let Some(layer) = entity_layer_by_role(schema, "sign")
        {
            for (index, record) in entity_layer_records(map, &layer.key).iter().enumerate() {
                if let Some(tile) = entity_coord(&layer.fields, record) {
                    signs.insert(tile, index);
                }
            }
        }
        let mut spawns = TileRecords::default();
        if !hidden_role("npc_spawn")
            && let Some(layer) = entity_layer_by_role(schema, "npc_spawn")
        {
            for (index, record) in entity_layer_records(map, &layer.key).iter().enumerate() {
                if let Some(tile) = entity_coord(&layer.fields, record) {
                    spawns.insert(tile, index);
                }
            }
        }
        let mut items = TileRecords::default();
        if !hidden_role("item_spawn")
            && let Some(layer) = entity_layer_by_role(schema, "item_spawn")
        {
            for (index, record) in entity_layer_records(map, &layer.key).iter().enumerate() {
                if let Some(tile) = entity_coord(&layer.fields, record) {
                    items.insert(tile, index);
                }
            }
        }
        warps.sort();
        signs.sort();
        spawns.sort();
        items.sort();
        self.index = MapSpatialIndex {
            prepared: true,
            extents,
            warps,
            signs,
            spawns,
            items,
        };
    }

    /// The prepared spatial index.
    pub fn index(&self) -> &MapSpatialIndex {
        &self.index
    }
}

fn map_extents(map: &MapDocument, schema: &Schema, sizes: &mut SizeCache) -> Extents {
    let width = map_width(map, schema);
    let height = map_height(map, schema);
    let mut extents = Extents::new(0, TILE_WIDTH, 0, TILE_HEIGHT);
    let Some(map_schema) = &schema.map else {
        return extents;
    };
    for (index, def) in map_schema.graphic_layers.iter().enumerate() {
        let fill = layer_fill_tile(map, def);
        if fill >= 1
            && width >= 0
            && height >= 0
            && let Some(reference) = graphic_ref(def, fill)
            && let Some((w, h)) = sizes.size(reference)
        {
            let box_ = layer_extents(def, dim(w), dim(h));
            extents.add(box_.min_x, box_.max_x, box_.min_y, box_.max_y);
        }
        let Some(layer) = map.graphic_layers.get(&def.key) else {
            continue;
        };
        let _ = index;
        for row in &layer.rows {
            if row.y < 0 || row.y > height {
                continue;
            }
            for tile in &row.tiles {
                if tile.x < 0 || tile.x > width {
                    continue;
                }
                let Some(reference) = graphic_ref(def, tile.graphic) else {
                    continue;
                };
                let Some((w, h)) = sizes.size(reference) else {
                    continue;
                };
                let box_ = layer_extents_stored(def, dim(w), dim(h));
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
    layer_count: usize,
    layers: Vec<Vec<i32>>,
    specs: Vec<i32>,
}

impl VisibleGrid {
    fn build(map: &MapDocument, schema: &Schema, x0: i32, x1: i32, y0: i32, y1: i32) -> Self {
        let width = (i64::from(x1) - i64::from(x0) + 1).clamp(0, i64::from(i32::MAX)) as i32;
        let height = (i64::from(y1) - i64::from(y0) + 1).clamp(0, i64::from(i32::MAX)) as i32;
        let len = width as usize * height as usize;
        let definitions: &[GraphicLayerDef] = schema
            .map
            .as_ref()
            .map(|map| map.graphic_layers.as_slice())
            .unwrap_or(&[]);
        let layer_count = definitions.len();
        let mut layers: Vec<Vec<i32>> = (0..layer_count).map(|_| vec![0; len]).collect();
        for (index, def) in definitions.iter().enumerate() {
            let fill = layer_fill_tile(map, def);
            if fill != 0 {
                layers[index].fill(fill);
            }
            let Some(layer) = map.graphic_layers.get(&def.key) else {
                continue;
            };
            if width == 0 || height == 0 {
                continue;
            }
            // Rows and tiles are stored in canonical y/x order (DESIGN.md D8).
            let row_start = layer.rows.partition_point(|row| row.y < y0);
            for row in layer.rows[row_start..].iter().take_while(|row| row.y <= y1) {
                let gy = (row.y - y0) as usize;
                let tile_start = row.tiles.partition_point(|tile| tile.x < x0);
                for tile in row.tiles[tile_start..]
                    .iter()
                    .take_while(|tile| tile.x <= x1)
                {
                    let gx = (tile.x - x0) as usize;
                    layers[index][gy * width as usize + gx] = tile.graphic;
                }
            }
        }
        let mut specs = vec![-1; len];
        if width > 0
            && height > 0
            && let Some((grid_def, grid)) = spec_grid(map, schema)
        {
            let row_start = grid.rows.partition_point(|row| row.y < y0);
            for row in grid.rows[row_start..].iter().take_while(|row| row.y <= y1) {
                let gy = (row.y - y0) as usize;
                let tile_start = row.tiles.partition_point(|tile| tile.x < x0);
                for tile in row.tiles[tile_start..]
                    .iter()
                    .take_while(|tile| tile.x <= x1)
                {
                    let gx = (tile.x - x0) as usize;
                    specs[gy * width as usize + gx] =
                        enum_value_i32(schema, &grid_def.enum_name, &tile.value);
                }
            }
        }
        Self {
            x0,
            y0,
            width,
            height,
            layer_count,
            layers,
            specs,
        }
    }

    fn layer(&self, layer: usize, x: i32, y: i32) -> i32 {
        let gx = x - self.x0;
        let gy = y - self.y0;
        if gx < 0 || gy < 0 || gx >= self.width || gy >= self.height || layer >= self.layer_count {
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

fn candidate_tile_bounds(
    view: IRect,
    origin: (i32, i32),
    extents: Extents,
) -> (i32, i32, i32, i32) {
    let view_left = i64::from(view.x);
    let view_top = i64::from(view.y);
    let view_right = view_left + i64::from(view.width);
    let view_bottom = view_top + i64::from(view.height);
    let u_min = view_left - i64::from(extents.max_x) + 1;
    let u_max = view_right - i64::from(extents.min_x) - 1;
    let v_min = view_top - i64::from(extents.max_y) + 1;
    let v_max = view_bottom - i64::from(extents.min_y) - 1;
    let ox = i64::from(origin.0);
    let oy = i64::from(origin.1);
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

fn tile_src_rect(layer: &GraphicLayerDef, width: u32, height: u32, frame: u8) -> Option<IRect> {
    if layer.animation == AnimationRule::None {
        return None;
    }
    // `GetFrameRect`: split a sheet wider than the threshold into
    // `animation_frames` equal column frames (`Gfx_tile.cpp:33-53`,
    // `Gfx_wall.cpp:33-53`; `map.md` §6.1).
    if width > layer.animation_threshold {
        let frames = u32::from(layer.animation_frames.max(1));
        let frame_width = (width / frames) as i32;
        let frame_height = dim(height);
        if frame_width > 0 && frame_height > 0 {
            let frame = u32::from(frame % layer.animation_frames.max(1));
            return Some(IRect::new(
                frame_width * frame as i32,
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
    layer: &GraphicLayerDef,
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

fn spec_hidden_tile(
    schema: &Schema,
    grid: &VisibleGrid,
    options: &MapRenderOptions,
    hooks: &dyn MapHooks,
    tile: (i32, i32),
) -> bool {
    let Some(spec) = grid.spec(tile.0, tile.1) else {
        return false;
    };
    let trap = spec_attr_int(schema, spec, "trap").is_some_and(|value| value != 0);
    let hidden = spec_attr_int(schema, spec, "hidden").is_some_and(|value| value != 0);
    (trap && options.trap_reveal_timer < 1) || (hidden && !hooks.has_player_at(tile))
}

fn layer_blend(layer: &GraphicLayerDef) -> Blend {
    if layer.blend_alpha == 0 {
        Blend::Keyed
    } else {
        Blend::Alpha(layer.blend_alpha)
    }
}

fn frame_for_layer(layer: &GraphicLayerDef, animate: bool, clock: &Clock, bitmap_w: u32) -> u8 {
    if !animate || layer.animation == AnimationRule::None {
        0
    } else if bitmap_w >= layer.animation_threshold {
        clock.map_tile_frame()
    } else {
        0
    }
}

#[allow(clippy::too_many_arguments)]
fn push_preview_graphic(
    scene: &mut Scene,
    view: IRect,
    sizes: &mut SizeCache,
    layer: &GraphicLayerDef,
    graphic: i32,
    origin: (i32, i32),
    alpha: u8,
    animate: bool,
    clock: &Clock,
) {
    let Some(reference) = graphic_ref(layer, graphic) else {
        return;
    };
    let Some((bitmap_w, bitmap_h)) = sizes.size(reference) else {
        return;
    };
    let frame = frame_for_layer(layer, animate, clock, bitmap_w);
    let src_rect = tile_src_rect(layer, bitmap_w, bitmap_h, frame);
    let dst = layer_dst(layer, origin, dim(bitmap_w), dim(bitmap_h));
    push_layer_sprite(
        scene,
        view,
        sizes,
        layer,
        graphic,
        dst,
        src_rect,
        preview_blend(layer_blend(layer), alpha),
    );
}

/// Pushes one preview cell: a stored graphic sprite, or for Ground's blank
/// override (explicit 0) an opaque-in-the-end background-coloured tile.
#[allow(clippy::too_many_arguments)]
fn push_preview_cell(
    scene: &mut Scene,
    view: IRect,
    sizes: &mut SizeCache,
    layer: &GraphicLayerDef,
    graphic: i32,
    origin: (i32, i32),
    alpha: u8,
    animate: bool,
    clock: &Clock,
) {
    if graphic == 0 {
        if layer.fill_field.is_none() {
            return;
        }
        let dst = layer_dst(layer, origin, TILE_WIDTH, TILE_HEIGHT);
        if !intersects_view(dst, TILE_WIDTH, TILE_HEIGHT, view) {
            return;
        }
        let mut sprite = Sprite::new(blank_preview_ref(), dst);
        sprite.blend = preview_blend(Blend::Keyed, alpha);
        scene.sprites.push(sprite);
    } else if graphic >= 1 {
        push_preview_graphic(
            scene, view, sizes, layer, graphic, origin, alpha, animate, clock,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn push_preview_overlays(
    scene: &mut Scene,
    preview: &MapPreview,
    view: IRect,
    scroll_x: i32,
    scroll_y: i32,
    spec_opacity: u8,
    marker_opacity: u8,
) {
    for cell in &preview.grid {
        let origin = tile_origin(scroll_x, scroll_y, cell.tile.0, cell.tile.1);
        if !intersects_view(origin, TILE_WIDTH, TILE_HEIGHT, view) {
            continue;
        }
        scene.sprites.push(Sprite {
            src: spec_marker_ref(cell.value),
            src_rect: None,
            dst: origin,
            flip_x: false,
            blend: preview_blend(Blend::Alpha(opacity_to_alpha(spec_opacity)), preview.alpha),
        });
    }
    for marker in &preview.markers {
        let origin = tile_origin(scroll_x, scroll_y, marker.tile.0, marker.tile.1);
        if !intersects_view(origin, TILE_WIDTH, TILE_HEIGHT, view) {
            continue;
        }
        let (size, src) = match marker.warp_kind {
            Some(kind) => (kind.size(), kind.marker_ref()),
            None => (marker_bitmap_size(marker.kind), marker.kind.marker_ref()),
        };
        scene.sprites.push(Sprite {
            src,
            src_rect: None,
            dst: (
                origin.0 + (TILE_WIDTH - size.0) / 2,
                origin.1 + (TILE_HEIGHT - size.1) / 2,
            ),
            flip_x: false,
            blend: marker_blend(preview_blend(Blend::Keyed, preview.alpha), marker_opacity),
        });
    }
    for &tile in &preview.cursors {
        let origin = tile_origin(scroll_x, scroll_y, tile.0, tile.1);
        if !intersects_view(origin, TILE_WIDTH, TILE_HEIGHT, view) {
            continue;
        }
        scene.sprites.push(Sprite {
            src: BitmapRef::new(CURSOR_GFX, CURSOR_RESOURCE),
            src_rect: Some(IRect::new(0, 0, CURSOR_FRAME_WIDTH, CURSOR_FRAME_HEIGHT)),
            dst: origin,
            flip_x: false,
            blend: preview_blend(Blend::Keyed, preview.alpha),
        });
    }
}

/// Builds the ordered map scene for `view` (a rectangle in client view-space
/// pixels). This wrapper builds a one-shot spatial index; callers that redraw
/// repeatedly (the map editor's pan path) should keep a [`MapSceneCache`] and
/// call [`map_scene_with_index`] instead.
pub fn map_scene(
    map: &MapDocument,
    schema: &Schema,
    view: IRect,
    clock: &Clock,
    source: &dyn BitmapSource,
    options: &MapRenderOptions,
    hooks: &mut dyn MapHooks,
) -> Scene {
    let mut cache = MapSceneCache::default();
    cache.prepare_with_hidden(map, schema, source, &options.hidden_entity_layers);
    map_scene_with_index(
        map,
        schema,
        view,
        clock,
        source,
        options,
        hooks,
        cache.index(),
    )
}

/// Builds the ordered map scene for `view` using a prebuilt [`MapSpatialIndex`]
/// and reusable bitmap-size cache. Only the visible region is visited.
#[allow(clippy::too_many_arguments)]
pub fn map_scene_with_index(
    map: &MapDocument,
    schema: &Schema,
    view: IRect,
    clock: &Clock,
    source: &dyn BitmapSource,
    options: &MapRenderOptions,
    hooks: &mut dyn MapHooks,
    index: &MapSpatialIndex,
) -> Scene {
    let mut scene = Scene::new();
    if view.is_empty() {
        return scene;
    }

    let width = map_width(map, schema);
    let height = map_height(map, schema);
    if width < 0 || height < 0 {
        hooks.post_map(&mut scene);
        return scene;
    }

    let center = options
        .center
        .unwrap_or_else(|| default_view_center(schema, map));
    let (scroll_x, scroll_y) = view_scroll_offset(center);
    let map_origin = tile_to_view(center, (0, 0));
    let mut bitmap_sizes = HashMap::new();
    let mut sizes = SizeCache::new(source, &mut bitmap_sizes);
    let extents = index.extents;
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
        VisibleGrid::build(map, schema, x0, x1, grid_y0, grid_y1)
    } else {
        VisibleGrid::build(map, schema, x0, x1, 0, -1)
    };

    let definitions: &[GraphicLayerDef] = schema
        .map
        .as_ref()
        .map(|map| map.graphic_layers.as_slice())
        .unwrap_or(&[]);
    let ordered_layers = |pass: DrawPass| -> Vec<(usize, &GraphicLayerDef)> {
        let mut list: Vec<(usize, &GraphicLayerDef)> = definitions
            .iter()
            .enumerate()
            .filter(|(_, layer)| layer.pass == pass)
            .collect();
        list.sort_by_key(|(index, layer)| (layer.order, *index));
        list
    };
    let tile_frame = if options.animate {
        clock.map_tile_frame()
    } else {
        0
    };
    let _ = tile_frame;
    let preview = options.preview.as_ref();
    let preview_graphics: HashMap<(usize, i32, i32), i32> = preview
        .map(|preview| {
            preview
                .graphics
                .iter()
                .map(|cell| ((cell.layer, cell.tile.0, cell.tile.1), cell.graphic))
                .collect()
        })
        .unwrap_or_default();
    let preview_alpha = preview.map(|preview| preview.alpha);

    // Pass 1: ground layers.
    for (index, layer) in ordered_layers(DrawPass::Ground) {
        let visible = options.layer_visible(index);
        let has_preview = preview_graphics.keys().any(|(layer, _, _)| *layer == index);
        if !visible && !has_preview {
            continue;
        }
        let y0 = candidate_y0.max(0);
        let y1 = candidate_y1.min(height);
        for y in y0..=y1 {
            for x in x0..=x1 {
                let origin = tile_origin(scroll_x, scroll_y, x, y);
                let preview_cell = preview_graphics.get(&(index, x, y)).copied();
                let overridden =
                    visible && hooks.cell_override(index, layer, (x, y), origin, &mut scene);
                if visible && !overridden && preview_cell != Some(0) {
                    let graphic = grid.layer(index, x, y);
                    if graphic >= 1
                        && let Some(reference) = graphic_ref(layer, graphic)
                        && let Some((bitmap_w, bitmap_h)) = sizes.size(reference)
                    {
                        let frame = frame_for_layer(layer, options.animate, clock, bitmap_w);
                        let src_rect = tile_src_rect(layer, bitmap_w, bitmap_h, frame);
                        let dst = layer_dst(layer, origin, dim(bitmap_w), dim(bitmap_h));
                        push_layer_sprite(
                            &mut scene,
                            view,
                            &mut sizes,
                            layer,
                            graphic,
                            dst,
                            src_rect,
                            layer_blend(layer),
                        );
                    }
                }
                if !overridden && let (Some(alpha), Some(graphic)) = (preview_alpha, preview_cell) {
                    push_preview_cell(
                        &mut scene,
                        view,
                        &mut sizes,
                        layer,
                        graphic,
                        origin,
                        alpha,
                        options.animate,
                        clock,
                    );
                }
            }
        }
    }

    // Pass 2: shadow layers.
    for (index, layer) in ordered_layers(DrawPass::Shadow) {
        let visible = options.layer_visible(index);
        let has_preview = preview_graphics.keys().any(|(layer, _, _)| *layer == index);
        if !visible && !has_preview {
            continue;
        }
        let y0 = candidate_y0.max(0);
        let y1 = candidate_y1.min(height);
        for y in y0..=y1 {
            for x in x0..=x1 {
                let origin = tile_origin(scroll_x, scroll_y, x, y);
                let preview_cell = preview_graphics.get(&(index, x, y)).copied();
                let overridden =
                    visible && hooks.cell_override(index, layer, (x, y), origin, &mut scene);
                if visible && !overridden && preview_cell != Some(0) {
                    let graphic = grid.layer(index, x, y);
                    if graphic >= 1
                        && let Some(reference) = graphic_ref(layer, graphic)
                        && let Some((bitmap_w, bitmap_h)) = sizes.size(reference)
                    {
                        let dst = layer_dst(layer, origin, dim(bitmap_w), dim(bitmap_h));
                        push_layer_sprite(
                            &mut scene,
                            view,
                            &mut sizes,
                            layer,
                            graphic,
                            dst,
                            None,
                            layer_blend(layer),
                        );
                    }
                }
                if !overridden && let (Some(alpha), Some(graphic)) = (preview_alpha, preview_cell) {
                    push_preview_cell(
                        &mut scene,
                        view,
                        &mut sizes,
                        layer,
                        graphic,
                        origin,
                        alpha,
                        options.animate,
                        clock,
                    );
                }
            }
        }
    }

    // Pass 3: row/diagonal pass.
    let row_layers = ordered_layers(DrawPass::Row);
    for n in row_n_min..=row_n_max {
        for x in x0..=x1 {
            let origin = tile_origin(scroll_x, scroll_y, x, n);
            let hooks_in_candidate = n >= candidate_y0 && n <= candidate_y1;
            if n >= 0 && hooks_in_candidate {
                hooks.ground_items((x, n), origin, &mut scene);
            }
            let mut entities_called = n < 0;
            for (index, layer) in &row_layers {
                if n >= 0 && !entities_called && layer.order >= ENTITY_HOOK_ORDER {
                    entities_called = true;
                    if hooks_in_candidate {
                        hooks.players((x, n), origin, &mut scene);
                        hooks.npcs((x, n), origin, &mut scene);
                        hooks.map_effects((x, n), origin, &mut scene);
                    }
                }
                let visible = options.layer_visible(*index);
                let dy = layer.cell_offset_y;
                if dy == 0 && n < 0 {
                    continue;
                }
                let tile_y = n + dy;
                if tile_y < 0 || tile_y > height {
                    continue;
                }
                let preview_cell = preview_graphics.get(&(*index, x, tile_y)).copied();
                let overridden =
                    visible && hooks.cell_override(*index, layer, (x, tile_y), origin, &mut scene);
                if visible && !overridden && preview_cell != Some(0) {
                    let graphic = grid.layer(*index, x, tile_y);
                    if graphic >= 1
                        && !(layer.spec_hidden
                            && spec_hidden_tile(schema, &grid, options, hooks, (x, n)))
                        && let Some(reference) = graphic_ref(layer, graphic)
                        && let Some((bitmap_w, bitmap_h)) = sizes.size(reference)
                    {
                        let frame = frame_for_layer(layer, options.animate, clock, bitmap_w);
                        let src_rect = tile_src_rect(layer, bitmap_w, bitmap_h, frame);
                        let dst = layer_dst(layer, origin, dim(bitmap_w), dim(bitmap_h));
                        push_layer_sprite(
                            &mut scene,
                            view,
                            &mut sizes,
                            layer,
                            graphic,
                            dst,
                            src_rect,
                            layer_blend(layer),
                        );
                    }
                }
                if !overridden && let (Some(alpha), Some(graphic)) = (preview_alpha, preview_cell) {
                    push_preview_cell(
                        &mut scene,
                        view,
                        &mut sizes,
                        layer,
                        graphic,
                        origin,
                        alpha,
                        options.animate,
                        clock,
                    );
                }
            }
            if n >= 0 && !entities_called && hooks_in_candidate {
                hooks.players((x, n), origin, &mut scene);
                hooks.npcs((x, n), origin, &mut scene);
                hooks.map_effects((x, n), origin, &mut scene);
            }
        }
    }

    // Pass 4: overlay2 layers after the whole row pass.
    for (index, layer) in ordered_layers(DrawPass::Overlay2) {
        let visible = options.layer_visible(index);
        let has_preview = preview_graphics.keys().any(|(layer, _, _)| *layer == index);
        if !visible && !has_preview {
            continue;
        }
        for n in row_n_min..=row_n_max {
            if n < 0 {
                continue;
            }
            for x in x0..=x1 {
                let tile_y = n + layer.cell_offset_y;
                if tile_y < 0 || tile_y > height {
                    continue;
                }
                let origin = tile_origin(scroll_x, scroll_y, x, n);
                let preview_cell = preview_graphics.get(&(index, x, tile_y)).copied();
                let overridden =
                    visible && hooks.cell_override(index, layer, (x, tile_y), origin, &mut scene);
                if visible && !overridden && preview_cell != Some(0) {
                    let graphic = grid.layer(index, x, tile_y);
                    if graphic >= 1
                        && !(layer.spec_hidden
                            && spec_hidden_tile(schema, &grid, options, hooks, (x, n)))
                        && let Some(reference) = graphic_ref(layer, graphic)
                        && let Some((bitmap_w, bitmap_h)) = sizes.size(reference)
                    {
                        let frame = frame_for_layer(layer, options.animate, clock, bitmap_w);
                        let src_rect = tile_src_rect(layer, bitmap_w, bitmap_h, frame);
                        let dst = layer_dst(layer, origin, dim(bitmap_w), dim(bitmap_h));
                        push_layer_sprite(
                            &mut scene,
                            view,
                            &mut sizes,
                            layer,
                            graphic,
                            dst,
                            src_rect,
                            layer_blend(layer),
                        );
                    }
                }
                if !overridden && let (Some(alpha), Some(graphic)) = (preview_alpha, preview_cell) {
                    push_preview_cell(
                        &mut scene,
                        view,
                        &mut sizes,
                        layer,
                        graphic,
                        origin,
                        alpha,
                        options.animate,
                        clock,
                    );
                }
            }
        }
    }

    hooks.post_map(&mut scene);

    if options.show_editor_overlays {
        push_editor_overlays(
            &mut scene,
            map,
            schema,
            options,
            view,
            scroll_x,
            scroll_y,
            index,
            (candidate_x0, candidate_x1, candidate_y0, candidate_y1),
        );
    }
    if let Some(overlay) = &options.walkability {
        push_walkability_overlay(&mut scene, overlay, view, scroll_x, scroll_y);
    }
    if options.show_specs {
        push_spec_overlay(
            &mut scene,
            schema,
            &grid,
            view,
            scroll_x,
            scroll_y,
            options.spec_opacity,
        );
    }
    if options.show_iso_grid {
        push_iso_grid(&mut scene, schema, map, view, scroll_x, scroll_y);
    }
    if let Some(preview) = preview {
        push_preview_overlays(
            &mut scene,
            preview,
            view,
            scroll_x,
            scroll_y,
            options.spec_opacity,
            options.marker_opacity,
        );
    }
    if let Some(tile) = options.cursor_tile {
        push_cursor(&mut scene, schema, map, tile, scroll_x, scroll_y);
    }
    scene
}

/// Synthetic 32x16 sign marker bitmap size. Markers are centred on the tile
/// diamond's centre (`origin + (32, 16)`).
fn marker_bitmap_size(_kind: EditorOverlayKind) -> (i32, i32) {
    (32, 16)
}

fn push_walkability_overlay(
    scene: &mut Scene,
    overlay: &WalkabilityOverlay,
    view: IRect,
    scroll_x: i32,
    scroll_y: i32,
) {
    for &(tile, kind) in &overlay.cells {
        let origin = tile_origin(scroll_x, scroll_y, tile.0, tile.1);
        if !intersects_view(origin, TILE_WIDTH, TILE_HEIGHT, view) {
            continue;
        }
        let mut sprite = Sprite::new(kind.marker_ref(), origin);
        sprite.blend = Blend::Alpha(WALKABILITY_OVERLAY_ALPHA);
        scene.sprites.push(sprite);
    }
}

fn warp_blend(opacity: u8, faded: bool) -> Blend {
    let blend = marker_blend(Blend::Keyed, opacity);
    if !faded {
        return blend;
    }
    let base = match blend {
        Blend::Alpha(alpha) => u32::from(alpha),
        _ => 255,
    };
    let scaled = (base * u32::from(WARP_HIGHLIGHT_FADED_ALPHA) + 127) / 255;
    Blend::Alpha(scaled.max(1) as u8)
}

fn clip_view_line(a: (i32, i32), b: (i32, i32), view: IRect) -> Option<((i32, i32), (i32, i32))> {
    let x0 = f64::from(a.0);
    let y0 = f64::from(a.1);
    let dx = f64::from(b.0 - a.0);
    let dy = f64::from(b.1 - a.1);
    let min_x = f64::from(view.x);
    let min_y = f64::from(view.y);
    let max_x = min_x + f64::from(view.width);
    let max_y = min_y + f64::from(view.height);
    let mut t0 = 0.0f64;
    let mut t1 = 1.0f64;
    for (p, q) in [
        (-dx, x0 - min_x),
        (dx, max_x - x0),
        (-dy, y0 - min_y),
        (dy, max_y - y0),
    ] {
        if p == 0.0 {
            if q < 0.0 {
                return None;
            }
        } else {
            let r = q / p;
            if p < 0.0 {
                if r > t1 {
                    return None;
                }
                if r > t0 {
                    t0 = r;
                }
            } else {
                if r < t0 {
                    return None;
                }
                if r < t1 {
                    t1 = r;
                }
            }
        }
    }
    let point = |t: f64| ((x0 + dx * t).round() as i32, (y0 + dy * t).round() as i32);
    Some((point(t0), point(t1)))
}

#[allow(clippy::too_many_arguments)]
fn push_editor_overlays(
    scene: &mut Scene,
    map: &MapDocument,
    schema: &Schema,
    options: &MapRenderOptions,
    view: IRect,
    scroll_x: i32,
    scroll_y: i32,
    index: &MapSpatialIndex,
    bounds: (i32, i32, i32, i32),
) {
    let (bx0, bx1, by0, by1) = bounds;
    // Custom object layers (no built-in role) draw their own editable marker
    // with the layer's colour and symbol.
    if let Some(map_schema) = schema.map.as_ref() {
        for (layer_index, layer) in map_schema.entity_layers.iter().enumerate() {
            if layer.role.is_some()
                || options
                    .hidden_entity_layers
                    .iter()
                    .any(|hidden| hidden == &layer.key)
            {
                continue;
            }
            for record in entity_layer_records(map, &layer.key) {
                let Some(tile) = entity_coord(&layer.fields, record) else {
                    continue;
                };
                if tile.0 < bx0 || tile.0 > bx1 || tile.1 < by0 || tile.1 > by1 {
                    continue;
                }
                let origin = tile_origin(scroll_x, scroll_y, tile.0, tile.1);
                if !intersects_view(origin, TILE_WIDTH, TILE_HEIGHT, view) {
                    continue;
                }
                let builtin = layer.marker_glyph.as_deref().is_some_and(is_builtin_symbol);
                let destination = if builtin {
                    (origin.0 + 16, origin.1 + 8)
                } else {
                    (origin.0 + 20, origin.1 + 6)
                };
                let mut sprite = Sprite::new(
                    BitmapRef::new(EDITOR_MARKER_GFX, ENTITY_MARKER_BASE + layer_index as u32),
                    destination,
                );
                sprite.blend = marker_blend(Blend::Keyed, options.marker_opacity);
                scene.sprites.push(sprite);
            }
        }
    }
    let groups = options.warp_groups.as_deref();
    let highlight = options
        .warp_highlight
        .as_ref()
        .filter(|highlight| !highlight.groups.is_empty());
    let in_bounds =
        |tile: (i32, i32)| tile.0 >= bx0 && tile.0 <= bx1 && tile.1 >= by0 && tile.1 <= by1;
    let mut highlighted_sources: std::collections::BTreeSet<(i32, i32)> =
        std::collections::BTreeSet::new();
    let mut highlighted_landings: std::collections::BTreeSet<(i32, i32)> =
        std::collections::BTreeSet::new();
    if let (Some(groups), Some(highlight)) = (groups, highlight) {
        for &group_id in &highlight.groups {
            if let Some(group) = groups.group(group_id) {
                highlighted_sources.extend(group.source_tiles.iter().copied());
                if group.local {
                    highlighted_landings.extend(group.landing_tiles.iter().copied());
                }
            }
        }
    }

    if options.warp_visible
        && let Some(groups) = groups
    {
        // Resting local landing outlines (other groups fade while pointing).
        for tile in groups.local_landing_tiles() {
            if highlighted_landings.contains(&tile) || !in_bounds(tile) {
                continue;
            }
            let origin = tile_origin(scroll_x, scroll_y, tile.0, tile.1);
            if !intersects_view(origin, TILE_WIDTH, TILE_HEIGHT, view) {
                continue;
            }
            let mut sprite = Sprite::new(
                BitmapRef::new(EDITOR_MARKER_GFX, WARP_LANDING_OUTLINE_MARKER),
                origin,
            );
            sprite.blend = warp_blend(options.marker_opacity, highlight.is_some());
            scene.sprites.push(sprite);
        }
    }

    if options.warp_visible
        && let (Some(groups), Some(highlight)) = (groups, highlight)
    {
        // Fill every source tile of the highlighted groups; the pointed warp
        // tile is stronger.
        let mut source_fills: std::collections::BTreeMap<(i32, i32), (bool, u8)> =
            std::collections::BTreeMap::new();
        let mut weak_landings: std::collections::BTreeSet<(i32, i32)> =
            std::collections::BTreeSet::new();
        let mut bright_landings: std::collections::BTreeSet<(i32, i32)> =
            std::collections::BTreeSet::new();
        for &group_id in &highlight.groups {
            let Some(group) = groups.group(group_id) else {
                continue;
            };
            for &tile in &group.source_tiles {
                if !in_bounds(tile) {
                    continue;
                }
                let pointed = highlight.pointed_tile == Some(tile)
                    && highlight.pointed_kind == Some(WarpPointKind::Warp);
                let alpha = if pointed {
                    WARP_HIGHLIGHT_POINTED_ALPHA
                } else {
                    WARP_HIGHLIGHT_FILL_ALPHA
                };
                source_fills
                    .entry(tile)
                    .and_modify(|(local, old_alpha)| {
                        *local |= group.local;
                        *old_alpha = (*old_alpha).max(alpha);
                    })
                    .or_insert((group.local, alpha));
            }
            if group.local {
                for &tile in &group.landing_tiles {
                    if !in_bounds(tile) {
                        continue;
                    }
                    let strong = match (highlight.pointed_tile, highlight.pointed_kind) {
                        (Some(point), Some(WarpPointKind::Landing)) => point == tile,
                        (Some(point), Some(WarpPointKind::Warp)) => {
                            group.warps.iter().any(|&warp_index| {
                                groups.records().get(warp_index).is_some_and(|record| {
                                    record.source_tile == Some(point) && record.dest_tile == tile
                                })
                            })
                        }
                        _ => false,
                    };
                    if strong {
                        bright_landings.insert(tile);
                    } else {
                        weak_landings.insert(tile);
                    }
                }
            }
        }
        for (tile, (local, alpha)) in source_fills {
            let origin = tile_origin(scroll_x, scroll_y, tile.0, tile.1);
            if !intersects_view(origin, TILE_WIDTH, TILE_HEIGHT, view) {
                continue;
            }
            let fill = if local {
                WARP_FILL_LOCAL_MARKER
            } else {
                WARP_FILL_OTHER_MARKER
            };
            scene.sprites.push(Sprite {
                src: BitmapRef::new(EDITOR_MARKER_GFX, fill),
                src_rect: None,
                dst: origin,
                flip_x: false,
                blend: Blend::Alpha(alpha),
            });
        }
        let mut push_landing =
            |tiles: &std::collections::BTreeSet<(i32, i32)>, strong: bool| -> Option<()> {
                for &tile in tiles {
                    let origin = tile_origin(scroll_x, scroll_y, tile.0, tile.1);
                    if !intersects_view(origin, TILE_WIDTH, TILE_HEIGHT, view) {
                        continue;
                    }
                    let (fill_alpha, outline) = if strong {
                        (WARP_HIGHLIGHT_POINTED_ALPHA, Blend::Keyed)
                    } else {
                        (WARP_HIGHLIGHT_WEAK_ALPHA, Blend::Alpha(140))
                    };
                    scene.sprites.push(Sprite {
                        src: BitmapRef::new(EDITOR_MARKER_GFX, WARP_FILL_LOCAL_MARKER),
                        src_rect: None,
                        dst: origin,
                        flip_x: false,
                        blend: Blend::Alpha(fill_alpha),
                    });
                    scene.sprites.push(Sprite {
                        src: BitmapRef::new(EDITOR_MARKER_GFX, WARP_HIGHLIGHT_OUTLINE_MARKER),
                        src_rect: None,
                        dst: origin,
                        flip_x: false,
                        blend: outline,
                    });
                }
                Some(())
            };
        push_landing(&weak_landings, false);
        push_landing(&bright_landings, true);
    }

    if options.warp_visible && !options.warp_landing_preview.is_empty() {
        for &tile in &options.warp_landing_preview {
            let origin = tile_origin(scroll_x, scroll_y, tile.0, tile.1);
            if !intersects_view(origin, TILE_WIDTH, TILE_HEIGHT, view) {
                continue;
            }
            scene.sprites.push(Sprite {
                src: BitmapRef::new(EDITOR_MARKER_GFX, WARP_FILL_LOCAL_MARKER),
                src_rect: None,
                dst: origin,
                flip_x: false,
                blend: Blend::Alpha(WARP_HIGHLIGHT_POINTED_ALPHA),
            });
            scene.sprites.push(Sprite {
                src: BitmapRef::new(EDITOR_MARKER_GFX, WARP_HIGHLIGHT_OUTLINE_MARKER),
                src_rect: None,
                dst: origin,
                flip_x: false,
                blend: Blend::Keyed,
            });
        }
    }

    enum MarkerKind {
        Warp(WarpMarkerKind),
        Sign,
    }
    type Marker = (i32, i32, u32, u32, u32, MarkerKind);
    let mut markers: Vec<Marker> = Vec::new();
    if options.warp_visible
        && let Some(groups) = groups
    {
        let mut tiles: BTreeMap<(i32, i32), [bool; 3]> = BTreeMap::new();
        for record in groups.records() {
            let Some(tile) = record.source_tile else {
                continue;
            };
            if !in_bounds(tile) {
                continue;
            }
            let flags = tiles.entry(tile).or_insert([false; 3]);
            if !record.valid {
                flags[2] = true;
            } else if record.local {
                flags[0] = true;
            } else {
                flags[1] = true;
            }
        }
        for (tile, flags) in tiles {
            for (slot, kind) in [
                WarpMarkerKind::Local,
                WarpMarkerKind::Other,
                WarpMarkerKind::Invalid,
            ]
            .into_iter()
            .enumerate()
            {
                if flags[slot] {
                    markers.push((
                        tile.0,
                        tile.1,
                        kind.marker_ref().id,
                        slot as u32,
                        1,
                        MarkerKind::Warp(kind),
                    ));
                }
            }
        }
    }
    index
        .signs
        .for_each_in(bx0, bx1, by0, by1, |(x, y), _record| {
            markers.push((
                x,
                y,
                EditorOverlayKind::Sign.marker_id(),
                9,
                2,
                MarkerKind::Sign,
            ));
        });
    markers.sort_by_key(|&(x, y, id, order, kind, _)| (y, x, kind, id, order));
    for (x, y, _, _, _, kind) in markers {
        let origin = tile_origin(scroll_x, scroll_y, x, y);
        if !intersects_view(origin, TILE_WIDTH, TILE_HEIGHT, view) {
            continue;
        }
        let (size, src, faded) = match &kind {
            MarkerKind::Warp(marker_kind) => (
                marker_kind.size(),
                marker_kind.marker_ref(),
                highlight.is_some() && !highlighted_sources.contains(&(x, y)),
            ),
            MarkerKind::Sign => (
                marker_bitmap_size(EditorOverlayKind::Sign),
                EditorOverlayKind::Sign.marker_ref(),
                false,
            ),
        };
        let dst = (
            origin.0 + (TILE_WIDTH - size.0) / 2,
            origin.1 + (TILE_HEIGHT - size.1) / 2,
        );
        let mut sprite = Sprite::new(src, dst);
        sprite.blend = warp_blend(options.marker_opacity, faded);
        scene.sprites.push(sprite);
    }

    // A tile with several warps keeps its stack badge above the marker.
    if options.warp_visible
        && let Some(groups) = groups
    {
        let mut badged: std::collections::BTreeSet<(i32, i32)> = std::collections::BTreeSet::new();
        for record in groups.records() {
            let Some(tile) = record.source_tile else {
                continue;
            };
            if !in_bounds(tile) {
                continue;
            }
            let count = groups.warp_count_at_source(tile);
            if count < 2 || !badged.insert(tile) {
                continue;
            }
            let origin = tile_origin(scroll_x, scroll_y, tile.0, tile.1);
            if !intersects_view(origin, TILE_WIDTH, TILE_HEIGHT, view) {
                continue;
            }
            let faded = highlight.is_some() && !highlighted_sources.contains(&tile);
            let mut sprite = Sprite::new(stack_badge_ref(count), (origin.0 + 40, origin.1 + 2));
            sprite.blend = warp_blend(options.marker_opacity, faded);
            scene.sprites.push(sprite);
        }
    }

    // One thin line from the pointed warp to its local landing tile.
    if options.warp_visible
        && let (Some(groups), Some(highlight)) = (groups, highlight)
        && highlight.pointed_kind == Some(WarpPointKind::Warp)
        && let Some(point) = highlight.pointed_tile
    {
        let start_origin = tile_origin(scroll_x, scroll_y, point.0, point.1);
        let start = (
            start_origin.0 + TILE_WIDTH / 2,
            start_origin.1 + TILE_HEIGHT / 2,
        );
        let mut seen: std::collections::BTreeSet<(i32, i32)> = std::collections::BTreeSet::new();
        for &group_id in &highlight.groups {
            let Some(group) = groups.group(group_id) else {
                continue;
            };
            if !group.local {
                continue;
            }
            for &warp_index in &group.warps {
                let Some(record) = groups.records().get(warp_index) else {
                    continue;
                };
                if record.source_tile != Some(point) || !seen.insert(record.dest_tile) {
                    continue;
                }
                let dest_origin =
                    tile_origin(scroll_x, scroll_y, record.dest_tile.0, record.dest_tile.1);
                if !intersects_view(dest_origin, TILE_WIDTH, TILE_HEIGHT, view) {
                    continue;
                }
                let end = (
                    dest_origin.0 + TILE_WIDTH / 2,
                    dest_origin.1 + TILE_HEIGHT / 2,
                );
                if let Some((a, b)) = clip_view_line(start, end, view) {
                    scene.lines.push(Line::new(a, b, [255, 224, 128], 255));
                }
            }
        }
    }
}

fn push_spec_overlay(
    scene: &mut Scene,
    schema: &Schema,
    grid: &VisibleGrid,
    view: IRect,
    scroll_x: i32,
    scroll_y: i32,
    spec_opacity: u8,
) {
    if eostudio_core::map_model::spec_grid_def(schema).is_none() {
        return;
    }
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
                blend: Blend::Alpha(opacity_to_alpha(spec_opacity)),
            });
        }
    }
}

fn push_iso_grid(
    scene: &mut Scene,
    schema: &Schema,
    map: &MapDocument,
    view: IRect,
    scroll_x: i32,
    scroll_y: i32,
) {
    let width = map_width(map, schema);
    let height = map_height(map, schema);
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
    // Thin dark lines at low alpha (about 22%): readable without washing out
    // the map, as requested for the iso grid overlay.
    const GRID_COLOR: [u8; 3] = [0, 0, 0];
    const GRID_ALPHA: u8 = 56;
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
    schema: &Schema,
    map: &MapDocument,
    tile: (i32, i32),
    scroll_x: i32,
    scroll_y: i32,
) {
    if tile.0 < 0
        || tile.1 < 0
        || tile.0 > map_width(map, schema)
        || tile.1 > map_height(map, schema)
    {
        return;
    }
    let frame = i32::from(cursor_frame(map, schema, tile));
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
