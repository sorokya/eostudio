//! Read-only map document: a bevel `Viewport` hosting `SceneViewport` and the
//! R2 map scene builder (M4 A9).
//!
//! The document owns a view centre tile, 1x/2x zoom, layer group toggles, the
//! editor overlay marker toggle, animation clock and the tile under the
//! cursor. Following a warp reuses (or opens) the destination document and
//! centres it on the destination tile with a brief highlight.

use std::collections::{HashMap, HashSet, VecDeque};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use bevel::{
    Align, Bevel, Button, Canvas, Cursor, DockHost, DockPanel, Handle, Key as BevelKey, KeyEvent,
    Label, MouseButton, MouseEvent, MouseKind, Panel, PickList, PickRow, Point, Rect, ScrollZoom,
    ScrollZoomAction, Size, StatusBar, StatusPanel, TimerId, Ui, Viewport,
};
use eostudio_core::gfx_ids::GOLD_ITEM_ID;
use eostudio_core::keys::Key;
use eostudio_core::map_model::{
    MapDocument as CoreMapDocument, entity_amount, entity_cell_records, entity_coord,
    entity_coord_triples, entity_direction, entity_first_ref, entity_layer_by_role,
    entity_layer_records, entity_records_at, enum_value_i32, graphic_cell, grid_cell,
    layer_fill_tile, spec_attr_str, spec_i32_at, spec_variant,
};
use eostudio_core::project::Project;
use eostudio_core::record::{Record, RefValue, Value};
use eostudio_core::schema::{EntityLayerDef, Role, Schema};
use eostudio_render::effects::ground_item_sprites;
use eostudio_render::gpu::SceneViewport;
use eostudio_render::map::{
    EDITOR_MARKER_GFX, GROUP_VISIBLE_LIMIT, MARKER_OPACITY_DEFAULT, MapHooks, MapPreview,
    MapRenderOptions, MapSceneCache, MapSpatialIndex, OPACITY_MAX, OPACITY_MIN, PreviewEntityKind,
    SPEC_OPACITY_DEFAULT, WARP_FILL_LOCAL_MARKER, WARP_FILL_OTHER_MARKER,
    WARP_HIGHLIGHT_OUTLINE_MARKER, WARP_HIGHLIGHT_POINTED_ALPHA, WalkabilityKind,
    WalkabilityOverlay, WarpGroups, WarpHighlight, WarpPointKind, effective_spec_opacity,
    group_marker_sprite, stack_badge_ref, tile_to_view, view_to_tile,
};
use eostudio_render::{
    BitmapRef, BitmapSource, Camera, Clock, Direction, IRect, NpcAction, Scene, Sprite,
    npc_preview_sprites,
};

use crate::bitmap_source::{AppBitmapSource, HIGHLIGHT_MARKER};
use crate::documents::DocKey;
use crate::map_edit::warps::WarpLandingDrag;
use crate::map_edit::{self, layers, tools};
use crate::msg::{CoordPickerMsg, MapMsg, Msg};
use eostudio::thumbs::ThumbService;

/// Zoom levels offered by the map view (percent): a fine ladder so one wheel
/// notch or touchpad step makes a gentle change.
pub const ZOOM_LEVELS: [u16; 11] = [25, 33, 50, 67, 75, 100, 125, 150, 200, 300, 400];
/// Default zoom level in percent.
pub const ZOOM_DEFAULT: u16 = 100;
/// Arrow-key scroll step in screen pixels (kept for compatibility; arrow keys do nothing).
#[allow(dead_code)]
pub const ARROW_PAN_PX: i32 = 16;
/// Shift+arrow multiplier.
#[allow(dead_code)]
pub const FAST_PAN_MULTIPLIER: i32 = 4;
/// Wheel scroll step in screen pixels per wheel line (bevel reports three
/// lines for one physical notch, so one notch scrolls 48 px).
#[allow(dead_code)]
pub const WHEEL_PAN_PX: i32 = 16;
/// Status-bar hint shown while the Select tool is active.
pub const SELECT_HINT: &str = "Drag to select · Esc clears";

/// App-wide map view toggles. These are shared by every open map document
/// (opening or navigating to a map keeps the current toggles) and persisted
/// in the user settings file; pan position and zoom remain per document.
///
/// `layers` is in the renderer's `LAYER_*` order. `show_npcs` and `show_items`
/// are separate layer-group toggles (`LayerGroup::Npcs` / `Items`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MapViewState {
    /// Per-graphic-layer visibility in schema order; missing entries are visible.
    pub layers: Vec<bool>,
    /// Per-grid-layer visibility in schema order (the spec layer mirrors
    /// `show_specs`); missing entries are visible.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub grid_layers: Vec<bool>,
    /// Per-entity-layer visibility in schema order (NPC/item spawn layers mirror
    /// `show_npcs`/`show_items`); missing entries are visible.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub entity_layers: Vec<bool>,
    pub show_editor_overlays: bool,
    /// Show arena waiting/arena tiles and their numbered pairs on the map.
    #[serde(default)]
    pub show_arena: bool,
    pub show_specs: bool,
    pub show_iso_grid: bool,
    pub show_npcs: bool,
    pub show_items: bool,
    pub animate: bool,
    /// Minimap overview dock toggle.
    pub show_minimap: bool,
    /// Walkability overlay toggle (off by default).
    #[serde(default)]
    pub show_walkability: bool,
    /// Tile-spec overlay opacity percentage (10..=100, default 35).
    #[serde(default = "default_spec_opacity")]
    pub spec_opacity: u8,
    /// Warp/sign/spawn marker opacity percentage (10..=100, default 70).
    #[serde(default = "default_marker_opacity")]
    pub marker_opacity: u8,
}

fn default_spec_opacity() -> u8 {
    SPEC_OPACITY_DEFAULT
}

fn default_marker_opacity() -> u8 {
    MARKER_OPACITY_DEFAULT
}

impl Default for MapViewState {
    fn default() -> Self {
        Self {
            layers: Vec::new(),
            grid_layers: Vec::new(),
            entity_layers: Vec::new(),
            show_editor_overlays: true,
            show_arena: false,
            show_specs: false,
            show_iso_grid: false,
            show_npcs: true,
            show_items: true,
            animate: true,
            show_minimap: true,
            show_walkability: false,
            spec_opacity: SPEC_OPACITY_DEFAULT,
            marker_opacity: MARKER_OPACITY_DEFAULT,
        }
    }
}

impl MapViewState {
    /// Whether graphic layer `index` is visible; missing entries default to on.
    pub fn layer_visible(&self, index: usize) -> bool {
        self.layers.get(index).copied().unwrap_or(true)
    }

    /// Whether grid layer `index` is visible; missing entries default to on.
    pub fn grid_layer_visible(&self, index: usize) -> bool {
        self.grid_layers.get(index).copied().unwrap_or(true)
    }

    /// Whether entity layer `index` is visible; missing entries default to on.
    pub fn entity_layer_visible(&self, index: usize) -> bool {
        self.entity_layers.get(index).copied().unwrap_or(true)
    }
}

/// A map document's saved view centre and zoom, kept per project workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct MapPosition {
    pub center: (i32, i32),
    pub zoom: u16,
}

/// Frame size of the destination picture (about 300×170, caption included).
pub const WARP_PICTURE_WIDTH: i32 = 300;
pub const WARP_PICTURE_HEIGHT: i32 = 170;
/// Height of the caption strip at the bottom of the frame.
pub const WARP_PICTURE_CAPTION_HEIGHT: i32 = 24;
/// Rendered map area inside the picture frame.
pub const WARP_PICTURE_IMAGE_WIDTH: i32 = WARP_PICTURE_WIDTH - 4;
pub const WARP_PICTURE_IMAGE_HEIGHT: i32 = WARP_PICTURE_HEIGHT - 4 - WARP_PICTURE_CAPTION_HEIGHT;
/// Zoom percentage used for the destination preview.
pub const WARP_PICTURE_ZOOM: u16 = 50;
/// How long the pointer rests on a warp before its destination picture appears.
pub const WARP_PICTURE_REST: Duration = Duration::from_millis(250);
/// Number of destination pictures kept in the per-map cache.
pub const WARP_PICTURE_CACHE_LIMIT: usize = 6;
/// Nearest group tiles checked when placing the destination picture.
const WARP_PICTURE_NEAR_TILES: usize = 24;

/// Cache key of one rendered destination picture.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct WarpPictureKey {
    pub dest_map: Key,
    pub landing_tiles: Vec<(i32, i32)>,
    pub local: bool,
    pub revision: u64,
}

#[derive(Debug, Clone)]
struct WarpPictureRequest {
    key: WarpPictureKey,
    caption: String,
    pointed_tile: (i32, i32),
    /// Source and landing tiles of the group nearest the pointed tile, so the
    /// frame avoids covering them when another side has room.
    avoid_tiles: Vec<(i32, i32)>,
}

#[derive(Debug, Clone)]
struct ShownWarpPicture {
    request: WarpPictureRequest,
    image: Option<bevel::Image>,
}

/// Reads the current map view centre and zoom for workspace saving.
pub fn map_position(doc: &MapDocument) -> MapPosition {
    MapPosition {
        center: doc.center,
        zoom: doc.zoom,
    }
}

/// Restores a saved map centre and zoom after a document opens.
pub fn restore_map_position(
    ui: &mut Ui<Msg>,
    doc: &mut MapDocument,
    map: &CoreMapDocument,
    project: &Project,
    source: &AppBitmapSource,
    position: MapPosition,
) {
    doc.zoom = normalize_zoom(position.zoom.max(1));
    doc.camera = camera_for_center(doc.viewport_size, position.center, doc.zoom);
    doc.center = position.center;
    doc.last_build = None;
    sync_controls(ui, doc);
    rebuild_scene(ui, doc, map, project, source);
    update_hover(ui, doc, map, project, source);
}

/// A toolbar layer toggle: a schema graphic layer by key, or an entity layer
/// by semantic role.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[allow(dead_code)]
pub enum LayerToggle {
    Graphic(String),
    Entity(String),
}

/// Destination of a map tile activation (double click / Enter / F12).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TileTarget {
    Map { key: Key, tile: (i32, i32) },
    Npc(Key),
    Item(Key),
}

/// One choice when double-clicking a tile with a stack of spawns/items.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActivationEntry {
    pub target: TileTarget,
    pub label: String,
    pub detail: String,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct DragState {
    start_pos: (i32, i32),
    start_camera: (f64, f64),
    zoom_percent: u16,
}

#[derive(Debug, Clone, PartialEq)]
struct SceneKey {
    camera: (f64, f64),
    zoom: u16,
    view_size: (i32, i32),
    layers: Vec<bool>,
    grid_visible: Vec<bool>,
    entity_visible: Vec<bool>,
    active_layer: layers::LayerId,
    show_editor_overlays: bool,
    show_arena: bool,
    arena_pairs: Vec<crate::arena_doc::ArenaPair>,
    show_specs: bool,
    show_iso_grid: bool,
    animate: bool,
    show_npcs: bool,
    show_items: bool,
    tile_frame: u8,
    animate_passes: u64,
    highlight: Option<(i32, i32)>,
    hover_tile: Option<(i32, i32)>,
    selection: Option<map_edit::select::Selection>,
    paste_preview: Option<map_edit::clipboard::PastePreview>,
    shift_held: bool,
    last_painted_tile: Option<(i32, i32)>,
    show_walkability: bool,
    spec_opacity: u8,
    marker_opacity: u8,
}

#[derive(Debug)]
struct HoverDetail {
    tile: Option<(i32, i32)>,
    hint: String,
    specials: String,
}

/// The modal coordinate picker's own map-view toolbar controls. Map documents
/// use the application main toolbar instead and have no toolbar row.
#[derive(Debug)]
pub struct MapViewControls {
    pub overlay_button: Handle<Button<Msg>>,
    pub animate_button: Handle<Button<Msg>>,
    pub grid_button: Handle<Button<Msg>>,
    pub specs_button: Handle<Button<Msg>>,
    pub zoom_out_button: Handle<Button<Msg>>,
    pub zoom_in_button: Handle<Button<Msg>>,
    pub zoom_reset_button: Handle<Button<Msg>>,
    pub zoom_label: Handle<Label>,
}

/// Widgets and state for one open map document.
#[derive(Debug)]
pub struct MapDocument {
    pub key: Key,
    pub viewport: Handle<Viewport<Msg, SceneViewport>>,
    pub status: Handle<StatusBar<Msg>>,
    /// Toolbar controls for the modal picker; `None` for map documents.
    pub controls: Option<MapViewControls>,
    /// Fractional view-space pixel at the viewport's top-left, in the world
    /// projection anchored at tile `(0, 0)` (`tile_to_view((0, 0), tile)`).
    /// Never snapped to tiles or integer pixels.
    pub camera: (f64, f64),
    /// Derived tile at the viewport centre (informational; the camera above is
    /// what rendering and panning use).
    pub center: (i32, i32),
    /// Zoom percentage: one of [`ZOOM_LEVELS`].
    pub zoom: u16,
    /// Logical viewport size reported by `on_resize`.
    pub viewport_size: (i32, i32),
    /// Per-graphic-layer visibility in schema order.
    pub layers: Vec<bool>,
    pub show_editor_overlays: bool,
    /// Whether the arena waiting/arena tile overlay is shown.
    pub show_arena: bool,
    pub show_specs: bool,
    pub show_iso_grid: bool,
    pub show_npcs: bool,
    pub show_items: bool,
    pub animate: bool,
    /// Whether the minimap overview dock is shown.
    pub show_minimap: bool,
    /// Whether the walkability overlay is shown.
    pub show_walkability: bool,
    /// Tile-spec overlay opacity percentage (10..=100).
    pub spec_opacity: u8,
    /// Warp/sign/spawn marker opacity percentage (10..=100).
    pub marker_opacity: u8,
    /// Legend strip shown while the walkability overlay is on.
    pub walkability_legend: Option<Handle<Canvas<Msg>>>,
    /// Cached walkability overlay for `(walkability revision, map)`.
    walkability_cache: Option<(u64, Key, std::sync::Arc<WalkabilityOverlay>)>,
    /// Cached warp groups for `(project revision, map key)`.
    warp_group_cache: Option<(u64, Key, std::sync::Arc<WarpGroups>)>,
    /// Warp/landing tile picked with the Select tool on the Warps layer.
    pub(crate) picked_warp_tile: Option<(i32, i32)>,
    /// Live local landing-tile drag on the Warps layer.
    pub(crate) warp_landing_drag: Option<WarpLandingDrag>,
    /// Moved landing tiles previewed while dragging (or while the question is open).
    pub(crate) warp_landing_preview: Option<Vec<(i32, i32)>>,
    /// Warp record hovered in the Entity List, whose group lights up on the map.
    pub(crate) hovered_entity_warp: Option<usize>,
    /// Number of times the warp groups were computed (tests).
    pub warp_group_computes: u64,
    /// Overlay canvas for the destination picture (hidden until shown).
    warp_picture_canvas: Option<Handle<Canvas<Msg>>>,
    /// Transparent canvas over the viewport drawing arena place numbers and lines.
    arena_canvas: Option<Handle<Canvas<Msg>>>,
    /// Pending rest timer and its token for the destination picture.
    warp_picture_rest_timer: Option<(TimerId, u64)>,
    warp_picture_token: u64,
    /// Candidate destination picture waiting for the rest timer.
    warp_picture_request: Option<WarpPictureRequest>,
    /// Destination picture currently shown (caption, optional image).
    warp_picture_shown: Option<ShownWarpPicture>,
    /// Last few rendered destination pictures.
    warp_picture_cache: VecDeque<(WarpPictureKey, bevel::Image)>,
    /// Background destination pictures currently rendering.
    warp_picture_pending: HashSet<WarpPictureKey>,
    /// Screen rect of the shown picture (tests and redraws).
    warp_picture_last_rect: Option<Rect>,
    /// Cached Fill hover flood for the current map revision and layer.
    pub(crate) fill_preview_cache: Option<crate::map_edit::preview::FillPreviewCache>,
    /// Tile offsets of resize commands by undo sequence number, so undo/redo
    /// can keep the view on the same content and move remembered tiles.
    pub resize_shifts: HashMap<u64, (i32, i32)>,
    /// Shared touchpad pan/zoom gesture accumulator for smooth scroll and pinch.
    gesture: ScrollZoom,
    pub clock: Clock,
    /// Tile highlighted after following a warp.
    pub highlight: Option<(i32, i32)>,
    highlight_token: u64,
    highlight_timer: Option<TimerId>,
    hover_tile: Option<(i32, i32)>,
    selected_tile: Option<(i32, i32)>,
    /// Activation chooser entry picked by double-clicking a fanned member.
    activation_entry: Option<usize>,
    last_pointer: Option<(i32, i32)>,
    last_hint: String,
    last_tile_status: String,
    last_layer_status: String,
    last_tool_status: String,
    last_specials_status: String,
    last_zoom_status: String,
    /// Text widths available in the fixed map status panels: tile, layer,
    /// tool and zoom, measured from each panel's widest text for the active
    /// theme.
    status_content_widths: [i32; 4],
    /// Full context text for the main status bar when the strip uses a short form.
    pub(crate) status_full_context: String,
    /// Whether the map status strip is showing a short form of the context.
    pub(crate) status_context_compact: bool,
    last_cursor: Cursor,
    drag: Option<DragState>,
    last_build: Option<SceneKey>,
    /// Cached map extents and entity/spatial indexes, rebuilt once when the
    /// map changes instead of on every pan event.
    scene_cache: MapSceneCache,
    /// Cached `(tile, hover hint, status detail)` for the tile under the pointer.
    hover_detail: Option<HoverDetail>,
    /// Visibility signature the scene cache index was prepared with.
    scene_visibility: Option<(Vec<bool>, Vec<bool>, layers::LayerId)>,
    /// Number of actual scene rebuilds (tests and timing).
    pub build_count: u64,
    /// Duration of the last scene build in milliseconds.
    pub last_build_ms: f64,
    /// Layer list entries in schema order (graphic, grid, entity).
    pub layer_entries: Vec<layers::LayerEntry>,
    /// Editing state: active layer, tool, shape, palette selections and stamps.
    pub edit: map_edit::EditState,
    /// Layer-list widget handles (map documents only).
    pub layers_ui: Option<layers::LayerListUi>,
    /// Whether this view is an editable map document (not the modal picker).
    pub editable: bool,
}

pub const PANEL_TILE: usize = 0;
pub const PANEL_LAYER: usize = 1;
pub const PANEL_TOOL: usize = 2;
pub const PANEL_SPECIALS: usize = 3;
pub const PANEL_ZOOM: usize = 4;

/// View-space top-left camera that puts `tile`'s diamond centre at the
/// logical viewport centre at `zoom_percent`.
pub fn camera_for_center(view_size: (i32, i32), tile: (i32, i32), zoom_percent: u16) -> (f64, f64) {
    let zoom = f64::from(zoom_percent.max(1));
    let (wx, wy) = tile_to_view((0, 0), tile);
    let width = view_size.0.max(1);
    let height = view_size.1.max(1);
    let offset_x = f64::from(width) * 100.0 / (2.0 * zoom);
    let offset_y = f64::from(height) * 100.0 / (2.0 * zoom);
    (f64::from(wx + 32) - offset_x, f64::from(wy + 16) - offset_y)
}

/// Tile under the logical viewport centre for a fractional pixel camera.
pub fn center_tile_for_camera(
    camera: (f64, f64),
    view_size: (i32, i32),
    zoom_percent: u16,
) -> (i32, i32) {
    let zoom = f64::from(zoom_percent.max(1));
    let view_x = camera.0 + f64::from(view_size.0.max(1)) * 100.0 / (2.0 * zoom);
    let view_y = camera.1 + f64::from(view_size.1.max(1)) * 100.0 / (2.0 * zoom);
    view_to_tile((0, 0), (view_x.floor() as i32, view_y.floor() as i32))
}

/// Nearest official zoom level to `zoom_percent`.
pub fn normalize_zoom(zoom_percent: u16) -> u16 {
    ZOOM_LEVELS
        .iter()
        .copied()
        .min_by_key(|level| level.abs_diff(zoom_percent))
        .unwrap_or(ZOOM_DEFAULT)
}

/// Next zoom level above `zoom_percent`, if any.
pub fn next_zoom_in(zoom_percent: u16) -> u16 {
    ZOOM_LEVELS
        .iter()
        .copied()
        .find(|&level| level > zoom_percent)
        .unwrap_or(*ZOOM_LEVELS.last().unwrap_or(&ZOOM_DEFAULT))
}

/// Next zoom level below `zoom_percent`, if any.
pub fn next_zoom_out(zoom_percent: u16) -> u16 {
    ZOOM_LEVELS
        .iter()
        .copied()
        .rev()
        .find(|&level| level < zoom_percent)
        .unwrap_or(ZOOM_LEVELS[0])
}

/// Pan the camera by a logical pointer drag of `(dx, dy)` screen pixels while
/// content follows the pointer 1:1. Returns the new fractional view-space
/// camera.
pub fn pan_camera_for_drag(camera: (f64, f64), zoom_percent: u16, dx: i32, dy: i32) -> (f64, f64) {
    let zoom = f64::from(zoom_percent.max(1));
    (
        camera.0 - f64::from(dx) * 100.0 / zoom,
        camera.1 - f64::from(dy) * 100.0 / zoom,
    )
}

/// Move the camera by a scroll of `(dx, dy)` screen pixels (positive = the
/// viewport moves right/down, content moves left/up).
pub fn scroll_camera(camera: (f64, f64), zoom_percent: u16, dx: i32, dy: i32) -> (f64, f64) {
    let zoom = f64::from(zoom_percent.max(1));
    (
        camera.0 + f64::from(dx) * 100.0 / zoom,
        camera.1 + f64::from(dy) * 100.0 / zoom,
    )
}

/// Zoom to `new_zoom_percent` keeping the world point under the logical
/// viewport point `anchor` fixed.
pub fn zoom_camera_around(
    camera: (f64, f64),
    old_zoom_percent: u16,
    new_zoom_percent: u16,
    anchor: (f64, f64),
) -> (f64, f64) {
    let old_zoom = f64::from(old_zoom_percent.max(1));
    let new_zoom = f64::from(new_zoom_percent.max(1));
    let world_x = camera.0 + anchor.0 * 100.0 / old_zoom;
    let world_y = camera.1 + anchor.1 * 100.0 / old_zoom;
    (
        world_x - anchor.0 * 100.0 / new_zoom,
        world_y - anchor.1 * 100.0 / new_zoom,
    )
}

impl MapDocument {
    /// Screen-logical point of the centre of `tile`'s footprint.
    pub fn tile_screen_point(&self, tile: (i32, i32)) -> (i32, i32) {
        let (origin_x, origin_y) = tile_to_view((0, 0), tile);
        let zoom = f64::from(self.zoom.max(1)) / 100.0;
        (
            ((f64::from(origin_x + 32) - self.camera.0) * zoom).round() as i32,
            ((f64::from(origin_y + 16) - self.camera.1) * zoom).round() as i32,
        )
    }

    /// Tile currently under the pointer in this document.
    #[allow(dead_code)]
    pub fn hovered_tile(&self) -> Option<(i32, i32)> {
        self.hover_tile
    }

    /// Caption of the destination picture currently shown, if any.
    #[cfg(test)]
    pub fn warp_picture_caption(&self) -> Option<String> {
        self.warp_picture_shown
            .as_ref()
            .map(|shown| shown.request.caption.clone())
    }

    /// Whether the shown destination picture's map image finished rendering.
    #[cfg(test)]
    pub fn warp_picture_image_ready(&self) -> bool {
        self.warp_picture_shown
            .as_ref()
            .is_some_and(|shown| shown.image.is_some())
    }

    /// Screen rect of the destination picture frame, when shown (tests).
    #[cfg(test)]
    pub fn warp_picture_rect(&self) -> Option<Rect> {
        self.warp_picture_last_rect
    }

    /// The overlay canvas that draws the destination picture (tests).
    #[cfg(test)]
    pub fn warp_picture_canvas(&self) -> Option<Handle<Canvas<Msg>>> {
        self.warp_picture_canvas
    }

    /// The overlay canvas that draws arena places (tests).
    #[cfg(test)]
    pub fn arena_canvas(&self) -> Option<Handle<Canvas<Msg>>> {
        self.arena_canvas
    }

    /// The one-line status-bar hint for the pointer over this map view.
    pub fn pointer_hint(&self) -> Option<String> {
        self.last_pointer?;
        if let Some(detail) = &self.hover_detail
            && !detail.specials.is_empty()
            && detail.specials != "—"
        {
            return Some(detail.specials.clone());
        }
        Some("Right-drag or middle-drag to pan \u{00b7} wheel zooms".to_owned())
    }

    /// Last pointer position in viewport pixels, if the pointer is inside.
    pub(crate) fn last_pointer_position(&self) -> Option<(i32, i32)> {
        self.last_pointer
    }

    /// Tile under a viewport-relative screen point.
    #[allow(dead_code)]
    pub fn tile_at_point(&self, point: (i32, i32)) -> (i32, i32) {
        let zoom = f64::from(self.zoom.max(1));
        let view_x = self.camera.0 + f64::from(point.0) * 100.0 / zoom;
        let view_y = self.camera.1 + f64::from(point.1) * 100.0 / zoom;
        view_to_tile((0, 0), (view_x.floor() as i32, view_y.floor() as i32))
    }

    /// Hit-tests a visible single or fanned spawn marker under a
    /// viewport-relative screen point. Returns the marker's tile and the
    /// visible group member hit, if any.
    fn marker_hit_at(
        &self,
        map: &CoreMapDocument,
        project: &Project,
        source: &AppBitmapSource,
        point: (i32, i32),
    ) -> Option<MarkerHit> {
        let schema = project.map_schema()?;
        let index = self.scene_cache.index();
        let zoom = f64::from(self.zoom.max(1));
        let view_x = self.camera.0 + f64::from(point.0) * 100.0 / zoom;
        let view_y = self.camera.1 + f64::from(point.1) * 100.0 / zoom;
        let base = view_to_tile((0, 0), (view_x.floor() as i32, view_y.floor() as i32));
        let mut best: Option<(f64, MarkerHit)> = None;
        for dy in -4..=4 {
            for dx in -4..=4 {
                let tile = (base.0 + dx, base.1 + dy);
                if index.entity_count_at("npc_spawn", tile) == 0
                    && index.entity_count_at("item_spawn", tile) == 0
                {
                    continue;
                }
                let active_role = self.active_entity_role(schema);
                let entries = placed_marker_entries(
                    project,
                    map,
                    schema,
                    index,
                    tile,
                    self.show_npcs || active_role == Some("npc_spawn"),
                    self.show_items || active_role == Some("item_spawn"),
                );
                if entries.is_empty() {
                    continue;
                }
                let anchor = tile_to_view((0, 0), tile);
                let mut members = Vec::new();
                for entry in entries {
                    if let Some(natural) = natural_marker_sprite(source, &entry, anchor) {
                        members.push(MarkerMember { entry, natural });
                    }
                }
                for placed in place_marker_group(source, anchor, &members) {
                    let Some((width, height)) = source.size(placed.sprite.src) else {
                        continue;
                    };
                    let left = f64::from(placed.sprite.dst.0);
                    let top = f64::from(placed.sprite.dst.1);
                    let right = left + f64::from(width);
                    let bottom = top + f64::from(height);
                    if view_x < left - 1.0
                        || view_x >= right + 1.0
                        || view_y < top - 1.0
                        || view_y >= bottom + 1.0
                    {
                        continue;
                    }
                    let cx = (left + right) / 2.0;
                    let cy = (top + bottom) / 2.0;
                    let distance = (view_x - cx).powi(2) + (view_y - cy).powi(2);
                    if best.as_ref().is_none_or(|(old, _)| distance < *old) {
                        best = Some((
                            distance,
                            MarkerHit {
                                tile,
                                kind: placed.entry.kind,
                                record_index: placed.entry.record_index,
                            },
                        ));
                    }
                }
            }
        }
        best.map(|(_, hit)| hit)
    }

    /// Tile under a viewport-relative screen point, preferring a visible
    /// leafed/fanned spawn or item marker when the pointer is on it.
    fn stack_hit_tile(
        &self,
        map: &CoreMapDocument,
        project: &Project,
        source: &AppBitmapSource,
        point: (i32, i32),
    ) -> (i32, i32) {
        if let Some(hit) = self.marker_hit_at(map, project, source, point) {
            return hit.tile;
        }
        let zoom = f64::from(self.zoom.max(1));
        let view_x = self.camera.0 + f64::from(point.0) * 100.0 / zoom;
        let view_y = self.camera.1 + f64::from(point.1) * 100.0 / zoom;
        view_to_tile((0, 0), (view_x.floor() as i32, view_y.floor() as i32))
    }

    pub(crate) fn take_activation_entry(&mut self) -> Option<usize> {
        self.activation_entry.take()
    }

    fn sync_center(&mut self) {
        self.center = center_tile_for_camera(self.camera, self.viewport_size, self.zoom);
    }

    #[allow(dead_code)]
    fn reset_scene(&mut self) {
        self.last_build = None;
    }

    /// Whether a right/middle-button pan drag is in progress.
    pub fn is_panning(&self) -> bool {
        self.drag.is_some()
    }

    fn invalidate_map_data(&mut self) {
        self.last_build = None;
        self.scene_cache.invalidate();
        self.hover_detail = None;
    }

    /// Returns the cached warp groups for this map, recomputing them only
    /// when the project revision or map key changed.
    pub(crate) fn warp_groups_cached(
        &mut self,
        project: &Project,
        schema: Option<&Schema>,
        map: &CoreMapDocument,
    ) -> std::sync::Arc<WarpGroups> {
        let revision = project.revision();
        if let Some((cached_revision, cached_key, groups)) = &self.warp_group_cache
            && *cached_revision == revision
            && *cached_key == self.key
        {
            return groups.clone();
        }
        let groups = schema
            .map(|schema| crate::map_edit::warps::map_warp_groups(project, schema, &self.key, map))
            .unwrap_or_else(|| WarpGroups::compute(self.key.as_str(), &[]));
        let groups = std::sync::Arc::new(groups);
        self.warp_group_cache = Some((revision, self.key.clone(), groups.clone()));
        self.warp_group_computes = self.warp_group_computes.saturating_add(1);
        self.last_build = None;
        groups
    }

    fn visibility_vectors(&self, schema: Option<&Schema>) -> (Vec<bool>, Vec<bool>) {
        let Some(map_schema) = schema.and_then(|schema| schema.map.as_ref()) else {
            return (Vec::new(), Vec::new());
        };
        let grid = map_schema
            .grid_layers
            .iter()
            .map(|layer| {
                self.edit
                    .grid_visible
                    .get(&layer.key)
                    .copied()
                    .unwrap_or(true)
            })
            .collect();
        let entity = map_schema
            .entity_layers
            .iter()
            .map(|layer| {
                self.edit
                    .entity_visible
                    .get(&layer.key)
                    .copied()
                    .unwrap_or(true)
            })
            .collect();
        (grid, entity)
    }

    fn active_entity_role<'a>(&self, schema: &'a Schema) -> Option<&'a str> {
        let layers::LayerId::Entity(key) = &self.edit.active_layer else {
            return None;
        };
        schema.entity_layer(key)?.role.as_deref()
    }

    fn arena_pairs(&self, project: &Project) -> Vec<crate::arena_doc::ArenaPair> {
        if !self.show_arena {
            return Vec::new();
        }
        crate::arena_doc::arena_for_map(project, &self.key)
            .map(|(_, spec)| {
                spec.places
                    .into_iter()
                    .map(|place| {
                        (
                            (place.from_x as i32, place.from_y as i32),
                            (place.to_x as i32, place.to_y as i32),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    fn scene_key(
        &self,
        schema: Option<&Schema>,
        arena_pairs: Vec<crate::arena_doc::ArenaPair>,
    ) -> SceneKey {
        let (tile_frame, animate_passes) = if self.animate {
            (self.clock.map_tile_frame(), self.clock.animate_passes())
        } else {
            (0, 0)
        };
        let (grid_visible, entity_visible) = self.visibility_vectors(schema);
        SceneKey {
            camera: self.camera,
            zoom: self.zoom,
            view_size: self.viewport_size,
            layers: self.layers.clone(),
            grid_visible,
            entity_visible,
            active_layer: self.edit.active_layer.clone(),
            show_editor_overlays: self.show_editor_overlays,
            show_arena: self.show_arena,
            arena_pairs,
            show_specs: self.show_specs,
            show_iso_grid: self.show_iso_grid,
            animate: self.animate,
            show_npcs: self.show_npcs,
            show_items: self.show_items,
            tile_frame,
            animate_passes,
            highlight: self.highlight,
            hover_tile: self.hover_tile,
            selection: self.edit.selection,
            paste_preview: self.edit.paste_preview,
            shift_held: self.edit.shift_held,
            last_painted_tile: self.edit.last_painted_tile,
            show_walkability: self.show_walkability,
            spec_opacity: self.spec_opacity,
            marker_opacity: self.marker_opacity,
        }
    }

    fn render_options(&self, schema: Option<&Schema>) -> MapRenderOptions {
        let mut layers = self.layers.clone();
        let mut show_specs = self.show_specs;
        let mut show_npcs = self.show_npcs;
        let mut show_items = self.show_items;
        let mut specs_active = false;
        if let Some(map_schema) = schema.and_then(|schema| schema.map.as_ref()) {
            match &self.edit.active_layer {
                layers::LayerId::Graphic(key) => {
                    if let Some(index) = map_schema
                        .graphic_layers
                        .iter()
                        .position(|def| &def.key == key)
                    {
                        if layers.len() <= index {
                            layers.resize(index + 1, true);
                        }
                        layers[index] = true;
                    }
                }
                layers::LayerId::Grid(key) => {
                    if map_schema.grid_layers.iter().any(|def| {
                        &def.key == key
                            && def.role.as_deref()
                                == Some(eostudio_core::schema::GRID_LAYER_ROLE_SPEC)
                    }) {
                        show_specs = true;
                        specs_active = true;
                    }
                }
                layers::LayerId::Entity(key) => match schema
                    .and_then(|schema| schema.entity_layer(key))
                    .and_then(|def| def.role.as_deref())
                {
                    Some("npc_spawn") => show_npcs = true,
                    Some("item_spawn") => show_items = true,
                    _ => {}
                },
            }
        }
        MapRenderOptions {
            layers,
            show_editor_overlays: self.show_editor_overlays,
            animate: self.animate,
            center: Some((0, 0)),
            trap_reveal_timer: 0,
            show_specs,
            show_iso_grid: self.show_iso_grid,
            cursor_tile: self.hover_tile,
            show_npcs,
            show_items,
            preview: None,
            hidden_entity_layers: Vec::new(),
            walkability: None,
            warp_groups: None,
            warp_visible: true,
            warp_highlight: None,
            warp_landing_preview: self.warp_landing_preview.clone().unwrap_or_default(),
            spec_opacity: effective_spec_opacity(self.spec_opacity, specs_active),
            marker_opacity: self.marker_opacity,
        }
    }

    pub fn layer_visible(&self, index: usize) -> bool {
        self.layers.get(index).copied().unwrap_or(true)
    }

    /// Copies every view, tool, brush, selection and editing-state field from
    /// `old` into a freshly built view for the same map (used only when the
    /// document panel must be recreated, for example after a map key rename).
    /// Widget handles and timers stay with `self`.
    pub(crate) fn adopt_state_from(&mut self, old: &MapDocument) {
        self.key = old.key.clone();
        self.camera = old.camera;
        self.center = old.center;
        self.zoom = old.zoom;
        self.viewport_size = old.viewport_size;
        self.layers = old.layers.clone();
        self.show_editor_overlays = old.show_editor_overlays;
        self.show_arena = old.show_arena;
        self.show_specs = old.show_specs;
        self.show_iso_grid = old.show_iso_grid;
        self.show_npcs = old.show_npcs;
        self.show_items = old.show_items;
        self.animate = old.animate;
        self.show_walkability = old.show_walkability;
        self.spec_opacity = old.spec_opacity;
        self.marker_opacity = old.marker_opacity;
        self.walkability_cache = None;
        self.warp_group_cache = None;
        self.picked_warp_tile = old.picked_warp_tile;
        self.warp_landing_drag = None;
        self.warp_landing_preview = None;
        self.hovered_entity_warp = None;
        self.warp_picture_rest_timer = None;
        self.warp_picture_request = None;
        self.warp_picture_shown = None;
        self.warp_picture_cache.clear();
        self.warp_picture_pending.clear();
        self.warp_picture_last_rect = None;
        self.fill_preview_cache = None;
        self.resize_shifts = old.resize_shifts.clone();
        self.gesture = old.gesture.clone();
        self.clock = old.clock;
        self.highlight = old.highlight;
        self.highlight_token = old.highlight_token;
        self.hover_tile = old.hover_tile;
        self.selected_tile = old.selected_tile;
        self.activation_entry = old.activation_entry;
        self.last_pointer = old.last_pointer;
        self.last_hint = old.last_hint.clone();
        self.last_tile_status = old.last_tile_status.clone();
        self.last_layer_status = old.last_layer_status.clone();
        self.last_specials_status = old.last_specials_status.clone();
        self.last_zoom_status = old.last_zoom_status.clone();
        self.last_cursor = old.last_cursor;
        self.layer_entries = old.layer_entries.clone();
        self.edit = old.edit.clone();
        self.build_count = old.build_count;
        self.last_build = None;
        self.scene_cache.invalidate();
        self.hover_detail = None;
        self.scene_visibility = None;
    }
}

fn entity_layer_by_role_for_warp(schema: &Schema) -> Option<String> {
    entity_layer_by_role(schema, "warp").map(|layer| layer.key.clone())
}

fn graphic_field<'a>(project: &'a Project, table: &str, gfx_file: &str) -> Option<&'a str> {
    let schema = project.schema(table)?;
    schema
        .fields
        .iter()
        .find(|field| {
            field
                .roles
                .iter()
                .any(|role| matches!(role, Role::Graphic(Some(file)) if file == gfx_file))
        })
        .map(|field| field.name.as_str())
}

fn record_ref_key(reference: &RefValue) -> Option<&Key> {
    match reference {
        RefValue::Key(key) => Some(key),
        _ => None,
    }
}

pub(crate) fn npc_graphic_from_ref(
    project: &Project,
    table: &str,
    reference: &RefValue,
) -> Option<i64> {
    let key = record_ref_key(reference)?;
    let field = graphic_field(project, table, "gfx021")?;
    let record = project.tables.get(table)?.get(key)?;
    match record.get(field)? {
        Value::Int(graphic) if (1..=240).contains(graphic) => Some(*graphic),
        _ => None,
    }
}

pub(crate) fn item_graphic_from_ref(
    project: &Project,
    table: &str,
    reference: &RefValue,
) -> Option<(i64, bool)> {
    let key = record_ref_key(reference)?;
    let field = graphic_field(project, table, "gfx023")?;
    let record = project.tables.get(table)?.get(key)?;
    let Value::Int(graphic) = record.get(field)? else {
        return None;
    };
    if *graphic <= 0 {
        return None;
    }
    let is_gold =
        project.lock.table(table).and_then(|lock| lock.id_of(key)) == Some(GOLD_ITEM_ID as u32);
    Some((*graphic, is_gold))
}

/// Display name of a record key, using the shared display helper.
pub fn record_display_name(project: &Project, table: &str, key: &Key) -> String {
    crate::display::record_name(project, table, key)
}

fn prefetch_map_bitmaps(source: &AppBitmapSource, map: &CoreMapDocument, schema: &Schema) {
    let mut refs = Vec::new();
    let Some(map_schema) = &schema.map else {
        return;
    };
    for def in &map_schema.graphic_layers {
        let Some(gfx) = def
            .gfx
            .strip_prefix("gfx")
            .and_then(|digits| digits.parse::<u16>().ok())
        else {
            continue;
        };
        let fill = layer_fill_tile(map, def);
        if fill >= 1
            && let Ok(id) = u32::try_from(fill + def.resource_offset)
        {
            refs.push(BitmapRef::new(gfx, id));
        }
        if let Some(layer) = map.graphic_layers.get(&def.key) {
            for row in &layer.rows {
                for tile in &row.tiles {
                    if tile.graphic >= 1
                        && let Ok(id) = u32::try_from(tile.graphic + def.resource_offset)
                    {
                        refs.push(BitmapRef::new(gfx, id));
                    }
                }
            }
        }
    }
    source.prefetch(refs);
}

fn entity_record_at<'a, 's>(
    map: &'a CoreMapDocument,
    schema: &'s Schema,
    role: &str,
    tile: (i32, i32),
) -> Option<(usize, &'s EntityLayerDef, &'a Record)> {
    let layer = entity_layer_by_role(schema, role)?;
    let index = entity_layer_records(map, &layer.key)
        .iter()
        .enumerate()
        .find(|(_, record)| entity_coord(&layer.fields, record) == Some(tile))
        .map(|(index, _)| index)?;
    let record = &entity_layer_records(map, &layer.key)[index];
    Some((index, layer, record))
}

pub fn warp_at<'a>(
    map: &'a CoreMapDocument,
    schema: &Schema,
    tile: (i32, i32),
) -> Option<&'a Record> {
    entity_record_at(map, schema, "warp", tile).map(|(_, _, record)| record)
}

pub fn sign_at<'a>(
    map: &'a CoreMapDocument,
    schema: &Schema,
    tile: (i32, i32),
) -> Option<&'a Record> {
    entity_record_at(map, schema, "sign", tile).map(|(_, _, record)| record)
}

pub fn sign_title(record: &Record) -> String {
    eostudio_core::map_model::sign_title(record)
}

pub fn spawns_at<'a>(
    map: &'a CoreMapDocument,
    schema: &Schema,
    tile: (i32, i32),
) -> Vec<&'a Record> {
    entity_records_at(map, schema, "npc_spawn", tile)
}

pub fn item_spawns_at<'a>(
    map: &'a CoreMapDocument,
    schema: &Schema,
    tile: (i32, i32),
) -> Vec<&'a Record> {
    entity_records_at(map, schema, "item_spawn", tile)
}

fn has_item_marker_spec(map: &CoreMapDocument, schema: &Schema, tile: (i32, i32)) -> Option<i32> {
    let value = spec_i32_at(map, schema, tile.0, tile.1)?;
    (spec_attr_str(schema, value, "marker") == Some("item_spawn")).then_some(value)
}

/// Stored tile spec at `tile`, if any.
pub fn spec_at(map: &CoreMapDocument, schema: &Schema, tile: (i32, i32)) -> Option<i32> {
    spec_i32_at(map, schema, tile.0, tile.1)
}

fn warp_destination(
    project: &Project,
    map: &CoreMapDocument,
    record: &Record,
) -> Option<(String, RefValue, i32, i32)> {
    let schema = project.map_schema()?;
    let layer = entity_layer_by_role(schema, "warp")?;
    let _ = map;
    let triple = entity_coord_triples(layer, record).into_iter().next()?;
    let table = triple.table.unwrap_or_default();
    Some((table, triple.map, triple.x, triple.y))
}

fn entity_ref_target(layer: &EntityLayerDef, record: &Record) -> Option<(String, Key)> {
    let reference = entity_first_ref(layer, record)?;
    let key = record_ref_key(reference.value)?.clone();
    Some((reference.table, key))
}

fn spec_label(schema: &Schema, value: i32) -> String {
    spec_attr_str(schema, value, "label")
        .map(str::to_owned)
        .or_else(|| spec_variant(schema, value).map(str::to_owned))
        .unwrap_or_else(|| format!("spec {value}"))
}

fn entity_ref_label(layer: &EntityLayerDef) -> String {
    let field = layer
        .fields
        .iter()
        .find(|field| field.reference.is_some())
        .or_else(|| layer.fields.iter().find(|field| field.role(&Role::Ref)));
    field
        .and_then(|field| field.hints.label.clone())
        .or_else(|| field.map(|field| field.name.replace('_', " ")))
        .unwrap_or_else(|| "Record".to_owned())
}

fn append_entity_field_details(
    schema: &Schema,
    layer: &EntityLayerDef,
    record: &Record,
    line: &mut String,
) {
    let amount_field =
        eostudio_core::map_model::entity_amount_field(layer).map(|f| f.name.as_str());
    for field in &layer.fields {
        if field
            .roles
            .iter()
            .any(|role| matches!(role, Role::CoordX(_) | Role::CoordY(_)))
        {
            continue;
        }
        if field.reference.is_some() || amount_field == Some(field.name.as_str()) {
            continue;
        }
        let label = crate::display::field_label(field);
        match record.get(&field.name) {
            Some(Value::Int(number)) if *number != 0 => {
                let text = crate::display::field_enum_label(schema, field, &Value::Int(*number))
                    .unwrap_or_else(|| number.to_string());
                line.push_str(&format!(" ({label} {text})"));
            }
            Some(Value::Enum(variant)) if variant != "0" => {
                let text = crate::display::enum_label(
                    schema,
                    match &field.ty {
                        eostudio_core::schema::FieldType::Enum { name } => name.as_str(),
                        _ => "",
                    },
                    variant,
                );
                line.push_str(&format!(" ({label} {text})"));
            }
            Some(Value::Bool(true)) => line.push_str(&format!(" ({label})")),
            Some(Value::Int(_)) => {}
            _ => {}
        }
    }
}

/// One-line description of a tile's specials for the document status bar.
pub fn describe_tile(project: &Project, map: &CoreMapDocument, tile: (i32, i32)) -> String {
    let Some(schema) = project.map_schema() else {
        return "—".to_owned();
    };
    let mut parts = Vec::new();
    if let Some(warp) = warp_at(map, schema, tile)
        && let Some((table, destination, x, y)) = warp_destination(project, map, warp)
    {
        let target = record_ref_key(&destination)
            .map(|key| record_display_name(project, &table, key))
            .unwrap_or_else(|| "(none)".to_owned());
        parts.push(format!("Warp to {target} ({x}, {y})"));
    }
    if let Some(sign) = sign_at(map, schema, tile) {
        let title = sign_title(sign);
        parts.push(if title.is_empty() {
            "Sign".to_owned()
        } else {
            format!("Sign: {title}")
        });
    }
    if let Some(spec) = spec_at(map, schema, tile) {
        parts.push(format!("Spec: {}", spec_label(schema, spec)));
    }
    let items = item_spawns_at(map, schema, tile);
    if let Some(layer) = entity_layer_by_role(schema, "item_spawn") {
        for item in &items {
            let item_name = entity_ref_target(layer, item)
                .map(|(table, key)| record_display_name(project, &table, &key))
                .unwrap_or_else(|| "(none)".to_owned());
            parts.push(format!(
                "{item_name} \u{00d7} {}",
                entity_amount(layer, item)
            ));
        }
    }
    if items.is_empty()
        && let Some(value) = has_item_marker_spec(map, schema, tile)
    {
        parts.push(spec_label(schema, value));
    }
    if let Some(layer) = entity_layer_by_role(schema, "npc_spawn") {
        let mut spawns: Vec<(String, i32)> = Vec::new();
        for spawn in spawns_at(map, schema, tile) {
            let npc_name = entity_ref_target(layer, spawn)
                .map(|(table, key)| record_display_name(project, &table, &key))
                .unwrap_or_else(|| "(none)".to_owned());
            let amount = entity_amount(layer, spawn);
            if let Some((_, total)) = spawns.iter_mut().find(|(name, _)| *name == npc_name) {
                *total += amount;
            } else {
                spawns.push((npc_name, amount));
            }
        }
        for (npc_name, amount) in spawns {
            parts.push(format!("{npc_name} \u{00d7} {amount}"));
        }
    }
    if parts.is_empty() {
        "—".to_owned()
    } else {
        parts.join(" \u{00b7} ")
    }
}

/// Hover tooltip text for warps, signs, tile specs, item spawns and every NPC
/// spawn on the tile (one per line so stacked tiles list all of them).
pub fn hover_text(project: &Project, map: &CoreMapDocument, tile: (i32, i32)) -> String {
    let Some(schema) = project.map_schema() else {
        return String::new();
    };
    let mut lines = Vec::new();
    if let Some(warp) = warp_at(map, schema, tile)
        && let Some((table, destination, x, y)) = warp_destination(project, map, warp)
    {
        let target = record_ref_key(&destination)
            .map(|key| record_display_name(project, &table, key))
            .unwrap_or_else(|| "(none)".to_owned());
        lines.push(format!("Warp to {target} ({x}, {y})"));
    }
    if let Some(sign) = sign_at(map, schema, tile) {
        let title = sign_title(sign);
        lines.push(if title.is_empty() {
            "Sign".to_owned()
        } else {
            format!("Sign: {title}")
        });
    }
    if let Some(spec) = spec_at(map, schema, tile) {
        lines.push(format!("Spec: {}", spec_label(schema, spec)));
    }
    let items = item_spawns_at(map, schema, tile);
    if let Some(layer) = entity_layer_by_role(schema, "item_spawn") {
        for item in &items {
            let item_name = entity_ref_target(layer, item)
                .map(|(table, key)| record_display_name(project, &table, &key))
                .unwrap_or_else(|| "(none)".to_owned());
            let mut line = format!(
                "{}: {item_name} ×{}",
                layer.label,
                entity_amount(layer, item)
            );
            append_entity_field_details(schema, layer, item, &mut line);
            lines.push(line);
        }
    }
    if items.is_empty()
        && let Some(value) = has_item_marker_spec(map, schema, tile)
    {
        lines.push(spec_label(schema, value));
    }
    if let Some(layer) = entity_layer_by_role(schema, "npc_spawn") {
        let label = entity_ref_label(layer);
        for (index, spawn) in spawns_at(map, schema, tile).into_iter().enumerate() {
            let npc_name = entity_ref_target(layer, spawn)
                .map(|(table, key)| record_display_name(project, &table, &key))
                .unwrap_or_else(|| "(none)".to_owned());
            lines.push(format!("{label} {}: {npc_name}", index + 1));
        }
    }
    lines.join("\n")
}

/// Every activation choice on `tile`, in deterministic order: warp, then NPC
/// spawns in spawn-list order, then item spawn records in list order.
pub fn activation_entries(
    project: &Project,
    map: &CoreMapDocument,
    tile: (i32, i32),
) -> Vec<ActivationEntry> {
    let Some(schema) = project.map_schema() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    if let Some(warp) = warp_at(map, schema, tile)
        && let Some((table, destination, x, y)) = warp_destination(project, map, warp)
        && let Some(key) = record_ref_key(&destination)
        && project.map_documents.contains_key(key)
    {
        let target = record_display_name(project, &table, key);
        out.push(ActivationEntry {
            target: TileTarget::Map {
                key: key.clone(),
                tile: (x, y),
            },
            label: format!("Warp to {target}"),
            detail: format!("({x}, {y})"),
        });
    }
    if let Some(layer) = entity_layer_by_role(schema, "npc_spawn") {
        for (index, record) in entity_layer_records(map, &layer.key).iter().enumerate() {
            if entity_coord(&layer.fields, record) != Some(tile) {
                continue;
            }
            if let Some((table, key)) = entity_ref_target(layer, record)
                && project
                    .tables
                    .get(&table)
                    .is_some_and(|records| records.contains_key(&key))
            {
                let name = record_display_name(project, &table, &key);
                out.push(ActivationEntry {
                    target: TileTarget::Npc(key),
                    label: format!("NPC: {name}"),
                    detail: format!("spawn {}", index + 1),
                });
            }
        }
    }
    if let Some(layer) = entity_layer_by_role(schema, "item_spawn") {
        for (index, record) in entity_layer_records(map, &layer.key).iter().enumerate() {
            if entity_coord(&layer.fields, record) != Some(tile) {
                continue;
            }
            if let Some((table, key)) = entity_ref_target(layer, record)
                && project
                    .tables
                    .get(&table)
                    .is_some_and(|records| records.contains_key(&key))
            {
                let name = record_display_name(project, &table, &key);
                out.push(ActivationEntry {
                    target: TileTarget::Item(key),
                    label: format!("Item: {name} ×{}", entity_amount(layer, record)),
                    detail: format!("item spawn {}", index + 1),
                });
            }
        }
    }
    out
}

fn activation_entry_for_marker_hit(
    project: &Project,
    map: &CoreMapDocument,
    hit: MarkerHit,
) -> Option<usize> {
    let schema = project.map_schema()?;
    let role = match hit.kind {
        PreviewEntityKind::Npc => "npc_spawn",
        PreviewEntityKind::Item => "item_spawn",
    };
    let layer = entity_layer_by_role(schema, role)?;
    let records = entity_layer_records(map, &layer.key);
    let record = records.get(hit.record_index)?;
    let (_, key) = entity_ref_target(layer, record)?;
    let target = match hit.kind {
        PreviewEntityKind::Npc => TileTarget::Npc(key),
        PreviewEntityKind::Item => TileTarget::Item(key),
    };
    activation_entries(project, map, hit.tile)
        .iter()
        .position(|entry| entry.target == target)
}

/// What a tile activation (double click, Enter, F12) does when unambiguous.
#[allow(dead_code)]
pub fn activation_at(
    project: &Project,
    map: &CoreMapDocument,
    tile: (i32, i32),
) -> Option<TileTarget> {
    activation_entries(project, map, tile)
        .into_iter()
        .next()
        .map(|entry| entry.target)
}

#[derive(Debug, Clone, Copy)]
struct MarkerHit {
    tile: (i32, i32),
    kind: PreviewEntityKind,
    record_index: usize,
}

#[derive(Debug, Clone)]
struct MarkerEntry {
    kind: PreviewEntityKind,
    graphic: i64,
    amount: i64,
    is_gold: bool,
    direction: Direction,
    record_index: usize,
    alpha: Option<u8>,
}

struct MarkerMember {
    entry: MarkerEntry,
    natural: Sprite,
}

struct PlacedMarker {
    entry: MarkerEntry,
    sprite: Sprite,
}

fn placed_marker_entries(
    project: &Project,
    map: &CoreMapDocument,
    schema: &Schema,
    index: &MapSpatialIndex,
    tile: (i32, i32),
    show_npcs: bool,
    show_items: bool,
) -> Vec<MarkerEntry> {
    let mut out = Vec::new();
    if show_npcs && let Some(layer) = entity_layer_by_role(schema, "npc_spawn") {
        let records = entity_layer_records(map, &layer.key);
        for record_index in index.entity_indices_at("npc_spawn", tile) {
            let Some(record) = records.get(record_index) else {
                continue;
            };
            let Some(reference) = entity_first_ref(layer, record) else {
                continue;
            };
            let Some(graphic) = npc_graphic_from_ref(project, &reference.table, reference.value)
            else {
                continue;
            };
            let direction = entity_direction(layer, record)
                .and_then(Direction::from_u8)
                .unwrap_or(Direction::Down);
            out.push(MarkerEntry {
                kind: PreviewEntityKind::Npc,
                graphic,
                amount: 0,
                is_gold: false,
                direction,
                record_index,
                alpha: None,
            });
        }
    }
    if show_items && let Some(layer) = entity_layer_by_role(schema, "item_spawn") {
        let records = entity_layer_records(map, &layer.key);
        for record_index in index.entity_indices_at("item_spawn", tile) {
            let Some(record) = records.get(record_index) else {
                continue;
            };
            let Some(reference) = entity_first_ref(layer, record) else {
                continue;
            };
            let Some((graphic, is_gold)) =
                item_graphic_from_ref(project, &reference.table, reference.value)
            else {
                continue;
            };
            out.push(MarkerEntry {
                kind: PreviewEntityKind::Item,
                graphic,
                amount: i64::from(entity_amount(layer, record).max(1)),
                is_gold,
                direction: Direction::Down,
                record_index,
                alpha: None,
            });
        }
    }
    out
}

fn preview_marker_entries(
    preview: &MapPreview,
    tile: (i32, i32),
    kind: PreviewEntityKind,
) -> Vec<MarkerEntry> {
    preview
        .entities
        .iter()
        .filter(|entity| entity.kind == kind && entity.tile == tile)
        .enumerate()
        .map(|(position, entity)| MarkerEntry {
            kind: entity.kind,
            graphic: entity.graphic,
            amount: entity.amount,
            is_gold: entity.is_gold,
            direction: entity.direction,
            record_index: position,
            alpha: Some(preview.alpha),
        })
        .collect()
}

fn natural_marker_sprite(
    source: &dyn BitmapSource,
    entry: &MarkerEntry,
    anchor: (i32, i32),
) -> Option<Sprite> {
    match entry.kind {
        PreviewEntityKind::Item => {
            ground_item_sprites(source, entry.graphic, entry.amount, entry.is_gold, anchor)
                .into_iter()
                .next()
        }
        PreviewEntityKind::Npc => npc_preview_sprites(
            entry.graphic,
            entry.direction,
            NpcAction::Stand,
            0,
            anchor,
            None,
            source,
        )
        .into_iter()
        .next(),
    }
}

fn place_marker_group(
    source: &dyn BitmapSource,
    anchor: (i32, i32),
    members: &[MarkerMember],
) -> Vec<PlacedMarker> {
    let count = members.len();
    let visible = count.min(GROUP_VISIBLE_LIMIT);
    let mut out = Vec::with_capacity(visible);
    for (position, member) in members.iter().take(visible).enumerate() {
        if let Some(sprite) = group_marker_sprite(
            source,
            &member.natural,
            anchor,
            position,
            count,
            member.entry.alpha,
        ) {
            out.push(PlacedMarker {
                entry: member.entry.clone(),
                sprite,
            });
        }
    }
    out
}

#[derive(Default)]
struct PendingTileGroup {
    npcs: Vec<Sprite>,
    badge: Option<Sprite>,
}

/// No extra hooks for the normal map editor / picker scene path.
struct NoExtraHooks;

impl MapHooks for NoExtraHooks {}

struct MapSceneHooks<'a> {
    project: &'a Project,
    map: &'a CoreMapDocument,
    schema: &'a Schema,
    index: &'a MapSpatialIndex,
    show_npcs: bool,
    show_items: bool,
    source: &'a dyn BitmapSource,
    pending: HashMap<(i32, i32), PendingTileGroup>,
    preview: Option<MapPreview>,
    extra: Option<&'a mut dyn MapHooks>,
}

impl<'a> MapSceneHooks<'a> {
    #[allow(clippy::too_many_arguments)]
    fn new(
        project: &'a Project,
        map: &'a CoreMapDocument,
        schema: &'a Schema,
        index: &'a MapSpatialIndex,
        show_npcs: bool,
        show_items: bool,
        source: &'a dyn BitmapSource,
        preview: Option<MapPreview>,
        extra: Option<&'a mut dyn MapHooks>,
    ) -> Self {
        Self {
            project,
            map,
            schema,
            index,
            show_npcs,
            show_items,
            source,
            pending: HashMap::new(),
            preview,
            extra,
        }
    }
}

impl MapHooks for MapSceneHooks<'_> {
    fn ground_items(&mut self, tile: (i32, i32), anchor: (i32, i32), scene: &mut Scene) {
        if let Some(extra) = self.extra.as_deref_mut() {
            extra.ground_items(tile, anchor, scene);
        }
        let placed = placed_marker_entries(
            self.project,
            self.map,
            self.schema,
            self.index,
            tile,
            self.show_npcs,
            self.show_items,
        );
        let preview_npcs = self
            .preview
            .as_ref()
            .map(|preview| preview_marker_entries(preview, tile, PreviewEntityKind::Npc))
            .unwrap_or_default();
        let preview_items = self
            .preview
            .as_ref()
            .map(|preview| preview_marker_entries(preview, tile, PreviewEntityKind::Item))
            .unwrap_or_default();
        if placed.is_empty() && preview_npcs.is_empty() && preview_items.is_empty() {
            return;
        }
        let mut placed_npcs = Vec::new();
        let mut placed_items = Vec::new();
        for entry in placed {
            match entry.kind {
                PreviewEntityKind::Npc => placed_npcs.push(entry),
                PreviewEntityKind::Item => placed_items.push(entry),
            }
        }
        let npc_entries = if preview_npcs.is_empty() {
            placed_npcs
        } else {
            preview_npcs
        };
        let item_entries = if preview_items.is_empty() {
            placed_items
        } else {
            preview_items
        };
        let mut members = Vec::new();
        for entry in npc_entries.into_iter().chain(item_entries) {
            if let Some(natural) = natural_marker_sprite(self.source, &entry, anchor) {
                members.push(MarkerMember { entry, natural });
            }
        }
        let total = members.len();
        let placed_markers = place_marker_group(self.source, anchor, &members);
        let mut npcs = Vec::new();
        for placed in placed_markers {
            match placed.entry.kind {
                PreviewEntityKind::Item => scene.sprites.push(placed.sprite),
                PreviewEntityKind::Npc => npcs.push(placed.sprite),
            }
        }
        let badge = if total > GROUP_VISIBLE_LIMIT {
            let mut sprite = Sprite::new(stack_badge_ref(total), (anchor.0 + 34, anchor.1 - 8));
            sprite.blend = eostudio_render::Blend::Keyed;
            Some(sprite)
        } else {
            None
        };
        self.pending.insert(tile, PendingTileGroup { npcs, badge });
    }

    fn players(&mut self, tile: (i32, i32), anchor: (i32, i32), scene: &mut Scene) {
        if let Some(extra) = self.extra.as_deref_mut() {
            extra.players(tile, anchor, scene);
        }
    }

    fn npcs(&mut self, tile: (i32, i32), anchor: (i32, i32), scene: &mut Scene) {
        if let Some(group) = self.pending.remove(&tile) {
            scene.sprites.extend(group.npcs);
            if let Some(badge) = group.badge {
                scene.sprites.push(badge);
            }
        }
        if let Some(extra) = self.extra.as_deref_mut() {
            extra.npcs(tile, anchor, scene);
        }
    }

    fn map_effects(&mut self, tile: (i32, i32), anchor: (i32, i32), scene: &mut Scene) {
        if let Some(extra) = self.extra.as_deref_mut() {
            extra.map_effects(tile, anchor, scene);
        }
    }

    fn has_player_at(&self, tile: (i32, i32)) -> bool {
        self.extra
            .as_ref()
            .is_some_and(|extra| extra.has_player_at(tile))
    }

    fn cell_override(
        &mut self,
        layer_index: usize,
        layer: &eostudio_core::schema::GraphicLayerDef,
        tile: (i32, i32),
        origin: (i32, i32),
        scene: &mut Scene,
    ) -> bool {
        self.extra
            .as_deref_mut()
            .is_some_and(|extra| extra.cell_override(layer_index, layer, tile, origin, scene))
    }

    fn post_map(&mut self, scene: &mut Scene) {
        if let Some(extra) = self.extra.as_deref_mut() {
            extra.post_map(scene);
        }
    }
}

/// Builds one map scene around an explicit view-space pixel `camera`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_scene_for_camera(
    map: &CoreMapDocument,
    project: &Project,
    source: &dyn BitmapSource,
    options: &MapRenderOptions,
    clock: &Clock,
    animate: bool,
    show_npcs: bool,
    show_items: bool,
    highlight: Option<(i32, i32)>,
    view_size: (i32, i32),
    camera: (f64, f64),
    zoom_percent: u16,
) -> (Scene, Camera) {
    let mut cache = MapSceneCache::new();
    build_scene_for_camera_cached(
        map,
        project,
        source,
        options,
        clock,
        animate,
        show_npcs,
        show_items,
        highlight,
        view_size,
        camera,
        zoom_percent,
        &mut cache,
    )
}

/// Builds one map scene around `camera` reusing a per-map spatial cache.
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_scene_for_camera_cached(
    map: &CoreMapDocument,
    project: &Project,
    source: &dyn BitmapSource,
    options: &MapRenderOptions,
    clock: &Clock,
    animate: bool,
    show_npcs: bool,
    show_items: bool,
    highlight: Option<(i32, i32)>,
    view_size: (i32, i32),
    camera: (f64, f64),
    zoom_percent: u16,
    cache: &mut MapSceneCache,
) -> (Scene, Camera) {
    let mut extra = NoExtraHooks;
    build_scene_for_camera_cached_with_hooks(
        map,
        project,
        source,
        options,
        clock,
        animate,
        show_npcs,
        show_items,
        highlight,
        view_size,
        camera,
        zoom_percent,
        cache,
        &mut extra,
    )
}

/// Like [`build_scene_for_camera_cached`], also running `extra` hooks inside
/// the real map scene so a caller (Paint's Client View) can draw a subject on
/// top of the map in client order. Existing map NPCs and ground items still
/// draw as usual.
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_scene_for_camera_cached_with_hooks(
    map: &CoreMapDocument,
    project: &Project,
    source: &dyn BitmapSource,
    options: &MapRenderOptions,
    clock: &Clock,
    _animate: bool,
    show_npcs: bool,
    show_items: bool,
    highlight: Option<(i32, i32)>,
    view_size: (i32, i32),
    camera: (f64, f64),
    zoom_percent: u16,
    cache: &mut MapSceneCache,
    extra: &mut dyn MapHooks,
) -> (Scene, Camera) {
    let zoom = zoom_percent.max(1);
    let zoom_i64 = i64::from(zoom);
    let view_w = ((i64::from(view_size.0.max(1)) * 100 + zoom_i64 - 1) / zoom_i64) as i32;
    let view_h = ((i64::from(view_size.1.max(1)) * 100 + zoom_i64 - 1) / zoom_i64) as i32;
    let view = IRect::new(
        camera.0.floor() as i32 - 2,
        camera.1.floor() as i32 - 2,
        view_w + 4,
        view_h + 4,
    );
    let Some(schema) = project.map_schema() else {
        return (Scene::new(), Camera::at(camera.0, camera.1, zoom));
    };
    cache.prepare_with_hidden(map, schema, source, &options.hidden_entity_layers);
    let index = cache.index();
    let mut hooks = MapSceneHooks::new(
        project,
        map,
        schema,
        index,
        show_npcs,
        show_items,
        source,
        options.preview.clone(),
        Some(extra),
    );
    let mut scene = eostudio_render::map::map_scene_with_index(
        map, schema, view, clock, source, options, &mut hooks, index,
    );
    if let Some(tile) = highlight {
        let center = options
            .center
            .unwrap_or_else(|| eostudio_render::map::default_view_center(schema, map));
        let origin = tile_to_view(center, tile);
        scene.sprites.push(Sprite::new(
            BitmapRef::new(EDITOR_MARKER_GFX, HIGHLIGHT_MARKER),
            origin,
        ));
    }
    (scene, Camera::at(camera.0, camera.1, zoom))
}

/// Builds one map scene for `view_size` logical pixels at `zoom_percent`,
/// centred on `options.center`.
#[allow(clippy::too_many_arguments, dead_code)]
pub(crate) fn build_scene_for_map(
    map: &CoreMapDocument,
    project: &Project,
    source: &dyn BitmapSource,
    options: &MapRenderOptions,
    clock: &Clock,
    animate: bool,
    show_npcs: bool,
    show_items: bool,
    highlight: Option<(i32, i32)>,
    view_size: (i32, i32),
    zoom_percent: u16,
) -> (Scene, Camera) {
    let Some(schema) = project.map_schema() else {
        return (Scene::new(), Camera::identity());
    };
    let center = options
        .center
        .unwrap_or_else(|| eostudio_render::map::default_view_center(schema, map));
    let camera = camera_for_center(view_size, center, zoom_percent);
    let mut world_options = options.clone();
    world_options.center = Some((0, 0));
    if world_options.warp_groups.is_none() {
        let display_name = eostudio_core::map_model::map_name(map, schema);
        let found_key = project
            .map_documents
            .iter()
            .find(|(_, document)| *document == map)
            .or_else(|| {
                project.map_documents.iter().find(|(_, document)| {
                    eostudio_core::map_model::map_name(document, schema) == display_name
                })
            })
            .map(|(key, _)| key.clone());
        let groups = match found_key {
            Some(key) => crate::map_edit::warps::map_warp_groups(project, schema, &key, map),
            None => crate::map_edit::warps::map_warp_groups_named(
                project,
                schema,
                eostudio_core::map_model::map_name(map, schema),
                map,
            ),
        };
        world_options.warp_groups = Some(std::sync::Arc::new(groups));
    }
    build_scene_for_camera(
        map,
        project,
        source,
        &world_options,
        clock,
        animate,
        show_npcs,
        show_items,
        highlight,
        view_size,
        camera,
        zoom_percent,
    )
}

fn arena_pairs_places(
    pairs: &[crate::arena_doc::ArenaPair],
) -> Vec<eostudio_formats::arenas::Place> {
    pairs
        .iter()
        .map(|(from, to)| eostudio_formats::arenas::Place {
            from_x: i64::from(from.0),
            from_y: i64::from(from.1),
            to_x: i64::from(to.0),
            to_y: i64::from(to.1),
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn rebuild_scene(
    ui: &mut Ui<Msg>,
    doc: &mut MapDocument,
    map: &CoreMapDocument,
    project: &Project,
    source: &AppBitmapSource,
) -> bool {
    let schema_for_preview = project.map_schema();
    let (grid_visible, entity_visible) = doc.visibility_vectors(schema_for_preview);
    let visibility = (grid_visible, entity_visible, doc.edit.active_layer.clone());
    if doc.scene_visibility.as_ref() != Some(&visibility) {
        doc.scene_visibility = Some(visibility);
        doc.scene_cache.invalidate();
    }
    let warp_groups = doc.warp_groups_cached(project, schema_for_preview, map);
    let arena_pairs = doc.arena_pairs(project);
    let key = doc.scene_key(schema_for_preview, arena_pairs.clone());
    if doc.last_build.as_ref() == Some(&key) {
        return false;
    }
    let mut options = doc.render_options(schema_for_preview);
    options.warp_groups = Some(warp_groups.clone());
    let hidden_entity_layers: Vec<String> = project
        .map_schema()
        .and_then(|schema| schema.map.as_ref())
        .map(|map_schema| {
            let active_entity_key = match &doc.edit.active_layer {
                layers::LayerId::Entity(key) => Some(key.as_str()),
                _ => None,
            };
            map_schema
                .entity_layers
                .iter()
                .filter(|layer| {
                    Some(layer.key.as_str()) != active_entity_key
                        && !doc
                            .edit
                            .entity_visible
                            .get(&layer.key)
                            .copied()
                            .unwrap_or(true)
                })
                .filter(|layer| {
                    map.entity_layers
                        .get(&layer.key)
                        .is_some_and(|records| !records.is_empty())
                })
                .map(|layer| layer.key.clone())
                .collect()
        })
        .unwrap_or_default();
    let warp_hidden = schema_for_preview
        .and_then(entity_layer_by_role_for_warp)
        .is_some_and(|key| hidden_entity_layers.iter().any(|hidden| hidden == &key));
    options.hidden_entity_layers = hidden_entity_layers;
    options.warp_visible = !warp_hidden;
    if doc.editable {
        options.warp_highlight = warp_highlight_for_doc(doc, schema_for_preview, &warp_groups);
    }
    if doc.show_walkability
        && let Some(schema) = schema_for_preview
    {
        let revision = project.walkability_revision();
        let stale = doc
            .walkability_cache
            .as_ref()
            .is_none_or(|(cached, key, _)| *cached != revision || key != &doc.key);
        if stale {
            let overlay = std::sync::Arc::new(crate::map_edit::walkability::compute(
                project, &doc.key, schema,
            ));
            doc.walkability_cache = Some((revision, doc.key.clone(), overlay));
        }
        options.walkability = doc
            .walkability_cache
            .as_ref()
            .map(|(_, _, overlay)| std::sync::Arc::clone(overlay));
    } else {
        options.walkability = None;
    }
    options.preview = if doc.editable {
        schema_for_preview.and_then(|schema| {
            if let Some(paste) = doc.edit.paste_preview {
                let tile = paste.tile?;
                let clipboard = doc.edit.paste_clipboard.as_ref()?;
                return crate::map_edit::clipboard::build_paste_preview(
                    project,
                    map,
                    schema,
                    doc,
                    clipboard,
                    tile,
                    doc.edit.paste_scope,
                );
            }
            crate::map_edit::preview::build_preview_cached(
                project,
                map,
                schema,
                &doc.edit,
                doc.hover_tile,
                options.show_npcs,
                options.show_items,
                &mut doc.fill_preview_cache,
            )
        })
    } else {
        None
    };
    let start = std::time::Instant::now();
    let show_npcs = options.show_npcs;
    let show_items = options.show_items;
    let (mut scene, camera) = build_scene_for_camera_cached(
        map,
        project,
        source,
        &options,
        &doc.clock,
        doc.animate,
        show_npcs,
        show_items,
        doc.highlight,
        doc.viewport_size,
        doc.camera,
        doc.zoom,
        &mut doc.scene_cache,
    );
    if let Some(selection) = doc.edit.selection {
        map_edit::select::append_selection_overlay(
            &mut scene,
            selection,
            doc.camera,
            doc.viewport_size,
            doc.zoom,
        );
    }
    if let Some(preview) = doc.edit.paste_preview {
        map_edit::clipboard::append_paste_preview(
            &mut scene,
            preview,
            doc.camera,
            doc.viewport_size,
            doc.zoom,
        );
    }
    if doc.show_arena && !arena_pairs.is_empty() {
        let places: Vec<eostudio_formats::arenas::Place> = arena_pairs_places(&arena_pairs);
        let (waiting, arena_marker) = crate::arena_doc::marker_bitmaps(source);
        crate::arena_doc::push_arena_markers(&mut scene, &places, waiting, arena_marker);
    }
    if let Some(canvas) = doc.arena_canvas {
        let show = doc.show_arena && crate::arena_doc::arena_for_map(project, &doc.key).is_some();
        if ui[canvas].is_visible() != show {
            ui[canvas].set_visible(show);
        }
        if show {
            let camera = doc.camera;
            let zoom = doc.zoom;
            let active = doc.hover_tile.and_then(|tile| {
                arena_pairs
                    .iter()
                    .position(|(from, to)| *from == tile || *to == tile)
            });
            let pairs = arena_pairs.clone();
            ui[canvas].draw(move |d| {
                crate::arena_doc::draw_arena_pairs(d, &pairs, active, camera, zoom);
            });
        } else {
            ui[canvas].clear();
        }
    }
    doc.last_build_ms = start.elapsed().as_secs_f64() * 1000.0;
    ui[doc.viewport].renderer_mut().set_scene(scene, camera);
    doc.last_build = Some(key);
    doc.build_count += 1;
    true
}

fn build_walkability_legend(
    ui: &mut Ui<Msg>,
    content: Handle<Panel>,
    visible: bool,
) -> Handle<Canvas<Msg>> {
    ui.add(
        content,
        Canvas::new()
            .align(Align::Bottom)
            .visible(visible)
            .color(ui.scheme().button_face)
            .accessible_name("Walkability legend")
            .accessible_description("Blocked tiles cannot be walked on. Npcs blocked tiles block Npcs. Unreachable tiles cannot be reached from a warp landing tile or the relog position.")
            .bounds(0, 0, 320, 24),
    )
}

fn draw_walkability_legend(ui: &mut Ui<Msg>, doc: &MapDocument) {
    let Some(legend) = doc.walkability_legend else {
        return;
    };
    if !doc.show_walkability {
        return;
    }
    let face = ui.scheme().button_face;
    let shadow = ui.scheme().button_shadow;
    let text_color = ui.scheme().window_text;
    ui[legend].set_color(Some(face));
    let labels: Vec<(&'static str, bevel::Color)> = WalkabilityKind::ALL
        .into_iter()
        .map(|kind| {
            let color = kind.color();
            (
                kind.label(),
                bevel::Color::new(color[0], color[1], color[2], 255),
            )
        })
        .collect();
    let widths: Vec<i32> = labels
        .iter()
        .map(|(label, _)| ui.text_size(label, false).width.max(8))
        .collect();
    ui[legend].draw(move |d| {
        let mut x = 8;
        for ((label, color), text_width) in labels.iter().zip(widths.iter()) {
            d.fill_rect(Rect::new(x, 7, 11, 11), *color);
            d.frame_rect(Rect::new(x, 7, 11, 11), shadow);
            d.text(Point::new(x + 16, 5), *label, text_color);
            x += 16 + *text_width + 18;
        }
    });
}

/// Redraws the map document's scheme-colored controls after a theme or color
/// scheme change. The map canvas itself keeps its content colors.
pub(crate) fn refresh_theme(ui: &mut Ui<Msg>, doc: &mut MapDocument, project: Option<&Project>) {
    if let Some(project) = project {
        sync_status_panel_widths(ui, doc, project);
        refit_status_panel_texts(ui, doc);
    }
    sync_controls(ui, doc);
    draw_warp_picture(ui, doc);
    crate::map_edit::layers::refresh_rows(ui, doc);
}

fn sync_controls(ui: &mut Ui<Msg>, doc: &MapDocument) {
    layers::sync(ui, doc);
    if let Some(legend) = doc.walkability_legend {
        if ui[legend].is_visible() != doc.show_walkability {
            ui[legend].set_visible(doc.show_walkability);
        }
        draw_walkability_legend(ui, doc);
    }
    if let Some(controls) = &doc.controls {
        if ui[controls.overlay_button].is_checked() != doc.show_editor_overlays {
            ui[controls.overlay_button].set_checked(doc.show_editor_overlays);
        }
        if ui[controls.animate_button].is_checked() != doc.animate {
            ui[controls.animate_button].set_checked(doc.animate);
        }
        if ui[controls.grid_button].is_checked() != doc.show_iso_grid {
            ui[controls.grid_button].set_checked(doc.show_iso_grid);
        }
        if ui[controls.specs_button].is_checked() != doc.show_specs {
            ui[controls.specs_button].set_checked(doc.show_specs);
        }
        let can_zoom_in = doc.zoom < *ZOOM_LEVELS.last().unwrap_or(&ZOOM_DEFAULT);
        let can_zoom_out = doc.zoom > ZOOM_LEVELS[0];
        if ui[controls.zoom_in_button].is_enabled() != can_zoom_in {
            ui[controls.zoom_in_button].set_enabled(can_zoom_in);
        }
        if ui[controls.zoom_out_button].is_enabled() != can_zoom_out {
            ui[controls.zoom_out_button].set_enabled(can_zoom_out);
        }
        let can_reset = doc.zoom != ZOOM_DEFAULT;
        if ui[controls.zoom_reset_button].is_enabled() != can_reset {
            ui[controls.zoom_reset_button].set_enabled(can_reset);
        }
        let caption = format!("{}%", doc.zoom);
        if ui[controls.zoom_label].caption() != caption {
            ui[controls.zoom_label].set_caption(caption);
        }
    }
    if ui[doc.viewport].is_animating() != doc.animate {
        ui[doc.viewport].set_animating(doc.animate);
    }
}

fn brush_warp_groups(doc: &MapDocument, schema: &Schema, groups: &WarpGroups) -> Vec<usize> {
    if !matches!(doc.edit.tool, tools::Tool::Brush | tools::Tool::Fill) {
        return Vec::new();
    }
    let layers::LayerId::Entity(layer_key) = &doc.edit.active_layer else {
        return Vec::new();
    };
    let Some(def) = schema.entity_layer(layer_key) else {
        return Vec::new();
    };
    if def.role.as_deref() != Some("warp") {
        return Vec::new();
    }
    let Some(record) = doc
        .edit
        .stamp(layer_key)
        .and_then(|stamp| stamp.selected_record())
    else {
        return Vec::new();
    };
    let Some(triple) = entity_coord_triples(def, record)
        .into_iter()
        .find(|triple| triple.table.as_deref() == Some("maps") || triple.table.is_none())
    else {
        return Vec::new();
    };
    let RefValue::Key(dest_key) = triple.map else {
        return Vec::new();
    };
    let dest_tile = (triple.x, triple.y);
    groups
        .groups()
        .iter()
        .filter(|group| {
            group.dest_map.as_deref() == Some(dest_key.as_str())
                && group.landing_tiles.contains(&dest_tile)
        })
        .map(|group| group.id)
        .collect()
}

fn warp_highlight_for_doc(
    doc: &MapDocument,
    schema: Option<&Schema>,
    groups: &WarpGroups,
) -> Option<WarpHighlight> {
    let mut ids = Vec::new();
    let mut pointed_tile = None;
    let mut pointed_kind = None;
    if let Some(tile) = doc.hover_tile {
        let sources = groups.groups_at_source(tile);
        let landings = groups.groups_at_landing(tile);
        if !sources.is_empty() || !landings.is_empty() {
            pointed_tile = Some(tile);
            pointed_kind = Some(if !sources.is_empty() {
                WarpPointKind::Warp
            } else {
                WarpPointKind::Landing
            });
            ids.extend(sources);
            ids.extend(landings);
        }
    }
    if let Some(tile) = doc.picked_warp_tile {
        ids.extend(groups.groups_at_source(tile));
        ids.extend(groups.groups_at_landing(tile));
    }
    if let Some(index) = doc.hovered_entity_warp
        && let Some(group_id) = groups.group_of(index)
    {
        ids.push(group_id);
    }
    if let Some(schema) = schema {
        ids.extend(brush_warp_groups(doc, schema, groups));
    }
    ids.sort_unstable();
    ids.dedup();
    if ids.is_empty() {
        return None;
    }
    Some(WarpHighlight {
        groups: ids,
        pointed_tile,
        pointed_kind,
    })
}

fn warp_hover_status_text(
    project: &Project,
    doc: &MapDocument,
    groups: &WarpGroups,
) -> Option<String> {
    let tile = doc.hover_tile?;
    let sources = groups.groups_at_source(tile);
    if let Some(&group_id) = sources.first()
        && let Some(group) = groups.group(group_id)
        && let Some(dest_map) = group.dest_map.as_deref()
        && let Ok(dest_key) = Key::new(dest_map)
    {
        let record = group
            .warps
            .iter()
            .filter_map(|&index| groups.records().get(index))
            .find(|record| record.source_tile == Some(tile))
            .or_else(|| {
                group
                    .warps
                    .first()
                    .and_then(|&index| groups.records().get(index))
            });
        if let Some(record) = record {
            let name = crate::display::map_name(project, &dest_key);
            let count = group.warps.len();
            let (noun, verb) = if count == 1 {
                ("warp", "leads")
            } else {
                ("warps", "lead")
            };
            return Some(format!(
                "Warp to {name} ({}, {}), {count} {noun} {verb} there",
                record.dest_tile.0, record.dest_tile.1
            ));
        }
    }
    let landings = groups.groups_at_landing(tile);
    if !landings.is_empty() {
        let count = landings
            .iter()
            .filter_map(|&group_id| groups.group(group_id))
            .flat_map(|group| group.warps.iter())
            .filter_map(|&index| groups.records().get(index))
            .filter(|record| record.local && record.dest_tile == tile)
            .count();
        if count > 0 {
            return Some(if count == 1 {
                "1 warp lands here".to_owned()
            } else {
                format!("{count} warps land here")
            });
        }
    }
    None
}

fn warp_picture_request_for_doc(
    doc: &MapDocument,
    project: &Project,
    groups: &WarpGroups,
) -> Option<WarpPictureRequest> {
    let tile = doc.hover_tile?;
    let source_groups = groups.groups_at_source(tile);
    if source_groups.is_empty() {
        return None;
    }
    for group_id in source_groups {
        let Some(group) = groups.group(group_id) else {
            continue;
        };
        let Some(dest_map_name) = group.dest_map.as_deref() else {
            continue;
        };
        let Ok(dest_map) = Key::new(dest_map_name) else {
            continue;
        };
        let record = group
            .warps
            .iter()
            .filter_map(|&index| groups.records().get(index))
            .find(|record| record.source_tile == Some(tile))
            .or_else(|| {
                group
                    .warps
                    .first()
                    .and_then(|&index| groups.records().get(index))
            })?;
        if group.local && tile_in_view(doc, record.dest_tile) {
            continue;
        }
        let map_name = crate::display::map_name(project, &dest_map);
        let count = group.warps.len();
        let caption = if count > 1 {
            format!(
                "{map_name} ({}, {}) - {count} warps",
                record.dest_tile.0, record.dest_tile.1
            )
        } else {
            format!(
                "{map_name} ({}, {})",
                record.dest_tile.0, record.dest_tile.1
            )
        };
        let mut avoid_tiles: Vec<(i32, i32)> = group
            .source_tiles
            .iter()
            .chain(group.landing_tiles.iter())
            .copied()
            .filter(|candidate| *candidate != tile)
            .collect();
        avoid_tiles.sort_by_key(|candidate| {
            let dx = i64::from(candidate.0) - i64::from(tile.0);
            let dy = i64::from(candidate.1) - i64::from(tile.1);
            (dx * dx + dy * dy, *candidate)
        });
        avoid_tiles.truncate(WARP_PICTURE_NEAR_TILES);
        return Some(WarpPictureRequest {
            key: WarpPictureKey {
                dest_map,
                landing_tiles: group.landing_tiles.clone(),
                local: group.local,
                revision: project.revision(),
            },
            caption,
            pointed_tile: tile,
            avoid_tiles,
        });
    }
    None
}

fn cancel_warp_picture_rest(ui: &mut Ui<Msg>, doc: &mut MapDocument) {
    if let Some((timer, _)) = doc.warp_picture_rest_timer.take() {
        ui.kill_timer(timer);
    }
}

fn draw_warp_picture(ui: &mut Ui<Msg>, doc: &mut MapDocument) {
    let Some(canvas) = doc.warp_picture_canvas else {
        return;
    };
    let Some(shown) = doc.warp_picture_shown.clone() else {
        if ui[canvas].is_visible() {
            ui[canvas].set_visible(false);
        }
        doc.warp_picture_last_rect = None;
        return;
    };
    let Some(rect) = warp_picture_rect_for(doc, &shown.request) else {
        if ui[canvas].is_visible() {
            ui[canvas].set_visible(false);
        }
        doc.warp_picture_last_rect = None;
        return;
    };
    doc.warp_picture_last_rect = Some(rect);
    let face = ui.scheme().button_face;
    let shadow = ui.scheme().button_shadow;
    let text = ui.scheme().window_text;
    let caption = shown.request.caption.clone();
    let picture = Rect::new(
        rect.x + 2,
        rect.y + 2,
        (rect.width - 4).max(1),
        (rect.height - 4 - WARP_PICTURE_CAPTION_HEIGHT).max(1),
    );
    let caption_at = Point::new(
        rect.x + 6,
        rect.y + rect.height - WARP_PICTURE_CAPTION_HEIGHT + 5,
    );
    let image = shown.image.clone();
    ui[canvas].set_visible(true);
    ui[canvas].set_accessible_description(format!("Destination preview: {caption}"));
    ui[canvas].draw(move |d| {
        d.fill_rect(rect, face);
        d.frame_rect(rect, shadow);
        if let Some(image) = image.as_ref() {
            d.image_stretched(picture, image);
        }
        d.frame_rect(picture, shadow);
        d.text(caption_at, caption.clone(), text);
    });
}

fn hide_warp_picture(ui: &mut Ui<Msg>, doc: &mut MapDocument) {
    cancel_warp_picture_rest(ui, doc);
    doc.warp_picture_request = None;
    doc.warp_picture_shown = None;
    draw_warp_picture(ui, doc);
}

fn schedule_warp_picture(
    ui: &mut Ui<Msg>,
    doc: &mut MapDocument,
    map: &CoreMapDocument,
    project: &Project,
) {
    if doc.warp_picture_canvas.is_none() || !doc.editable {
        return;
    }
    if doc.drag.is_some()
        || doc.edit.active_stroke.is_some()
        || doc.edit.selection_drag.is_some()
        || doc.edit.paste_preview.is_some()
    {
        hide_warp_picture(ui, doc);
        return;
    }
    let groups = doc.warp_groups_cached(project, project.map_schema(), map);
    let request = if doc.show_editor_overlays {
        warp_picture_request_for_doc(doc, project, &groups)
    } else {
        None
    };
    let Some(request) = request else {
        hide_warp_picture(ui, doc);
        return;
    };
    let same_candidate = doc.warp_picture_request.as_ref().is_some_and(|current| {
        current.key == request.key && current.pointed_tile == request.pointed_tile
    });
    if same_candidate {
        let shown_matches = doc.warp_picture_shown.as_ref().is_some_and(|shown| {
            shown.request.key == request.key && shown.request.pointed_tile == request.pointed_tile
        });
        if !shown_matches && doc.warp_picture_rest_timer.is_none() {
            doc.warp_picture_request = Some(request);
            start_warp_picture_rest_timer(ui, doc);
        } else if !shown_matches && doc.warp_picture_shown.is_some() {
            doc.warp_picture_shown = None;
            draw_warp_picture(ui, doc);
        }
        return;
    }
    hide_warp_picture(ui, doc);
    doc.warp_picture_request = Some(request);
    start_warp_picture_rest_timer(ui, doc);
}

fn start_warp_picture_rest_timer(ui: &mut Ui<Msg>, doc: &mut MapDocument) {
    cancel_warp_picture_rest(ui, doc);
    doc.warp_picture_token = doc.warp_picture_token.wrapping_add(1);
    let token = doc.warp_picture_token;
    let timer = ui.set_timer(
        WARP_PICTURE_REST,
        Msg::Map(MapMsg::WarpPictureRest {
            doc: DocKey::Map(doc.key.clone()),
            token,
        }),
    );
    doc.warp_picture_rest_timer = Some((timer, token));
}

fn rects_overlap(a: Rect, b: Rect) -> bool {
    a.x < b.right() && b.x < a.right() && a.y < b.bottom() && b.y < a.bottom()
}

fn rect_overlap_area(a: Rect, b: Rect) -> i64 {
    let width = i64::from(a.right().min(b.right()) - a.x.max(b.x));
    let height = i64::from(a.bottom().min(b.bottom()) - a.y.max(b.y));
    if width > 0 && height > 0 {
        width * height
    } else {
        0
    }
}

fn rect_distance_sq(a: Rect, b: Rect) -> i64 {
    let dx = if a.right() <= b.x {
        i64::from(b.x - a.right())
    } else if b.right() <= a.x {
        i64::from(a.x - b.right())
    } else {
        0
    };
    let dy = if a.bottom() <= b.y {
        i64::from(b.y - a.bottom())
    } else if b.bottom() <= a.y {
        i64::from(a.y - b.bottom())
    } else {
        0
    };
    dx * dx + dy * dy
}

const WARP_PICTURE_VIEW_MARGIN: i32 = 4;
const WARP_PICTURE_TILE_PADDING: i32 = 8;
const WARP_PICTURE_MAX_GAP: i32 = 16;
const WARP_PICTURE_MIN_WIDTH: i32 = 120;
const WARP_PICTURE_MIN_HEIGHT: i32 = 90;

fn try_warp_picture_rect(
    view: (i32, i32),
    pointed: Rect,
    avoid: &[Rect],
    width: i32,
    height: i32,
) -> Option<Rect> {
    let (vw, vh) = view;
    let margin = WARP_PICTURE_VIEW_MARGIN;
    let max_x = vw - margin - width;
    let max_y = vh - margin - height;
    if max_x < margin || max_y < margin {
        return None;
    }
    let forbidden = Rect::new(
        pointed.x - WARP_PICTURE_TILE_PADDING,
        pointed.y - WARP_PICTURE_TILE_PADDING,
        pointed.width + WARP_PICTURE_TILE_PADDING * 2,
        pointed.height + WARP_PICTURE_TILE_PADDING * 2,
    );
    let mut xs = Vec::new();
    let mut push_x = |x: i32| {
        let x = x.clamp(margin, max_x);
        if !xs.contains(&x) {
            xs.push(x);
        }
    };
    push_x(margin);
    push_x(max_x);
    push_x(forbidden.right());
    push_x(forbidden.x - width);
    push_x(pointed.x + pointed.width / 2 - width / 2);
    let mut ys = Vec::new();
    let mut push_y = |y: i32| {
        let y = y.clamp(margin, max_y);
        if !ys.contains(&y) {
            ys.push(y);
        }
    };
    push_y(margin);
    push_y(max_y);
    push_y(forbidden.bottom());
    push_y(forbidden.y - height);
    push_y(pointed.y + pointed.height / 2 - height / 2);

    let mut candidates = Vec::new();
    for &x in &xs {
        for &y in &ys {
            let rect = Rect::new(x, y, width, height);
            if rects_overlap(rect, forbidden) {
                continue;
            }
            let avoid_overlap: i64 = avoid
                .iter()
                .map(|other| rect_overlap_area(rect, *other))
                .sum();
            candidates.push((rect, avoid_overlap, rect_distance_sq(rect, pointed), 0usize));
        }
    }
    let max_gap_sq = i64::from(WARP_PICTURE_MAX_GAP) * i64::from(WARP_PICTURE_MAX_GAP);
    let comfortable: Vec<_> = candidates
        .iter()
        .copied()
        .filter(|(_, _, distance, _)| *distance <= max_gap_sq)
        .collect();
    let pool: &[_] = if comfortable.is_empty() {
        &candidates
    } else {
        &comfortable
    };
    // Prefer a clear side over one that covers another group tile, then the
    // side closest to the pointed tile; keep creation order as the tie-break.
    let mut best: Option<(i64, i64, Rect)> = None;
    for (rect, avoid_overlap, distance, _) in pool.iter().copied() {
        let candidate = (avoid_overlap, distance, rect);
        if best
            .as_ref()
            .is_none_or(|current| (candidate.0, candidate.1) < (current.0, current.1))
        {
            best = Some(candidate);
        }
    }
    best.map(|(_, _, rect)| rect)
}

/// Places the destination picture frame inside `view`, keeping the pointed
/// tile and 8 px around it clear. Another group tile only overlaps when no
/// comfortable side is free of it. When the full frame cannot sit beside the
/// pointed tile in a small view, the frame shrinks to the available strip.
pub(crate) fn place_warp_picture_rect(
    view: (i32, i32),
    pointed: Rect,
    avoid: &[Rect],
) -> Option<Rect> {
    let (vw, vh) = view;
    let margin = WARP_PICTURE_VIEW_MARGIN;
    let max_w = vw - margin * 2;
    let max_h = vh - margin * 2;
    if max_w < WARP_PICTURE_MIN_WIDTH || max_h < WARP_PICTURE_MIN_HEIGHT {
        return None;
    }
    let width = WARP_PICTURE_WIDTH.min(max_w);
    let height = WARP_PICTURE_HEIGHT.min(max_h);
    if let Some(rect) = try_warp_picture_rect(view, pointed, avoid, width, height) {
        return Some(rect);
    }
    let forbidden = Rect::new(
        pointed.x - WARP_PICTURE_TILE_PADDING,
        pointed.y - WARP_PICTURE_TILE_PADDING,
        pointed.width + WARP_PICTURE_TILE_PADDING * 2,
        pointed.height + WARP_PICTURE_TILE_PADDING * 2,
    );
    let horizontal = (forbidden.x - margin)
        .max(vw - margin - forbidden.right())
        .max(0);
    let vertical = (forbidden.y - margin)
        .max(vh - margin - forbidden.bottom())
        .max(0);
    let mut sizes = Vec::new();
    if horizontal >= WARP_PICTURE_MIN_WIDTH {
        sizes.push((width.min(horizontal), height));
    }
    if vertical >= WARP_PICTURE_MIN_HEIGHT {
        sizes.push((width, height.min(vertical)));
    }
    sizes.sort_by_key(|&(w, h)| std::cmp::Reverse(i64::from(w) * i64::from(h)));
    for (w, h) in sizes {
        if let Some(rect) = try_warp_picture_rect(view, pointed, avoid, w, h) {
            return Some(rect);
        }
    }
    None
}

fn warp_picture_rect_for(doc: &MapDocument, request: &WarpPictureRequest) -> Option<Rect> {
    let scale = f64::from(doc.zoom.max(1)) / 100.0;
    let half_w = (32.0 * scale).ceil() as i32;
    let half_h = (16.0 * scale).ceil() as i32;
    let tile_rect = |(tx, ty): (i32, i32)| {
        let (sx, sy) = doc.tile_screen_point((tx, ty));
        Rect::new(sx - half_w, sy - half_h, half_w * 2, half_h * 2)
    };
    let pointed_rect = tile_rect(request.pointed_tile);
    let avoid: Vec<Rect> = request
        .avoid_tiles
        .iter()
        .map(|&tile| tile_rect(tile))
        .collect();
    place_warp_picture_rect(doc.viewport_size, pointed_rect, &avoid)
}

#[derive(Default)]
struct WarpPictureHooks;

impl MapHooks for WarpPictureHooks {}

fn render_warp_picture(
    project: &Project,
    source: &AppBitmapSource,
    key: &WarpPictureKey,
) -> Option<bevel::Image> {
    let schema = project.map_schema()?;
    let map = project.map_documents.get(&key.dest_map)?;
    let width = WARP_PICTURE_IMAGE_WIDTH;
    let height = WARP_PICTURE_IMAGE_HEIGHT;
    let center = if key.landing_tiles.is_empty() {
        eostudio_render::map::default_view_center(schema, map)
    } else {
        let min_x = key.landing_tiles.iter().map(|tile| tile.0).min()?;
        let max_x = key.landing_tiles.iter().map(|tile| tile.0).max()?;
        let min_y = key.landing_tiles.iter().map(|tile| tile.1).min()?;
        let max_y = key.landing_tiles.iter().map(|tile| tile.1).max()?;
        ((min_x + max_x) / 2, (min_y + max_y) / 2)
    };
    let camera = camera_for_center((width, height), center, WARP_PICTURE_ZOOM);
    let zoom = i64::from(WARP_PICTURE_ZOOM);
    let view_w = ((i64::from(width) * 100 + zoom - 1) / zoom) as i32;
    let view_h = ((i64::from(height) * 100 + zoom - 1) / zoom) as i32;
    let view = IRect::new(
        camera.0.floor() as i32 - 2,
        camera.1.floor() as i32 - 2,
        view_w + 4,
        view_h + 4,
    );
    let layers = vec![
        true;
        schema
            .map
            .as_ref()
            .map(|map_schema| map_schema.graphic_layers.len())
            .unwrap_or(0)
    ];
    let options = MapRenderOptions {
        layers,
        show_editor_overlays: false,
        animate: false,
        center: Some((0, 0)),
        trap_reveal_timer: 0,
        show_specs: false,
        show_iso_grid: false,
        cursor_tile: None,
        show_npcs: false,
        show_items: false,
        preview: None,
        hidden_entity_layers: Vec::new(),
        walkability: None,
        warp_groups: None,
        warp_visible: false,
        warp_highlight: None,
        warp_landing_preview: Vec::new(),
        spec_opacity: SPEC_OPACITY_DEFAULT,
        marker_opacity: MARKER_OPACITY_DEFAULT,
    };
    let mut hooks = WarpPictureHooks;
    let mut scene = eostudio_render::map::map_scene(
        map,
        schema,
        view,
        &Clock::default(),
        source,
        &options,
        &mut hooks,
    );
    let fill = if key.local {
        WARP_FILL_LOCAL_MARKER
    } else {
        WARP_FILL_OTHER_MARKER
    };
    for &tile in &key.landing_tiles {
        let origin = tile_to_view((0, 0), tile);
        scene.sprites.push(Sprite {
            src: BitmapRef::new(EDITOR_MARKER_GFX, fill),
            src_rect: None,
            dst: origin,
            flip_x: false,
            blend: eostudio_render::Blend::Alpha(WARP_HIGHLIGHT_POINTED_ALPHA),
        });
        scene.sprites.push(Sprite {
            src: BitmapRef::new(EDITOR_MARKER_GFX, WARP_HIGHLIGHT_OUTLINE_MARKER),
            src_rect: None,
            dst: origin,
            flip_x: false,
            blend: eostudio_render::Blend::Keyed,
        });
    }
    let rgba = eostudio_render::rasterise(
        &scene,
        source,
        width as u32,
        height as u32,
        Camera::at(camera.0, camera.1, WARP_PICTURE_ZOOM),
    );
    bevel::Image::from_rgba(width as u32, height as u32, rgba.pixels).ok()
}

/// The rest timer after pointing at a warp destination fired.
pub(crate) fn handle_warp_picture_rest(
    app: &mut crate::app::App,
    ui: &mut Ui<Msg>,
    doc_key: &DocKey,
    token: u64,
) {
    let DocKey::Map(map_key) = doc_key else {
        return;
    };
    let Some(index) = app
        .documents
        .iter()
        .position(|document| &document.key == doc_key)
    else {
        return;
    };
    let Some(project) = app.open.as_ref().map(|open| open.project.clone()) else {
        return;
    };
    let Some(source) = app.bitmaps.as_ref().cloned() else {
        return;
    };
    let Some(map) = project.map_documents.get(map_key).cloned() else {
        return;
    };
    let Some(doc) = app.documents[index].map.as_mut() else {
        return;
    };
    let Some((timer, stored_token)) = doc.warp_picture_rest_timer else {
        return;
    };
    if stored_token != token {
        return;
    }
    doc.warp_picture_rest_timer = None;
    ui.kill_timer(timer);
    if doc.drag.is_some()
        || doc.edit.active_stroke.is_some()
        || doc.edit.selection_drag.is_some()
        || doc.edit.paste_preview.is_some()
    {
        doc.warp_picture_request = None;
        return;
    }
    let groups = doc.warp_groups_cached(&project, project.map_schema(), &map);
    let Some(live) = warp_picture_request_for_doc(doc, &project, &groups) else {
        hide_warp_picture(ui, doc);
        return;
    };
    let Some(saved) = doc.warp_picture_request.clone() else {
        return;
    };
    if live.key != saved.key || live.pointed_tile != saved.pointed_tile {
        hide_warp_picture(ui, doc);
        return;
    }
    let cached = doc
        .warp_picture_cache
        .iter()
        .find(|(key, _)| key == &live.key)
        .map(|(_, image)| image.clone());
    doc.warp_picture_shown = Some(ShownWarpPicture {
        request: live.clone(),
        image: cached.clone(),
    });
    if cached.is_none() && !doc.warp_picture_pending.contains(&live.key) {
        doc.warp_picture_pending.insert(live.key.clone());
        let key = live.key.clone();
        let doc_clone = doc_key.clone();
        let _ = ui.spawn(async move {
            let image = render_warp_picture(&project, &source, &key);
            Msg::Map(MapMsg::WarpPictureReady {
                doc: doc_clone,
                key,
                image,
            })
        });
    }
    draw_warp_picture(ui, doc);
}

/// A background destination picture finished rendering.
pub(crate) fn handle_warp_picture_ready(
    app: &mut crate::app::App,
    ui: &mut Ui<Msg>,
    doc_key: &DocKey,
    key: WarpPictureKey,
    image: Option<bevel::Image>,
) {
    let Some(index) = app
        .documents
        .iter()
        .position(|document| &document.key == doc_key)
    else {
        return;
    };
    let Some(doc) = app.documents[index].map.as_mut() else {
        return;
    };
    doc.warp_picture_pending.remove(&key);
    let Some(image) = image else {
        return;
    };
    doc.warp_picture_cache.retain(|(cached, _)| cached != &key);
    doc.warp_picture_cache
        .push_front((key.clone(), image.clone()));
    while doc.warp_picture_cache.len() > WARP_PICTURE_CACHE_LIMIT {
        doc.warp_picture_cache.pop_back();
    }
    if let Some(shown) = doc.warp_picture_shown.as_mut()
        && shown.request.key == key
    {
        shown.image = Some(image);
    }
    draw_warp_picture(ui, doc);
}

fn update_status(
    ui: &mut Ui<Msg>,
    doc: &mut MapDocument,
    project: &Project,
    map: &CoreMapDocument,
) {
    let widths = doc.status_content_widths;
    let tile_text = match doc.hover_tile {
        Some((x, y)) => format!("Tile ({x}, {y})"),
        None => format!("Center ({}, {})", doc.center.0, doc.center.1),
    };
    let tile_text = fit_status_text(ui, tile_text, widths[0]);
    let layer_text = fit_status_text(ui, active_layer_status(project, map, doc), widths[1]);
    let tool_text = fit_status_text(ui, tool_status_text(doc), widths[2]);
    let zoom_text = fit_status_text(ui, format!("Zoom {}%", doc.zoom), widths[3]);
    let warp_groups = doc.warp_groups_cached(project, project.map_schema(), map);
    let (context_full, context_variants) = context_status_variants(project, map, doc, &warp_groups);
    let available = status_specials_text_width(ui, doc);
    let context = context_variants
        .iter()
        .find(|text| ui.text_size(text, false).width <= available)
        .cloned()
        .unwrap_or_else(|| {
            let fallback = context_variants
                .last()
                .map(String::as_str)
                .unwrap_or(context_full.as_str());
            ellipsize_status(fallback, ((available / 6).max(1)) as usize)
        });
    let compact = context != context_full;
    doc.status_full_context = context_full;
    doc.status_context_compact = compact;
    if doc.last_tile_status != tile_text {
        ui[doc.status].set_text(PANEL_TILE, tile_text.clone());
        doc.last_tile_status = tile_text;
    }
    if doc.last_layer_status != layer_text {
        ui[doc.status].set_text(PANEL_LAYER, layer_text.clone());
        doc.last_layer_status = layer_text;
    }
    if doc.last_tool_status != tool_text {
        ui[doc.status].set_text(PANEL_TOOL, tool_text.clone());
        doc.last_tool_status = tool_text;
    }
    if doc.last_specials_status != context {
        ui[doc.status].set_text(PANEL_SPECIALS, context.clone());
        doc.last_specials_status = context;
    }
    if doc.last_zoom_status != zoom_text {
        ui[doc.status].set_text(PANEL_ZOOM, zoom_text.clone());
        doc.last_zoom_status = zoom_text;
    }
    sync_cursor(ui, doc, project);
}

fn tool_status_text(doc: &MapDocument) -> String {
    format!("{} {}", doc.edit.tool.label(), doc.edit.shape.summary())
}

fn ellipsize_status(text: &str, max_chars: usize) -> String {
    let max_chars = max_chars.max(1);
    let mut chars = text.chars();
    let head: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_none() || max_chars == 1 {
        head
    } else {
        let mut out: String = head.chars().take(max_chars - 1).collect();
        out.push('\u{2026}');
        out
    }
}

fn active_layer_status(project: &Project, map: &CoreMapDocument, doc: &MapDocument) -> String {
    let Some(schema) = project.map_schema() else {
        return "Layer".to_owned();
    };
    let label = match &doc.edit.active_layer {
        layers::LayerId::Graphic(key) => schema.graphic_layer(key).map(|def| def.label.clone()),
        layers::LayerId::Grid(key) => schema.grid_layer(key).map(|def| def.label.clone()),
        layers::LayerId::Entity(key) => schema
            .entity_layer(key)
            .map(crate::display::entity_layer_label),
    }
    .filter(|label| !label.trim().is_empty())
    .unwrap_or_else(|| doc.edit.active_layer.key().to_owned());
    let Some(tile) = doc.hover_tile else {
        return format!("Layer: {label}");
    };
    let value = match &doc.edit.active_layer {
        layers::LayerId::Graphic(key) => schema.graphic_layer(key).map(|def| {
            let value =
                graphic_cell(map, key, tile.0, tile.1).unwrap_or_else(|| layer_fill_tile(map, def));
            if value > 0 {
                format!("{label}: {value}")
            } else {
                format!("{label}: empty")
            }
        }),
        layers::LayerId::Grid(key) => {
            schema
                .grid_layer(key)
                .map(|def| match grid_cell(map, key, tile.0, tile.1) {
                    Some(value) => {
                        let number = enum_value_i32(schema, &def.enum_name, &value);
                        format!("{label}: {}", spec_label(schema, number))
                    }
                    None => format!("{label}: empty"),
                })
        }
        layers::LayerId::Entity(key) => schema.entity_layer(key).map(|def| {
            let records = entity_cell_records(map, def, tile.0, tile.1);
            if records.is_empty() {
                format!("{label}: none")
            } else {
                let mut summary = crate::map_edit::entity_list::describe_entity(
                    project,
                    schema,
                    def,
                    &records[0],
                );
                if records.len() > 1 {
                    summary.push_str(&format!(" +{}", records.len() - 1));
                }
                format!("{label}: {}", ellipsize_status(&summary, 24))
            }
        }),
    };
    value.unwrap_or_else(|| format!("Layer: {label}"))
}

/// The widest of the candidate texts in the active theme's UI font.
fn widest_status_text(ui: &Ui<Msg>, candidates: impl IntoIterator<Item = String>) -> String {
    let mut best = String::new();
    let mut best_width = -1;
    for candidate in candidates {
        let width = ui.text_size(&candidate, false).width;
        if width > best_width {
            best = candidate;
            best_width = width;
        }
    }
    best
}

/// The widest text each fixed map status panel can show: the largest tile or
/// centre coordinate, the longest layer label with its longest value, the
/// widest tool and brush shape, and the largest zoom level.
fn map_status_widest_texts(ui: &Ui<Msg>, project: &Project) -> [String; 4] {
    let max = eostudio_core::schema::EO_CHAR_MAX;
    let tile = widest_status_text(
        ui,
        [
            format!("Center ({max}, {max})"),
            format!("Tile ({max}, {max})"),
        ],
    );
    let mut layer_candidates = vec!["Layer".to_owned()];
    if let Some(schema) = project.map_schema()
        && let Some(map_schema) = schema.map.as_ref()
    {
        for def in &map_schema.graphic_layers {
            let label = if def.label.trim().is_empty() {
                def.key.as_str()
            } else {
                def.label.as_str()
            };
            layer_candidates.push(format!("Layer: {label}"));
            layer_candidates.push(format!("{label}: 64008"));
            layer_candidates.push(format!("{label}: empty"));
        }
        for def in &map_schema.grid_layers {
            let label = if def.label.trim().is_empty() {
                def.key.as_str()
            } else {
                def.label.as_str()
            };
            layer_candidates.push(format!("Layer: {label}"));
            layer_candidates.push(format!("{label}: empty"));
            layer_candidates.push(format!("{label}: spec 64008"));
            let variants = crate::display::enum_variants(schema, &def.enum_name);
            for variant in crate::display::enum_display_labels(schema, &def.enum_name, &variants) {
                layer_candidates.push(format!("{label}: {variant}"));
            }
        }
        for def in &map_schema.entity_layers {
            let label = crate::display::entity_layer_label(def);
            layer_candidates.push(format!("Layer: {label}"));
            layer_candidates.push(format!("{label}: 64008"));
            layer_candidates.push(format!("{label}: none"));
        }
    }
    let layer = widest_status_text(ui, layer_candidates);
    let tool = widest_status_text(
        ui,
        tools::Tool::ALL.into_iter().flat_map(|tool| {
            ["1×1", "2×2", "3×3", "5×5", "Custom"]
                .into_iter()
                .map(move |shape| format!("{} {shape}", tool.label()))
        }),
    );
    let zoom = format!(
        "Zoom {}%",
        ZOOM_LEVELS.last().copied().unwrap_or(ZOOM_DEFAULT)
    );
    [tile, layer, tool, zoom]
}

/// Sizes the fixed map status panels from their widest measured text plus the
/// active theme's panel padding, keeping the configured width convention
/// where every non-first panel includes the gap before it. Widths are
/// recomputed on a theme switch as well as at document build.
fn sync_status_panel_widths(ui: &mut Ui<Msg>, doc: &mut MapDocument, project: &Project) {
    let widest = map_status_widest_texts(ui, project);
    let metrics = ui.theme_metrics();
    let mut content_widths = [0; 4];
    let mut targets = Vec::with_capacity(4);
    for (slot, (panel, interior)) in [
        (PANEL_TILE, false),
        (PANEL_LAYER, true),
        (PANEL_TOOL, true),
        (PANEL_ZOOM, true),
    ]
    .into_iter()
    .enumerate()
    {
        let text_width = ui.text_size(&widest[slot], false).width;
        content_widths[slot] = text_width;
        let configured = text_width
            + 2 * metrics.status_text_left
            + if interior { metrics.status_gap } else { 0 };
        targets.push((panel, configured));
    }
    for (panel, width) in targets {
        if ui[doc.status].panel_width(panel) != Some(width) {
            ui[doc.status].set_panel_width(panel, width);
        }
    }
    doc.status_content_widths = content_widths;
}

/// Shortens text with an ellipsis until it fits `max_width` in the active UI
/// font.
fn fit_status_text(ui: &Ui<Msg>, text: String, max_width: i32) -> String {
    if max_width <= 0 {
        return String::new();
    }
    if ui.text_size(&text, false).width <= max_width {
        return text;
    }
    let mut chars: Vec<char> = text.chars().collect();
    while !chars.is_empty() {
        chars.pop();
        let candidate: String = chars.iter().collect::<String>() + "\u{2026}";
        if ui.text_size(&candidate, false).width <= max_width {
            return candidate;
        }
    }
    String::new()
}

/// Re-fits the currently shown fixed panel texts after a theme switch changes
/// the measured panel widths.
fn refit_status_panel_texts(ui: &mut Ui<Msg>, doc: &mut MapDocument) {
    let widths = doc.status_content_widths;
    for (slot, panel) in [
        (0, PANEL_TILE),
        (1, PANEL_LAYER),
        (2, PANEL_TOOL),
        (3, PANEL_ZOOM),
    ] {
        let current = ui[doc.status].text(panel).unwrap_or("").to_owned();
        let fitted = fit_status_text(ui, current.clone(), widths[slot]);
        if fitted != current {
            ui[doc.status].set_text(panel, fitted);
            match panel {
                PANEL_TILE => doc.last_tile_status.clear(),
                PANEL_LAYER => doc.last_layer_status.clear(),
                PANEL_TOOL => doc.last_tool_status.clear(),
                PANEL_ZOOM => doc.last_zoom_status.clear(),
                _ => {}
            }
        }
    }
}

/// Width available to the context panel's text inside the map status strip.
fn status_specials_text_width(ui: &Ui<Msg>, doc: &MapDocument) -> i32 {
    let Some(rect) = ui.widget_rect(doc.status) else {
        return i32::MAX;
    };
    if rect.width <= 0 {
        return i32::MAX;
    }
    let metrics = ui.theme_metrics();
    let fixed: i32 = [PANEL_TILE, PANEL_LAYER, PANEL_TOOL, PANEL_ZOOM]
        .iter()
        .filter_map(|&panel| ui[doc.status].panel_width(panel))
        .sum();
    let specials = (rect.width - fixed - metrics.status_gap).max(0);
    (specials - 2 * metrics.status_text_left).max(0)
}

/// Context status variants from full text to short forms for a narrow strip.
fn context_status_variants(
    project: &Project,
    map: &CoreMapDocument,
    doc: &MapDocument,
    warp_groups: &WarpGroups,
) -> (String, Vec<String>) {
    let select = doc.edit.tool == tools::Tool::Select;
    let scope_note = if select {
        format!(" · Layers: {}", doc.edit.clipboard_scope.label())
    } else {
        String::new()
    };
    if let Some(preview) = doc.edit.paste_preview {
        let exact = if doc.edit.paste_exact_replace {
            " · Exact Replace"
        } else {
            " · skips empty"
        };
        return match preview.tile {
            Some((x, y)) => {
                let full = format!(
                    "Paste {}×{} at ({x}, {y}){exact} · Esc cancels{scope_note}",
                    preview.width, preview.height
                );
                let variants = vec![
                    full.clone(),
                    format!(
                        "Paste {}×{} at ({x}, {y}) · Esc",
                        preview.width, preview.height
                    ),
                    format!("Paste {}×{} · Esc", preview.width, preview.height),
                    format!("Paste {}×{}", preview.width, preview.height),
                ];
                (full, variants)
            }
            None => {
                let full = format!(
                    "Paste {}×{}{exact} · click to place · Esc cancels{scope_note}",
                    preview.width, preview.height
                );
                let variants = vec![
                    full.clone(),
                    format!("Paste {}×{} · click · Esc", preview.width, preview.height),
                    format!("Paste {}×{} · click", preview.width, preview.height),
                    format!("Paste {}×{}", preview.width, preview.height),
                ];
                (full, variants)
            }
        };
    }
    if let Some(status) = warp_hover_status_text(project, doc, warp_groups) {
        return (status.clone(), vec![status]);
    }
    if let Some(selection) = doc.edit.selection {
        let full = format!(
            "Selection {}×{} · {} · Del{scope_note}",
            selection.width(),
            selection.height(),
            crate::shortcuts::command_plus("C/X/V"),
        );
        let variants = vec![
            full.clone(),
            format!(
                "Selection {}×{} · Del",
                selection.width(),
                selection.height()
            ),
            format!("Selection {}×{}", selection.width(), selection.height()),
        ];
        return (full, variants);
    }
    if select {
        let full = format!("{SELECT_HINT}{scope_note}");
        let variants = vec![
            full.clone(),
            "Drag to select · Esc".to_owned(),
            "Drag · Esc clears".to_owned(),
            "Drag · Esc".to_owned(),
        ];
        return (full, variants);
    }
    if let Some(schema) = project.map_schema()
        && let Some(reason) = crate::map_edit::paint_block_reason(schema, &doc.edit)
    {
        return (reason.clone(), vec![reason]);
    }
    let status_tile = doc.hover_tile.or(doc.selected_tile);
    let specials = match &doc.hover_detail {
        Some(detail) if doc.hover_tile.is_some() && detail.tile == doc.hover_tile => {
            detail.specials.clone()
        }
        _ => match status_tile {
            Some(tile) => describe_tile(project, map, tile),
            None => String::new(),
        },
    };
    let full = if specials == "—" {
        String::new()
    } else {
        specials
    };
    (full.clone(), vec![full])
}

/// Applies the pointer shape for the active tool, selection handle and pan.
fn sync_cursor(ui: &mut Ui<Msg>, doc: &mut MapDocument, project: &Project) {
    let blocked = project
        .map_schema()
        .is_some_and(|schema| crate::map_edit::paint_block_reason(schema, &doc.edit).is_some());
    let cursor = if doc.drag.is_some() {
        Cursor::Grabbing
    } else if doc.edit.paste_preview.is_some() {
        Cursor::Crosshair
    } else if blocked {
        Cursor::NoDrop
    } else {
        match doc.edit.tool {
            tools::Tool::Brush
            | tools::Tool::Eraser
            | tools::Tool::Fill
            | tools::Tool::EyeDropper => Cursor::Crosshair,
            tools::Tool::Select => crate::map_edit::select::cursor_for(doc),
        }
    };
    if doc.last_cursor != cursor {
        ui[doc.viewport].set_cursor(cursor);
        doc.last_cursor = cursor;
    }
}

fn update_hover(
    ui: &mut Ui<Msg>,
    doc: &mut MapDocument,
    map: &CoreMapDocument,
    project: &Project,
    source: &AppBitmapSource,
) {
    update_hover_inner(ui, doc, map, project, source, false);
}

fn update_hover_inner(
    ui: &mut Ui<Msg>,
    doc: &mut MapDocument,
    map: &CoreMapDocument,
    project: &Project,
    source: &AppBitmapSource,
    force_rebuild: bool,
) {
    let tile = doc
        .last_pointer
        .map(|point| doc.stack_hit_tile(map, project, source, point));
    let tile_changed = doc.hover_tile != tile;
    doc.hover_tile = tile;
    if tile_changed || force_rebuild {
        rebuild_scene(ui, doc, map, project, source);
    }
    if doc.hover_detail.as_ref().map(|detail| detail.tile) != Some(tile) {
        let hint = tile
            .map(|tile| hover_text(project, map, tile))
            .unwrap_or_default();
        let specials = match tile {
            Some(tile) => describe_tile(project, map, tile),
            None => "—".to_owned(),
        };
        doc.hover_detail = Some(HoverDetail {
            tile,
            hint,
            specials,
        });
    }
    let hint = doc
        .hover_detail
        .as_ref()
        .map(|detail| detail.hint.clone())
        .unwrap_or_default();
    if hint != doc.last_hint {
        ui[doc.viewport].set_accessible_description(hint.clone());
        doc.last_hint = hint;
    }
    update_status(ui, doc, project, map);
}

/// Where a map viewer's widget messages are routed: to an open map
/// document, or to the modal coordinate picker.
#[derive(Debug, Clone)]
pub(crate) enum MapMessageTarget {
    Document(DocKey),
    Picker,
}

impl MapMessageTarget {
    fn mouse(&self, event: MouseEvent) -> Msg {
        match self {
            Self::Document(doc) => Msg::Map(MapMsg::Mouse {
                doc: doc.clone(),
                event,
            }),
            Self::Picker => Msg::CoordPicker(CoordPickerMsg::Mouse { event }),
        }
    }

    fn key(&self, event: KeyEvent) -> Msg {
        match self {
            Self::Document(doc) => Msg::Map(MapMsg::Key {
                doc: doc.clone(),
                event,
            }),
            Self::Picker => Msg::CoordPicker(CoordPickerMsg::Key { event }),
        }
    }

    fn resize(&self, size: Size) -> Msg {
        match self {
            Self::Document(doc) => Msg::Map(MapMsg::Resize {
                doc: doc.clone(),
                size,
            }),
            Self::Picker => Msg::CoordPicker(CoordPickerMsg::Resize { size }),
        }
    }

    fn frame(&self, since: Duration) -> Msg {
        match self {
            Self::Document(doc) => Msg::Map(MapMsg::Frame {
                doc: doc.clone(),
                since,
            }),
            Self::Picker => Msg::CoordPicker(CoordPickerMsg::Frame { since }),
        }
    }

    #[allow(dead_code)]
    fn toggle_layer(&self, layer: LayerToggle, visible: bool) -> Msg {
        match self {
            Self::Document(doc) => Msg::Map(MapMsg::ToggleLayer {
                doc: doc.clone(),
                layer,
                visible,
            }),
            Self::Picker => Msg::CoordPicker(CoordPickerMsg::ToggleLayer { layer, visible }),
        }
    }

    fn toggle_overlays(&self, visible: bool) -> Msg {
        match self {
            Self::Document(doc) => Msg::Map(MapMsg::ToggleOverlays {
                doc: doc.clone(),
                visible,
            }),
            Self::Picker => Msg::CoordPicker(CoordPickerMsg::ToggleOverlays { visible }),
        }
    }

    fn toggle_animate(&self, animate: bool) -> Msg {
        match self {
            Self::Document(doc) => Msg::Map(MapMsg::ToggleAnimate {
                doc: doc.clone(),
                animate,
            }),
            Self::Picker => Msg::CoordPicker(CoordPickerMsg::ToggleAnimate { animate }),
        }
    }

    fn toggle_grid(&self, visible: bool) -> Msg {
        match self {
            Self::Document(doc) => Msg::Map(MapMsg::ToggleGrid {
                doc: doc.clone(),
                visible,
            }),
            Self::Picker => Msg::CoordPicker(CoordPickerMsg::ToggleGrid { visible }),
        }
    }

    fn toggle_specs(&self, visible: bool) -> Msg {
        match self {
            Self::Document(doc) => Msg::Map(MapMsg::ToggleSpecs {
                doc: doc.clone(),
                visible,
            }),
            Self::Picker => Msg::CoordPicker(CoordPickerMsg::ToggleSpecs { visible }),
        }
    }

    fn zoom_out(&self) -> Msg {
        match self {
            Self::Document(doc) => Msg::Map(MapMsg::ZoomOut { doc: doc.clone() }),
            Self::Picker => Msg::CoordPicker(CoordPickerMsg::ZoomOut),
        }
    }

    fn zoom_in(&self) -> Msg {
        match self {
            Self::Document(doc) => Msg::Map(MapMsg::ZoomIn { doc: doc.clone() }),
            Self::Picker => Msg::CoordPicker(CoordPickerMsg::ZoomIn),
        }
    }

    fn zoom_actual(&self) -> Msg {
        match self {
            Self::Document(doc) => Msg::Map(MapMsg::ZoomActual { doc: doc.clone() }),
            Self::Picker => Msg::CoordPicker(CoordPickerMsg::ZoomActual),
        }
    }

    fn highlight_expired(&self, token: u64) -> Option<Msg> {
        match self {
            Self::Document(doc) => Some(Msg::Map(MapMsg::HighlightExpired {
                doc: doc.clone(),
                token,
            })),
            Self::Picker => None,
        }
    }
}

fn map_edit_button(doc_key: Option<&DocKey>, edit: map_edit::MapEditMsg) -> Msg {
    match doc_key {
        Some(doc) => Msg::Map(MapMsg::Edit {
            doc: doc.clone(),
            edit,
        }),
        None => Msg::Help(crate::msg::HelpMsg::MessageBoxClosed),
    }
}

/// Builds the map document widgets inside `dock`.
#[allow(clippy::too_many_arguments)]
#[allow(dead_code)]
pub fn build_map_document(
    ui: &mut Ui<Msg>,
    dock: Handle<DockHost<Msg>>,
    key: &Key,
    project: &Project,
    source: &AppBitmapSource,
    initial_center: Option<(i32, i32)>,
    highlight: Option<(i32, i32)>,
    view: &MapViewState,
) -> (Handle<DockPanel>, MapDocument) {
    build_map_document_with_thumbs(
        ui,
        dock,
        key,
        project,
        source,
        initial_center,
        highlight,
        view,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn build_map_document_with_thumbs(
    ui: &mut Ui<Msg>,
    dock: Handle<DockHost<Msg>>,
    key: &Key,
    project: &Project,
    source: &AppBitmapSource,
    initial_center: Option<(i32, i32)>,
    highlight: Option<(i32, i32)>,
    view: &MapViewState,
    thumbs: Option<&ThumbService>,
) -> (Handle<DockPanel>, MapDocument) {
    let name = crate::display::map_name(project, key);
    let doc_key = DocKey::Map(key.clone());
    let panel_id = doc_key.panel_id();
    let content = Panel::new().bevel_outer(Bevel::None);
    let (panel, content) =
        ui.dock_document(dock, DockPanel::new(name.as_str()).id(panel_id), content);
    let document = build_map_view_inner(
        ui,
        content,
        key,
        project,
        source,
        initial_center,
        highlight,
        view,
        MapMessageTarget::Document(doc_key),
        true,
        thumbs,
    );
    (panel, document)
}

/// Builds the shared map viewer (toolbar for the modal picker, status bar,
/// in the application main toolbar and omit the document toolbar row.
const SHAPE_EDITOR_W: i32 = 204;
const SHAPE_EDITOR_H: i32 = 232;
const SHAPE_EDITOR_CELL: i32 = 24;
const SHAPE_EDITOR_STEP: i32 = 28;

#[derive(Debug)]
pub struct BrushShapeDialog {
    pub form: bevel::FormId,
    pub doc: DocKey,
    pub cells: Vec<Handle<Button<Msg>>>,
    #[allow(dead_code)] // kept for tests and future sync
    pub reset: Handle<Button<Msg>>,
    pub summary: Handle<Label>,
}

fn brush_cell_direction(dx: i32, dy: i32) -> String {
    if dx == 0 && dy == 0 {
        return "center, the cursor tile".to_owned();
    }
    let mut parts = Vec::new();
    if dy < 0 {
        parts.push(format!("{} up", -dy));
    } else if dy > 0 {
        parts.push(format!("{dy} down"));
    }
    if dx < 0 {
        parts.push(format!("{} left", -dx));
    } else if dx > 0 {
        parts.push(format!("{dx} right"));
    }
    parts.join(" and ")
}

/// Opens the 5×5 Brush Shape editor for the active map document. Each cell
/// toggle applies immediately to the document's brush shape (D33).
pub fn open_brush_shape_editor(
    ui: &mut Ui<Msg>,
    owner: bevel::FormId,
    doc_key: &DocKey,
    shape: &tools::BrushShape,
) -> BrushShapeDialog {
    let mut form = ui
        .form()
        .caption("Brush Shape")
        .client_size(SHAPE_EDITOR_W, SHAPE_EDITOR_H)
        .border(bevel::BorderStyle::Dialog)
        .modal(owner)
        .centered();
    let form_id = form.id();
    form = form.on_result(move |_| Msg::Map(MapMsg::BrushShapeResult { form: form_id }));
    form.add(
        Label::new("Toggle the 5×5 brush shape; the center is the cursor tile.")
            .show_accel_char(false)
            .word_wrap(true)
            .bounds(12, 8, SHAPE_EDITOR_W - 24, 28),
    );
    let grid_x = (SHAPE_EDITOR_W
        - (SHAPE_EDITOR_CELL * 5 + (SHAPE_EDITOR_STEP - SHAPE_EDITOR_CELL) * 4))
        / 2;
    let mut cells = Vec::with_capacity(25);
    for dy in -2..=2 {
        for dx in -2..=2 {
            let x = grid_x + (dx + 2) * SHAPE_EDITOR_STEP;
            let y = 40 + (dy + 2) * SHAPE_EDITOR_STEP;
            let doc = doc_key.clone();
            let row = dy + 3;
            let column = dx + 3;
            let name = format!("Brush cell row {row}, column {column}");
            let hint = format!(
                "Row {row}, column {column}: {}",
                brush_cell_direction(dx, dy)
            );
            let cell = form.add(
                Button::new("")
                    .accessible_name(name)
                    .toggle(true)
                    .checked(shape.get(dx, dy))
                    .hint(hint)
                    .bounds(x, y, SHAPE_EDITOR_CELL, SHAPE_EDITOR_CELL)
                    .on_toggle(move |_| {
                        Msg::Map(MapMsg::Edit {
                            doc: doc.clone(),
                            edit: map_edit::MapEditMsg::ToggleShapeCell { dx, dy },
                        })
                    }),
            );
            cells.push(cell);
        }
    }
    let summary = form.add(
        Label::new(format!("Shape: {}", shape.summary()))
            .show_accel_char(false)
            .hint("The current brush shape")
            .bounds(12, 179, SHAPE_EDITOR_W - 24, 14),
    );
    let reset_doc = doc_key.clone();
    let reset = form.add(
        Button::new("Reset")
            .hint("Reset the brush shape to the default 1×1 center cell")
            .bounds(12, SHAPE_EDITOR_H - 35, 75, 23)
            .on_click(Msg::Map(MapMsg::Edit {
                doc: reset_doc,
                edit: map_edit::MapEditMsg::ResetShape,
            })),
    );
    form.add(
        Button::new("Close")
            .default(true)
            .cancel(true)
            .modal_result(bevel::ModalResult::Ok)
            .bounds(SHAPE_EDITOR_W - 12 - 75, SHAPE_EDITOR_H - 35, 75, 23),
    );
    if let Some(center) = cells.get(12) {
        ui.focus(*center);
    }
    BrushShapeDialog {
        form: form_id,
        doc: doc_key.clone(),
        cells,
        reset,
        summary,
    }
}

/// Keeps the open Brush Shape dialog's cells and summary in sync with `shape`.
pub fn sync_brush_shape_dialog(
    ui: &mut Ui<Msg>,
    dialog: &BrushShapeDialog,
    shape: &tools::BrushShape,
) {
    for dy in -2..=2 {
        for dx in -2..=2 {
            let index = ((dy + 2) * 5 + (dx + 2)) as usize;
            if let Some(cell) = dialog.cells.get(index) {
                let checked = shape.get(dx, dy);
                if ui[*cell].is_checked() != checked {
                    ui[*cell].set_checked(checked);
                }
            }
        }
    }
    let text = format!("Shape: {}", shape.summary());
    if ui[dialog.summary].caption() != text {
        ui[dialog.summary].set_caption(text);
    }
}

/// Sets the active map's tool from the main toolbar.
pub fn set_tool(
    ui: &mut Ui<Msg>,
    doc: &mut MapDocument,
    map: &CoreMapDocument,
    project: &Project,
    source: &AppBitmapSource,
    tool: tools::Tool,
) {
    if doc.edit.tool == tool {
        return;
    }
    hide_warp_picture(ui, doc);
    doc.edit.tool = tool;
    doc.last_build = None;
    sync_controls(ui, doc);
    rebuild_scene(ui, doc, map, project, source);
    update_status(ui, doc, project, map);
}

/// Applies a brush shape preset from the main-toolbar dropdown.
pub fn set_brush_shape_preset(doc: &mut MapDocument, size: i32) {
    doc.edit.shape = tools::BrushShape::preset(size);
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn build_map_view_into(
    ui: &mut Ui<Msg>,
    content: Handle<Panel>,
    key: &Key,
    project: &Project,
    source: &AppBitmapSource,
    initial_center: Option<(i32, i32)>,
    highlight: Option<(i32, i32)>,
    view: &MapViewState,
    target: MapMessageTarget,
) -> MapDocument {
    build_map_view_inner(
        ui,
        content,
        key,
        project,
        source,
        initial_center,
        highlight,
        view,
        target,
        false,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn build_map_view_inner(
    ui: &mut Ui<Msg>,
    content: Handle<Panel>,
    key: &Key,
    project: &Project,
    source: &AppBitmapSource,
    initial_center: Option<(i32, i32)>,
    highlight: Option<(i32, i32)>,
    view: &MapViewState,
    target: MapMessageTarget,
    editable: bool,
    _thumbs: Option<&ThumbService>,
) -> MapDocument {
    let map = project.map_documents.get(key);
    let schema = project.map_schema();
    let definitions: Vec<&eostudio_core::schema::GraphicLayerDef> = schema
        .and_then(|schema| schema.map.as_ref())
        .map(|map| map.graphic_layers.iter().collect())
        .unwrap_or_default();
    let editing_doc_key = match &target {
        MapMessageTarget::Document(doc) => Some(doc.clone()),
        MapMessageTarget::Picker => None,
    };

    let mut edit_state = map_edit::EditState::new(schema);
    edit_state.map_key = Some(key.clone());
    if let Some(project_map_schema) = schema {
        edit_state.ensure_defaults(project, project_map_schema);
    }

    // Only the modal coordinate picker keeps a compact map-view toolbar row;
    // map documents use the application main toolbar (all map tools live there).
    let controls = if matches!(&target, MapMessageTarget::Picker) {
        let toolbar = ui.add(
            content,
            Panel::new()
                .bevel_outer(Bevel::Lowered)
                .align(Align::Top)
                .bounds(0, 0, 0, 28),
        );
        let right_panel = ui.add(
            toolbar,
            Panel::new()
                .bevel_outer(Bevel::None)
                .align(Align::Right)
                .bounds(0, 0, 318, 28),
        );
        let _back_button = ui.add(
            right_panel,
            Button::new("<")
                .image(eostudio::icons::image(eostudio::icons::Icon::Back))
                .enabled(false)
                .hint("Back in map history (Alt+Left)")
                .bounds(4, 3, 22, 22)
                .on_click(map_edit_button(
                    editing_doc_key.as_ref(),
                    map_edit::MapEditMsg::NavigateBack,
                )),
        );
        let _forward_button = ui.add(
            right_panel,
            Button::new(">")
                .image(eostudio::icons::image(eostudio::icons::Icon::Forward))
                .enabled(false)
                .hint("Forward in map history (Alt+Right)")
                .bounds(28, 3, 22, 22)
                .on_click(map_edit_button(
                    editing_doc_key.as_ref(),
                    map_edit::MapEditMsg::NavigateForward,
                )),
        );
        let grid_button = ui.add(
            right_panel,
            Button::new("")
                .image(eostudio::icons::image(eostudio::icons::Icon::Grid))
                .toggle(true)
                .checked(false)
                .hint("Show or hide the iso grid overlay")
                .bounds(54, 3, 24, 22)
                .on_toggle({
                    let target = target.clone();
                    move |visible| target.toggle_grid(visible)
                }),
        );
        let specs_button = ui.add(
            right_panel,
            Button::new("")
                .image(eostudio::icons::image(eostudio::icons::Icon::Specs))
                .toggle(true)
                .checked(false)
                .hint("Show or hide the tile-specs layer")
                .bounds(80, 3, 24, 22)
                .on_toggle({
                    let target = target.clone();
                    move |visible| target.toggle_specs(visible)
                }),
        );
        let animate_button = ui.add(
            right_panel,
            Button::new("")
                .image(eostudio::icons::image(eostudio::icons::Icon::Animate))
                .toggle(true)
                .checked(true)
                .hint("Animate tiles and standing NPCs")
                .bounds(106, 3, 24, 22)
                .on_toggle({
                    let target = target.clone();
                    move |animate| target.toggle_animate(animate)
                }),
        );
        let overlay_button = ui.add(
            right_panel,
            Button::new("")
                .image(eostudio::icons::image(eostudio::icons::Icon::Overlays))
                .toggle(true)
                .checked(true)
                .hint("Editor overlays: show warp and sign markers")
                .bounds(132, 3, 24, 22)
                .on_toggle({
                    let target = target.clone();
                    move |visible| target.toggle_overlays(visible)
                }),
        );
        let zoom_out_button = ui.add(
            right_panel,
            Button::new("")
                .image(eostudio::icons::image(eostudio::icons::Icon::ZoomOut))
                .hint(format!("Zoom out ({})", crate::shortcuts::zoom_out()))
                .bounds(168, 3, 24, 22)
                .on_click({
                    let target = target.clone();
                    target.zoom_out()
                }),
        );
        let zoom_label = ui.add(
            right_panel,
            Label::new("100%")
                .show_accel_char(false)
                .hint("Current zoom level")
                .bounds(194, 7, 32, 14),
        );
        let zoom_in_button = ui.add(
            right_panel,
            Button::new("")
                .image(eostudio::icons::image(eostudio::icons::Icon::ZoomIn))
                .hint(format!("Zoom in ({})", crate::shortcuts::zoom_in()))
                .bounds(228, 3, 24, 22)
                .on_click({
                    let target = target.clone();
                    target.zoom_in()
                }),
        );
        let zoom_reset_button = ui.add(
            right_panel,
            Button::new("")
                .image(eostudio::icons::image(eostudio::icons::Icon::ZoomActual))
                .hint(format!(
                    "Actual size, 100% ({})",
                    crate::shortcuts::zoom_actual()
                ))
                .bounds(254, 3, 24, 22)
                .on_click({
                    let target = target.clone();
                    target.zoom_actual()
                }),
        );
        Some(MapViewControls {
            overlay_button,
            animate_button,
            grid_button,
            specs_button,
            zoom_out_button,
            zoom_in_button,
            zoom_reset_button,
            zoom_label,
        })
    } else {
        None
    };
    let status = ui.add(
        content,
        StatusBar::new()
            .size_grip(false)
            .align(Align::Bottom)
            .bounds(0, 0, 0, 20)
            .panel(StatusPanel::new("Tile").width(96))
            .panel(StatusPanel::new("Layer").width(136))
            .panel(StatusPanel::new("Tool").width(102))
            .panel(StatusPanel::new("").spring())
            .panel(StatusPanel::new("100%").width(64)),
    );

    let walkability_legend = Some(build_walkability_legend(ui, content, view.show_walkability));
    let layer_entries = schema
        .map(|schema| layers::layer_entries(schema, map))
        .unwrap_or_default();
    let layers_ui = if editable {
        editing_doc_key.as_ref().map(|doc_key| {
            layers::build(
                ui,
                content,
                doc_key,
                &layer_entries,
                &edit_state.active_layer,
                view,
            )
        })
    } else {
        None
    };

    let viewport = ui.add(
        content,
        Viewport::new(SceneViewport::new(source.clone()))
            .accessible_name("Map view")
            .accessible_description(
                "Map viewport. Drag with the right or middle mouse button to pan; the wheel zooms.",
            )
            .align(Align::Client)
            .focusable(true)
            .animate(true)
            .on_mouse({
                let target = target.clone();
                move |event| Some(target.mouse(event))
            })
            .on_key({
                let target = target.clone();
                let editing = editing_doc_key.is_some();
                move |event| {
                    let navigation = matches!(
                        event.key,
                        BevelKey::Left
                            | BevelKey::Right
                            | BevelKey::Up
                            | BevelKey::Down
                            | BevelKey::Enter
                            | BevelKey::F(12)
                            | BevelKey::Char(
                                '+' | '='
                                    | '-'
                                    | '0'
                                    | 'b'
                                    | 'B'
                                    | 'e'
                                    | 'E'
                                    | 'g'
                                    | 'G'
                                    | 'i'
                                    | 'I',
                            )
                    );
                    let editing_key = editing
                        && matches!(
                            event.key,
                            BevelKey::Shift
                                | BevelKey::Escape
                                | BevelKey::Delete
                                | BevelKey::Char('s' | 'S' | 'c' | 'C' | 'x' | 'X' | 'v' | 'V')
                        );
                    (navigation || editing_key).then(|| target.key(event.clone()))
                }
            })
            .on_resize({
                let target = target.clone();
                move |size| target.resize(size)
            })
            .on_frame({
                let target = target.clone();
                move |since| target.frame(since)
            }),
    );

    let arena_canvas = editable.then(|| {
        ui.add(
            content,
            Canvas::new()
                .align(Align::Client)
                .bounds(0, 0, 1, 1)
                .mouse_transparent(true)
                .focusable(false)
                .visible(false)
                .accessible_name("Arena places"),
        )
    });
    let warp_picture_canvas = editable.then(|| {
        ui.add(
            content,
            Canvas::new()
                .align(Align::Client)
                .bounds(0, 0, 1, 1)
                .mouse_transparent(true)
                .visible(false)
                .accessible_name("Warp destination picture"),
        )
    });
    let center = initial_center.unwrap_or_else(|| {
        map.zip(schema)
            .map(|(map, schema)| eostudio_render::map::default_view_center(schema, map))
            .unwrap_or((0, 0))
    });
    let viewport_size = (620, 300);
    let zoom = ZOOM_DEFAULT;
    let camera = camera_for_center(viewport_size, center, zoom);
    let highlight_present = highlight.is_some();
    let mut document = MapDocument {
        key: key.clone(),
        viewport,
        status,
        controls,
        camera,
        center,
        zoom,
        viewport_size,
        layers: (0..definitions.len())
            .map(|index| view.layer_visible(index))
            .collect(),
        show_editor_overlays: view.show_editor_overlays,
        show_arena: view.show_arena,
        show_specs: view.show_specs,
        show_iso_grid: view.show_iso_grid,
        show_npcs: view.show_npcs,
        show_items: view.show_items,
        animate: view.animate,
        show_minimap: view.show_minimap,
        show_walkability: view.show_walkability,
        spec_opacity: view.spec_opacity.clamp(OPACITY_MIN, OPACITY_MAX),
        marker_opacity: view.marker_opacity.clamp(OPACITY_MIN, OPACITY_MAX),
        walkability_legend,
        walkability_cache: None,
        warp_group_cache: None,
        picked_warp_tile: None,
        warp_landing_drag: None,
        warp_landing_preview: None,
        hovered_entity_warp: None,
        warp_group_computes: 0,
        warp_picture_canvas,
        arena_canvas,
        warp_picture_rest_timer: None,
        warp_picture_token: 0,
        warp_picture_request: None,
        warp_picture_shown: None,
        warp_picture_cache: VecDeque::new(),
        warp_picture_pending: HashSet::new(),
        warp_picture_last_rect: None,
        fill_preview_cache: None,
        resize_shifts: HashMap::new(),
        gesture: ScrollZoom::new().scroll_zooms(true),
        clock: Clock::default(),
        highlight,
        highlight_token: if highlight_present { 1 } else { 0 },
        highlight_timer: None,
        hover_tile: None,
        selected_tile: highlight,
        activation_entry: None,
        last_pointer: None,
        last_hint: String::new(),
        last_tile_status: String::new(),
        last_layer_status: String::new(),
        last_tool_status: String::new(),
        last_specials_status: String::new(),
        last_zoom_status: String::new(),
        status_content_widths: [0; 4],
        status_full_context: String::new(),
        status_context_compact: false,
        last_cursor: Cursor::Arrow,
        drag: None,
        last_build: None,
        scene_cache: MapSceneCache::new(),
        hover_detail: None,
        scene_visibility: None,
        build_count: 0,
        last_build_ms: 0.0,
        layer_entries,
        edit: edit_state,
        layers_ui,
        editable,
    };
    if highlight_present && let Some(message) = target.highlight_expired(document.highlight_token) {
        document.highlight_timer = Some(ui.set_timer(Duration::from_millis(1200), message));
    }
    if let (Some(map), Some(schema)) = (map, schema) {
        if editable {
            layers::ensure_state(&mut document, schema, view, Some(map));
        }
        prefetch_map_bitmaps(source, map, schema);
        rebuild_scene(ui, &mut document, map, project, source);
        sync_status_panel_widths(ui, &mut document, project);
        update_status(ui, &mut document, project, map);
    }
    layers::sync(ui, &document);
    sync_controls(ui, &document);
    document
}

/// Captures a document's current view toggles.
pub fn view_state(doc: &MapDocument) -> MapViewState {
    let mut grid_layers = Vec::new();
    let mut entity_layers = Vec::new();
    for entry in &doc.layer_entries {
        match &entry.id {
            crate::map_edit::layers::LayerId::Grid(key) => {
                if grid_layers.len() <= entry.index {
                    grid_layers.resize(entry.index + 1, true);
                }
                let visible =
                    if entry.role.as_deref() == Some(eostudio_core::schema::GRID_LAYER_ROLE_SPEC) {
                        doc.show_specs
                    } else {
                        doc.edit.grid_visible.get(key).copied().unwrap_or(true)
                    };
                grid_layers[entry.index] = visible;
            }
            crate::map_edit::layers::LayerId::Entity(key) => {
                if entity_layers.len() <= entry.index {
                    entity_layers.resize(entry.index + 1, true);
                }
                let visible = match entry.role.as_deref() {
                    Some("npc_spawn") => doc.show_npcs,
                    Some("item_spawn") => doc.show_items,
                    _ => doc.edit.entity_visible.get(key).copied().unwrap_or(true),
                };
                entity_layers[entry.index] = visible;
            }
            _ => {}
        }
    }
    MapViewState {
        layers: doc.layers.clone(),
        grid_layers,
        entity_layers,
        show_editor_overlays: doc.show_editor_overlays,
        show_arena: doc.show_arena,
        show_specs: doc.show_specs,
        show_iso_grid: doc.show_iso_grid,
        show_npcs: doc.show_npcs,
        show_items: doc.show_items,
        animate: doc.animate,
        show_minimap: doc.show_minimap,
        show_walkability: doc.show_walkability,
        spec_opacity: doc.spec_opacity,
        marker_opacity: doc.marker_opacity,
    }
}

/// Applies app-wide view toggles to a map document, rebuilding its scene and
/// syncing its toolbar when anything changed.
pub fn apply_view_state(
    ui: &mut Ui<Msg>,
    doc: &mut MapDocument,
    map: &CoreMapDocument,
    project: &Project,
    source: &AppBitmapSource,
    view: &MapViewState,
) {
    if &view_state(doc) == view {
        return;
    }
    doc.layers = view.layers.clone();
    doc.show_editor_overlays = view.show_editor_overlays;
    doc.show_arena = view.show_arena;
    doc.show_specs = view.show_specs;
    doc.show_iso_grid = view.show_iso_grid;
    doc.show_npcs = view.show_npcs;
    doc.show_items = view.show_items;
    doc.animate = view.animate;
    doc.show_minimap = view.show_minimap;
    doc.spec_opacity = view.spec_opacity.clamp(OPACITY_MIN, OPACITY_MAX);
    doc.marker_opacity = view.marker_opacity.clamp(OPACITY_MIN, OPACITY_MAX);
    if doc.show_walkability != view.show_walkability {
        doc.show_walkability = view.show_walkability;
        doc.walkability_cache = None;
    }
    if let Some(schema) = project.map_schema() {
        if let Some(map_schema) = &schema.map {
            for (index, def) in map_schema.grid_layers.iter().enumerate() {
                if def.role.as_deref() != Some(eostudio_core::schema::GRID_LAYER_ROLE_SPEC) {
                    doc.edit
                        .grid_visible
                        .insert(def.key.clone(), view.grid_layer_visible(index));
                }
            }
            for (index, def) in map_schema.entity_layers.iter().enumerate() {
                if !matches!(def.role.as_deref(), Some("npc_spawn" | "item_spawn")) {
                    doc.edit
                        .entity_visible
                        .insert(def.key.clone(), view.entity_layer_visible(index));
                }
            }
        }
        layers::sync_from_flags(doc, schema);
    }
    sync_controls(ui, doc);
    rebuild_scene(ui, doc, map, project, source);
}

/// Shifts the view and every remembered tile after a map resize that moved
/// content by `shift`. Tiles that no longer fit are cleared.
pub fn shift_remembered_tiles(doc: &mut MapDocument, shift: (i32, i32), width: i32, height: i32) {
    let inside = |(x, y): (i32, i32)| x >= 0 && y >= 0 && x <= width && y <= height;
    let from = tile_to_view((0, 0), (0, 0));
    let to = tile_to_view((0, 0), shift);
    doc.camera.0 += f64::from(to.0 - from.0);
    doc.camera.1 += f64::from(to.1 - from.1);
    doc.sync_center();
    let moved = |tile: Option<(i32, i32)>| {
        tile.map(|(x, y)| (x + shift.0, y + shift.1))
            .filter(|tile| inside(*tile))
    };
    doc.hover_tile = moved(doc.hover_tile);
    doc.selected_tile = moved(doc.selected_tile);
    doc.highlight = moved(doc.highlight);
    doc.last_pointer = None;
    doc.hover_detail = None;
    doc.activation_entry = None;
    doc.drag = None;
    doc.edit.last_painted_tile = moved(doc.edit.last_painted_tile);
    doc.edit.last_click_paint = None;
    doc.edit.selection_drag = None;
    if let Some(selection) = doc.edit.selection {
        let shifted = map_edit::select::Selection {
            x0: selection.x0 + shift.0,
            y0: selection.y0 + shift.1,
            x1: selection.x1 + shift.0,
            y1: selection.y1 + shift.1,
        };
        doc.edit.selection = (shifted.clamp_to(width, height) == Some(shifted)).then_some(shifted);
    }
    let mut clear_paste = false;
    if let Some(preview) = doc.edit.paste_preview.as_mut()
        && let Some(tile) = preview.tile
    {
        let next = (tile.0 + shift.0, tile.1 + shift.1);
        if inside(next) {
            preview.tile = Some(next);
        } else {
            clear_paste = true;
        }
    }
    if clear_paste {
        doc.edit.paste_preview = None;
        doc.edit.paste_clipboard = None;
    }
    if let Some(stroke) = doc.edit.active_stroke.as_mut() {
        stroke.last_tile = moved(stroke.last_tile);
    }
}

/// Sets or clears the brief destination-tile highlight, managing its one-shot timer.
/// Cancels the document's one-shot highlight timer (on document close).
pub fn cancel_timers(ui: &mut Ui<Msg>, doc: &mut MapDocument) {
    if let Some(timer) = doc.highlight_timer.take() {
        ui.kill_timer(timer);
    }
}

pub fn set_highlight(ui: &mut Ui<Msg>, doc: &mut MapDocument, tile: Option<(i32, i32)>) {
    if let Some(timer) = doc.highlight_timer.take() {
        ui.kill_timer(timer);
    }
    doc.highlight = tile;
    if tile.is_some() {
        doc.highlight_token = doc.highlight_token.wrapping_add(1);
        let token = doc.highlight_token;
        let doc_key = DocKey::Map(doc.key.clone());
        doc.highlight_timer = Some(ui.set_timer(
            Duration::from_millis(1200),
            Msg::Map(MapMsg::HighlightExpired {
                doc: doc_key,
                token,
            }),
        ));
    }
}

pub fn expire_highlight(
    ui: &mut Ui<Msg>,
    doc: &mut MapDocument,
    map: &CoreMapDocument,
    project: &Project,
    source: &AppBitmapSource,
    token: u64,
) {
    if token != doc.highlight_token {
        return;
    }
    doc.highlight_timer = None;
    doc.highlight = None;
    rebuild_scene(ui, doc, map, project, source);
}

/// Rebuilds the map scene and hover after a map edit command changed the
/// project map document.
pub fn refresh_after_edit(
    ui: &mut Ui<Msg>,
    doc: &mut MapDocument,
    map: &CoreMapDocument,
    project: &Project,
    source: &AppBitmapSource,
) {
    hide_warp_picture(ui, doc);
    doc.invalidate_map_data();
    rebuild_scene(ui, doc, map, project, source);
    sync_controls(ui, doc);
    update_hover(ui, doc, map, project, source);
}

/// Rebuilds the scene after a selection or paste preview overlay change.
pub(crate) fn refresh_overlay(
    ui: &mut Ui<Msg>,
    doc: &mut MapDocument,
    map: &CoreMapDocument,
    project: &Project,
    source: &AppBitmapSource,
) {
    hide_warp_picture(ui, doc);
    doc.last_build = None;
    rebuild_scene(ui, doc, map, project, source);
    update_status(ui, doc, project, map);
}

/// Centres the view on `tile` without changing zoom or edit state (minimap
/// navigation).
pub fn center_view(
    ui: &mut Ui<Msg>,
    doc: &mut MapDocument,
    map: &CoreMapDocument,
    project: &Project,
    source: &AppBitmapSource,
    tile: (i32, i32),
) {
    hide_warp_picture(ui, doc);
    doc.camera = camera_for_center(doc.viewport_size, tile, doc.zoom);
    doc.center = tile;
    doc.last_build = None;
    rebuild_scene(ui, doc, map, project, source);
    update_hover(ui, doc, map, project, source);
}

/// Refreshes the map editor after an editing-state or palette change.
pub fn refresh_edit_state(
    ui: &mut Ui<Msg>,
    doc: &mut MapDocument,
    map: &CoreMapDocument,
    project: &Project,
    source: &AppBitmapSource,
    _thumbs: Option<&ThumbService>,
    _force_palette: bool,
) {
    hide_warp_picture(ui, doc);
    doc.invalidate_map_data();
    doc.last_build = None;
    sync_controls(ui, doc);
    rebuild_scene(ui, doc, map, project, source);
    update_hover(ui, doc, map, project, source);
}

pub fn handle_resize(
    ui: &mut Ui<Msg>,
    doc: &mut MapDocument,
    map: &CoreMapDocument,
    project: &Project,
    source: &AppBitmapSource,
    size: Size,
) {
    if size.width <= 0 || size.height <= 0 {
        return;
    }
    let new_size = (size.width, size.height);
    if doc.viewport_size == new_size {
        return;
    }
    hide_warp_picture(ui, doc);
    // Keep the same world point at the viewport centre across a resize.
    let old_zoom = f64::from(doc.zoom.max(1));
    let world_x = doc.camera.0 + f64::from(doc.viewport_size.0) * 100.0 / (2.0 * old_zoom);
    let world_y = doc.camera.1 + f64::from(doc.viewport_size.1) * 100.0 / (2.0 * old_zoom);
    doc.viewport_size = new_size;
    doc.camera = (
        world_x - f64::from(new_size.0) * 100.0 / (2.0 * old_zoom),
        world_y - f64::from(new_size.1) * 100.0 / (2.0 * old_zoom),
    );
    doc.sync_center();
    rebuild_scene(ui, doc, map, project, source);
    update_hover(ui, doc, map, project, source);
}

pub fn handle_frame(
    ui: &mut Ui<Msg>,
    doc: &mut MapDocument,
    map: &CoreMapDocument,
    project: &Project,
    source: &AppBitmapSource,
    since: Duration,
) {
    if !doc.animate {
        return;
    }
    doc.clock.advance_elapsed(since);
    rebuild_scene(ui, doc, map, project, source);
}

pub fn set_layer_visible(
    ui: &mut Ui<Msg>,
    doc: &mut MapDocument,
    map: &CoreMapDocument,
    project: &Project,
    source: &AppBitmapSource,
    layer: LayerToggle,
    visible: bool,
) {
    hide_warp_picture(ui, doc);
    match layer {
        LayerToggle::Entity(role) if role == "npc_spawn" => doc.show_npcs = visible,
        LayerToggle::Entity(role) if role == "item_spawn" => doc.show_items = visible,
        LayerToggle::Graphic(key) => {
            if let Some(schema) = project.map_schema()
                && let Some(index) = schema
                    .map
                    .as_ref()
                    .and_then(|map| map.graphic_layers.iter().position(|def| def.key == key))
            {
                if doc.layers.len() <= index {
                    doc.layers.resize(index + 1, true);
                }
                doc.layers[index] = visible;
            }
            let _ = (map, source);
        }
        LayerToggle::Entity(_) => {}
    }
    if let Some(schema) = project.map_schema() {
        layers::sync_from_flags(doc, schema);
    }
    sync_controls(ui, doc);
    rebuild_scene(ui, doc, map, project, source);
}

pub fn set_editor_overlays(
    ui: &mut Ui<Msg>,
    doc: &mut MapDocument,
    map: &CoreMapDocument,
    project: &Project,
    source: &AppBitmapSource,
    visible: bool,
) {
    hide_warp_picture(ui, doc);
    doc.show_editor_overlays = visible;
    sync_controls(ui, doc);
    rebuild_scene(ui, doc, map, project, source);
}

/// Shows or hides the arena waiting/arena tile overlay for this map.
pub fn set_show_arena(
    ui: &mut Ui<Msg>,
    doc: &mut MapDocument,
    map: &CoreMapDocument,
    project: &Project,
    source: &AppBitmapSource,
    visible: bool,
) {
    hide_warp_picture(ui, doc);
    doc.show_arena = visible;
    rebuild_scene(ui, doc, map, project, source);
}

pub fn set_iso_grid(
    ui: &mut Ui<Msg>,
    doc: &mut MapDocument,
    map: &CoreMapDocument,
    project: &Project,
    source: &AppBitmapSource,
    visible: bool,
) {
    if doc.show_iso_grid != visible {
        doc.show_iso_grid = visible;
        sync_controls(ui, doc);
        rebuild_scene(ui, doc, map, project, source);
    }
}

pub fn set_specs(
    ui: &mut Ui<Msg>,
    doc: &mut MapDocument,
    map: &CoreMapDocument,
    project: &Project,
    source: &AppBitmapSource,
    visible: bool,
) {
    if doc.show_specs != visible {
        doc.show_specs = visible;
        if let Some(schema) = project.map_schema() {
            layers::sync_from_flags(doc, schema);
        }
        sync_controls(ui, doc);
        rebuild_scene(ui, doc, map, project, source);
    }
}

pub fn set_walkability(
    ui: &mut Ui<Msg>,
    doc: &mut MapDocument,
    map: &CoreMapDocument,
    project: &Project,
    source: &AppBitmapSource,
    visible: bool,
) {
    doc.show_walkability = visible;
    doc.walkability_cache = None;
    sync_controls(ui, doc);
    rebuild_scene(ui, doc, map, project, source);
}

pub fn set_animate(
    ui: &mut Ui<Msg>,
    doc: &mut MapDocument,
    map: &CoreMapDocument,
    project: &Project,
    source: &AppBitmapSource,
    animate: bool,
) {
    doc.animate = animate;
    sync_controls(ui, doc);
    rebuild_scene(ui, doc, map, project, source);
}

fn zoom_to_at(
    ui: &mut Ui<Msg>,
    doc: &mut MapDocument,
    map: &CoreMapDocument,
    project: &Project,
    source: &AppBitmapSource,
    new_zoom: u16,
    anchor: Option<(f64, f64)>,
) {
    let new_zoom = normalize_zoom(new_zoom);
    if doc.zoom == new_zoom {
        sync_controls(ui, doc);
        return;
    }
    hide_warp_picture(ui, doc);
    let anchor = anchor.unwrap_or((
        f64::from(doc.viewport_size.0.max(1)) / 2.0,
        f64::from(doc.viewport_size.1.max(1)) / 2.0,
    ));
    doc.camera = zoom_camera_around(doc.camera, doc.zoom, new_zoom, anchor);
    doc.zoom = new_zoom;
    doc.sync_center();
    sync_controls(ui, doc);
    rebuild_scene(ui, doc, map, project, source);
    update_hover(ui, doc, map, project, source);
}

pub fn set_zoom(
    ui: &mut Ui<Msg>,
    doc: &mut MapDocument,
    map: &CoreMapDocument,
    project: &Project,
    source: &AppBitmapSource,
    zoom: u16,
) {
    zoom_to_at(ui, doc, map, project, source, zoom, None);
}

pub fn zoom_in(
    ui: &mut Ui<Msg>,
    doc: &mut MapDocument,
    map: &CoreMapDocument,
    project: &Project,
    source: &AppBitmapSource,
) {
    let target = next_zoom_in(doc.zoom);
    zoom_to_at(ui, doc, map, project, source, target, None);
}

pub fn zoom_out(
    ui: &mut Ui<Msg>,
    doc: &mut MapDocument,
    map: &CoreMapDocument,
    project: &Project,
    source: &AppBitmapSource,
) {
    let target = next_zoom_out(doc.zoom);
    zoom_to_at(ui, doc, map, project, source, target, None);
}

pub fn zoom_actual(
    ui: &mut Ui<Msg>,
    doc: &mut MapDocument,
    map: &CoreMapDocument,
    project: &Project,
    source: &AppBitmapSource,
) {
    zoom_to_at(ui, doc, map, project, source, ZOOM_DEFAULT, None);
}

#[allow(dead_code)]
fn scroll_by_screen(
    ui: &mut Ui<Msg>,
    doc: &mut MapDocument,
    map: &CoreMapDocument,
    project: &Project,
    source: &AppBitmapSource,
    dx: i32,
    dy: i32,
) {
    if dx == 0 && dy == 0 {
        return;
    }
    hide_warp_picture(ui, doc);
    let camera = scroll_camera(doc.camera, doc.zoom, dx, dy);
    if camera != doc.camera {
        doc.camera = camera;
        doc.sync_center();
        update_hover_inner(ui, doc, map, project, source, true);
    }
}

/// Handles one mouse event; returns a tile to activate on a double click.
pub fn handle_mouse(
    ui: &mut Ui<Msg>,
    doc: &mut MapDocument,
    map: &CoreMapDocument,
    project: &Project,
    source: &AppBitmapSource,
    event: MouseEvent,
) -> Option<(i32, i32)> {
    let point = (event.position.x, event.position.y);
    let previous_shift = doc.edit.shift_held;
    doc.edit.shift_held = event.modifiers.shift;
    let shift_changed = previous_shift != doc.edit.shift_held;
    let buttons_held = event.buttons.left || event.buttons.right || event.buttons.middle;
    let suppressed = matches!(
        event.kind,
        MouseKind::Down(_)
            | MouseKind::Wheel(_)
            | MouseKind::HorizontalWheel(_)
            | MouseKind::WheelPixels { .. }
            | MouseKind::Zoom { .. }
    ) || (matches!(event.kind, MouseKind::Move) && buttons_held);
    if suppressed {
        hide_warp_picture(ui, doc);
    }
    match event.kind {
        MouseKind::Down(MouseButton::Left) if event.clicks >= 2 => {
            let hit = doc.marker_hit_at(map, project, source, point);
            let tile = hit
                .map(|hit| hit.tile)
                .unwrap_or_else(|| doc.stack_hit_tile(map, project, source, point));
            if !activation_entries(project, map, tile).is_empty() {
                doc.drag = None;
                doc.last_pointer = Some(point);
                update_hover(ui, doc, map, project, source);
                doc.activation_entry =
                    hit.and_then(|hit| activation_entry_for_marker_hit(project, map, hit));
                return Some(tile);
            }
            // No entity at the tile: a double click behaves as two normal clicks.
            doc.drag = None;
            doc.last_pointer = Some(point);
            doc.activation_entry = None;
            doc.selected_tile = Some(tile);
            update_hover(ui, doc, map, project, source);
        }
        MouseKind::Down(MouseButton::Left) => {
            doc.drag = None;
            doc.last_pointer = Some(point);
            doc.activation_entry = None;
            doc.selected_tile = Some(doc.stack_hit_tile(map, project, source, point));
            update_hover(ui, doc, map, project, source);
        }
        MouseKind::Down(MouseButton::Middle) | MouseKind::Down(MouseButton::Right) => {
            doc.drag = Some(DragState {
                start_pos: point,
                start_camera: doc.camera,
                zoom_percent: doc.zoom,
            });
            doc.last_pointer = Some(point);
            update_hover(ui, doc, map, project, source);
        }
        MouseKind::Up(_) => {
            doc.drag = None;
            sync_cursor(ui, doc, project);
        }
        MouseKind::Move => {
            doc.last_pointer = Some(point);
            let mut camera_changed = false;
            if let Some(drag) = doc.drag
                && (event.buttons.middle || event.buttons.right)
            {
                let dx = point.0.saturating_sub(drag.start_pos.0);
                let dy = point.1.saturating_sub(drag.start_pos.1);
                let camera = pan_camera_for_drag(drag.start_camera, drag.zoom_percent, dx, dy);
                if camera != doc.camera {
                    doc.camera = camera;
                    doc.sync_center();
                    camera_changed = true;
                }
            }
            update_hover_inner(
                ui,
                doc,
                map,
                project,
                source,
                camera_changed || shift_changed,
            );
        }
        MouseKind::Enter => {
            doc.last_pointer = Some(point);
            update_hover(ui, doc, map, project, source);
        }
        MouseKind::Leave => {
            if doc.drag.is_none() {
                doc.last_pointer = None;
                update_hover(ui, doc, map, project, source);
            }
        }
        MouseKind::Wheel(delta) if delta != 0 => {
            // bevel reports three wheel lines for one physical notch.
            let steps = (delta.abs() / 3).max(1);
            let direction = if delta > 0 { 1 } else { -1 };
            for _ in 0..steps {
                zoom_step_at(ui, doc, map, project, source, direction, point);
            }
        }
        MouseKind::HorizontalWheel(delta) if delta != 0 => {
            let steps = (delta.abs() / 3).max(1);
            let direction = if delta > 0 { 1 } else { -1 };
            for _ in 0..steps {
                zoom_step_at(ui, doc, map, project, source, direction, point);
            }
        }
        MouseKind::WheelPixels { .. } | MouseKind::Zoom { .. } => {
            let action = doc.gesture.handle(event.kind, event.modifiers);
            match action {
                ScrollZoomAction::Zoom { steps } => {
                    let direction = steps.signum();
                    for _ in 0..steps.abs() {
                        zoom_step_at(ui, doc, map, project, source, direction, point);
                    }
                }
                ScrollZoomAction::Pan { x, y } => {
                    // Unused with `scroll_zooms(true)` but kept for a view configured to pan.
                    let camera =
                        scroll_camera(doc.camera, doc.zoom, x.round() as i32, -(y.round() as i32));
                    if camera != doc.camera {
                        doc.camera = camera;
                        doc.sync_center();
                        doc.last_pointer = Some(point);
                        update_hover_inner(ui, doc, map, project, source, true);
                    }
                }
                ScrollZoomAction::None => {}
            }
        }
        _ => {}
    }
    if !suppressed
        && matches!(
            event.kind,
            MouseKind::Move | MouseKind::Enter | MouseKind::Up(_) | MouseKind::Leave
        )
    {
        schedule_warp_picture(ui, doc, map, project);
    }
    None
}

fn zoom_step_at(
    ui: &mut Ui<Msg>,
    doc: &mut MapDocument,
    map: &CoreMapDocument,
    project: &Project,
    source: &AppBitmapSource,
    direction: i32,
    point: (i32, i32),
) {
    if direction == 0 {
        return;
    }
    let target = if direction > 0 {
        next_zoom_in(doc.zoom)
    } else {
        next_zoom_out(doc.zoom)
    };
    zoom_to_at(
        ui,
        doc,
        map,
        project,
        source,
        target,
        Some((f64::from(point.0), f64::from(point.1))),
    );
}

/// Handles a viewport key event; returns a tile to activate on Enter/F12.
pub fn handle_key(
    ui: &mut Ui<Msg>,
    doc: &mut MapDocument,
    map: &CoreMapDocument,
    project: &Project,
    source: &AppBitmapSource,
    event: &KeyEvent,
) -> Option<(i32, i32)> {
    if event.key == BevelKey::Shift {
        let held = event.pressed;
        if doc.edit.shift_held != held {
            doc.edit.shift_held = held;
            update_hover_inner(ui, doc, map, project, source, true);
        }
        return None;
    }
    if !event.pressed {
        return None;
    }
    let command_only = event.modifiers.command() && !event.modifiers.alt;
    if command_only {
        match event.key {
            BevelKey::Char('=' | '+') => zoom_in(ui, doc, map, project, source),
            BevelKey::Char('-') => zoom_out(ui, doc, map, project, source),
            BevelKey::Char('0') => zoom_actual(ui, doc, map, project, source),
            _ => {}
        }
        return None;
    }
    let plain = !event.modifiers.ctrl && !event.modifiers.alt && !event.modifiers.logo;
    if !plain {
        return None;
    }
    match event.key {
        BevelKey::Enter | BevelKey::F(12) => {
            return doc.hover_tile.or(doc.selected_tile);
        }
        BevelKey::Char('+') | BevelKey::Char('=') => zoom_in(ui, doc, map, project, source),
        BevelKey::Char('-') => zoom_out(ui, doc, map, project, source),
        BevelKey::Char(ch) => {
            if let Some(tool) = tools::Tool::from_shortcut(ch) {
                hide_warp_picture(ui, doc);
                doc.edit.tool = tool;
                doc.last_build = None;
                sync_controls(ui, doc);
                rebuild_scene(ui, doc, map, project, source);
                update_status(ui, doc, project, map);
            }
        }
        // Arrow keys deliberately do nothing (M7 D29).
        _ => {}
    }
    None
}

/// Whether `tile`'s isometric diamond intersects the visible viewport at the
/// document's current pan and zoom.
pub fn tile_in_view(doc: &MapDocument, tile: (i32, i32)) -> bool {
    let (sx, sy) = doc.tile_screen_point(tile);
    let zoom = f64::from(doc.zoom.max(1)) / 100.0;
    let half_w = (32.0 * zoom).ceil().max(1.0) as i32;
    let half_h = (16.0 * zoom).ceil().max(1.0) as i32;
    let width = doc.viewport_size.0.max(1);
    let height = doc.viewport_size.1.max(1);
    sx + half_w > 0 && sx - half_w < width && sy + half_h > 0 && sy - half_h < height
}

/// Number of tiles kept between a revealed tile and the view border before a
/// click leaves the camera alone.
pub const COMFORTABLE_TILE_MARGIN: i32 = 3;

/// Whether `tile` sits comfortably inside the view: every tile within
/// [`COMFORTABLE_TILE_MARGIN`] tiles of it is visible.
pub fn tile_comfortably_in_view(doc: &MapDocument, tile: (i32, i32)) -> bool {
    for dy in -COMFORTABLE_TILE_MARGIN..=COMFORTABLE_TILE_MARGIN {
        for dx in -COMFORTABLE_TILE_MARGIN..=COMFORTABLE_TILE_MARGIN {
            if !tile_in_view(doc, (tile.0 + dx, tile.1 + dy)) {
                return false;
            }
        }
    }
    true
}

/// Selects `tile` and pans the view to centre it only when it is not
/// comfortably inside the view (at least three tiles from every border),
/// keeping the current zoom. Selecting a comfortably visible tile leaves the
/// camera untouched and highlights the tile in place.
pub fn reveal_tile(
    ui: &mut Ui<Msg>,
    doc: &mut MapDocument,
    map: &CoreMapDocument,
    project: &Project,
    source: &AppBitmapSource,
    tile: (i32, i32),
) {
    if tile_comfortably_in_view(doc, tile) {
        doc.selected_tile = Some(tile);
        doc.last_pointer = None;
        doc.hover_tile = None;
        set_highlight(ui, doc, Some(tile));
        rebuild_scene(ui, doc, map, project, source);
        update_hover(ui, doc, map, project, source);
    } else {
        center_on(ui, doc, map, project, source, Some(tile));
    }
}

/// Centers the view on `tile` and optionally highlights it briefly.
pub fn center_on(
    ui: &mut Ui<Msg>,
    doc: &mut MapDocument,
    map: &CoreMapDocument,
    project: &Project,
    source: &AppBitmapSource,
    tile: Option<(i32, i32)>,
) {
    hide_warp_picture(ui, doc);
    if let Some(tile) = tile {
        doc.camera = camera_for_center(doc.viewport_size, tile, doc.zoom);
        doc.center = tile;
        doc.selected_tile = Some(tile);
        doc.last_pointer = None;
        doc.hover_tile = None;
        set_highlight(ui, doc, Some(tile));
    }
    rebuild_scene(ui, doc, map, project, source);
    update_hover(ui, doc, map, project, source);
}

/// Centers the modal picker view on `tile` and sets its persistent
/// highlight (no one-shot expiry timer).
pub(crate) fn picker_center_on(
    ui: &mut Ui<Msg>,
    doc: &mut MapDocument,
    map: &CoreMapDocument,
    project: &Project,
    source: &AppBitmapSource,
    tile: Option<(i32, i32)>,
    highlight: Option<(i32, i32)>,
) {
    if let Some(tile) = tile {
        doc.camera = camera_for_center(doc.viewport_size, tile, doc.zoom);
        doc.center = tile;
        doc.selected_tile = Some(tile);
        doc.last_pointer = None;
        doc.hover_tile = None;
    }
    doc.highlight = highlight;
    rebuild_scene(ui, doc, map, project, source);
    update_hover(ui, doc, map, project, source);
}

/// Rebuilds the scene, status and hover after a map data edit.
pub fn refresh(
    ui: &mut Ui<Msg>,
    doc: &mut MapDocument,
    map: &CoreMapDocument,
    project: &Project,
    source: &AppBitmapSource,
) {
    doc.invalidate_map_data();
    rebuild_scene(ui, doc, map, project, source);
    update_status(ui, doc, project, map);
    update_hover(ui, doc, map, project, source);
}

/// Refreshes the status bar and hover hint after programmatic changes.
pub fn refresh_hover(
    ui: &mut Ui<Msg>,
    doc: &mut MapDocument,
    map: &CoreMapDocument,
    project: &Project,
    source: &AppBitmapSource,
) {
    update_hover(ui, doc, map, project, source);
}

/// Builds the one reusable tile-activation chooser (`PickList`) added to the
/// main form; double-clicking a tile with several spawns/items fills it.
pub fn activation_picker() -> PickList<Msg> {
    PickList::new()
        .accessible_name("Choose what to open")
        .placeholder("Filter\u{2026}")
        .visible_rows(8)
        .width(320)
        .on_pick(|row| Msg::Map(MapMsg::PickActivation(row)))
        .on_cancel(Msg::Map(MapMsg::PickCancel))
}

/// Fills and opens the chooser for `entries` anchored below `viewport`.
pub fn open_activation_picker(
    ui: &mut Ui<Msg>,
    pick: Handle<PickList<Msg>>,
    viewport: Handle<Viewport<Msg, SceneViewport>>,
    entries: &[ActivationEntry],
) {
    let rows: Vec<PickRow> = entries
        .iter()
        .map(|entry| PickRow::new(entry.label.clone()).detail(entry.detail.clone()))
        .collect();
    ui[pick].set_rows(rows);
    ui.open_pick_list_below(pick, viewport);
}
