//! Read-only map document: a bevel `Viewport` hosting `SceneViewport` and the
//! R2 map scene builder (M4 A9).
//!
//! The document owns a view centre tile, 1x/2x zoom, layer group toggles, the
//! editor overlay marker toggle, animation clock and the tile under the
//! cursor. Following a warp reuses (or opens) the destination document and
//! centres it on the destination tile with a brief highlight.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use bevel::{
    Align, Bevel, Button, Color, DockHost, DockPanel, Handle, Key as BevelKey, KeyEvent, Label,
    MouseButton, MouseEvent, MouseKind, Panel, PickList, PickRow, Size, StatusBar, StatusPanel,
    TimerId, Ui, Viewport,
};
use eostudio_core::gfx_ids::GOLD_ITEM_ID;
use eostudio_core::keys::Key;
use eostudio_core::map::{MapItem, MapSign, MapSpawn, MapWarpRowTile, ProjectMap};
use eostudio_core::project::Project;
use eostudio_core::record::{RefValue, Value};
use eostudio_core::schema::Role;
use eostudio_render::effects::ground_item_sprites;
use eostudio_render::gpu::SceneViewport;
use eostudio_render::map::{
    EDITOR_MARKER_GFX, LAYER_DOWN_WALL, LAYER_GROUND, LAYER_OBJECTS, LAYER_OVERLAY, LAYER_OVERLAY2,
    LAYER_RIGHT_WALL, LAYER_ROOF, LAYER_SHADOW, LAYER_TOP, MapHooks, MapRenderOptions,
    STACK_BADGE_THRESHOLD, spec_name, spec_style, stack_badge_ref, stack_offset, tile_to_view,
    view_to_tile,
};
use eostudio_render::{
    BitmapRef, BitmapSource, Camera, Clock, Direction, IRect, NpcAction, Scene, Sprite, map_scene,
    npc_frame_for, npc_sprites,
};

use crate::bitmap_source::{AppBitmapSource, HIGHLIGHT_MARKER};
use crate::documents::DocKey;
use crate::msg::{CoordPickerMsg, MapMsg, Msg};

/// Zoom levels offered by the map view (percent).
pub const ZOOM_LEVELS: [u16; 6] = [25, 50, 100, 200, 300, 400];
/// Default zoom level in percent.
pub const ZOOM_DEFAULT: u16 = 100;
/// Arrow-key scroll step in screen pixels; Shift multiplies it.
pub const ARROW_PAN_PX: i32 = 16;
/// Shift+arrow multiplier.
pub const FAST_PAN_MULTIPLIER: i32 = 4;
/// Wheel scroll step in screen pixels per wheel line (bevel reports three
/// lines for one physical notch, so one notch scrolls 48 px).
pub const WHEEL_PAN_PX: i32 = 16;

/// App-wide map view toggles. These are shared by every open map document
/// (opening or navigating to a map keeps the current toggles) and persisted
/// in the user settings file; pan position and zoom remain per document.
///
/// `layers` is in the renderer's `LAYER_*` order. `show_npcs` and `show_items`
/// are separate layer-group toggles (`LayerGroup::Npcs` / `Items`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MapViewState {
    pub layers: [bool; 9],
    pub show_editor_overlays: bool,
    pub show_specs: bool,
    pub show_iso_grid: bool,
    pub show_npcs: bool,
    pub show_items: bool,
    pub animate: bool,
}

impl Default for MapViewState {
    fn default() -> Self {
        Self {
            layers: [true; 9],
            show_editor_overlays: true,
            show_specs: false,
            show_iso_grid: false,
            show_npcs: true,
            show_items: true,
            animate: true,
        }
    }
}

/// The layer groups offered as toolbar toggles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LayerGroup {
    Ground,
    Objects,
    Walls,
    RoofsTops,
    Shadows,
    Overlays,
    Npcs,
    Items,
}

impl LayerGroup {
    pub const ALL: [Self; 8] = [
        Self::Ground,
        Self::Objects,
        Self::Walls,
        Self::RoofsTops,
        Self::Shadows,
        Self::Overlays,
        Self::Npcs,
        Self::Items,
    ];

    pub const fn caption(self) -> &'static str {
        match self {
            Self::Ground => "Ground",
            Self::Objects => "Objects",
            Self::Walls => "Walls",
            Self::RoofsTops => "Roofs/tops",
            Self::Shadows => "Shadows",
            Self::Overlays => "Overlays",
            Self::Npcs => "NPC spawns",
            Self::Items => "Items",
        }
    }

    pub const fn width(self) -> i32 {
        match self {
            Self::Ground => 54,
            Self::Objects => 60,
            Self::Walls => 46,
            Self::RoofsTops => 78,
            Self::Shadows => 60,
            Self::Overlays => 64,
            Self::Npcs => 84,
            Self::Items => 48,
        }
    }

    pub fn layers(self) -> &'static [usize] {
        match self {
            Self::Ground => &[LAYER_GROUND],
            Self::Objects => &[LAYER_OBJECTS],
            Self::Walls => &[LAYER_DOWN_WALL, LAYER_RIGHT_WALL],
            Self::RoofsTops => &[LAYER_ROOF, LAYER_TOP],
            Self::Shadows => &[LAYER_SHADOW],
            Self::Overlays => &[LAYER_OVERLAY, LAYER_OVERLAY2],
            Self::Npcs | Self::Items => &[],
        }
    }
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
    layers: [bool; 9],
    show_editor_overlays: bool,
    show_specs: bool,
    show_iso_grid: bool,
    animate: bool,
    show_npcs: bool,
    show_items: bool,
    tile_frame: u8,
    animate_passes: u64,
    highlight: Option<(i32, i32)>,
    hover_tile: Option<(i32, i32)>,
}

/// Widgets and state for one open map document.
#[derive(Debug)]
pub struct MapDocument {
    pub key: Key,
    pub viewport: Handle<Viewport<Msg, SceneViewport>>,
    pub status: Handle<StatusBar>,
    pub layer_buttons: [Handle<Button<Msg>>; 8],
    pub overlay_button: Handle<Button<Msg>>,
    pub animate_button: Handle<Button<Msg>>,
    pub grid_button: Handle<Button<Msg>>,
    pub specs_button: Handle<Button<Msg>>,
    pub zoom_out_button: Handle<Button<Msg>>,
    pub zoom_in_button: Handle<Button<Msg>>,
    pub zoom_reset_button: Handle<Button<Msg>>,
    pub zoom_label: Handle<Label>,
    pub legend_panel: Handle<Panel>,
    pub legend_items: Vec<(i32, Handle<Label>, usize)>,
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
    /// Per-layer visibility in the renderer's `LAYER_*` order.
    pub layers: [bool; 9],
    pub show_editor_overlays: bool,
    pub show_specs: bool,
    pub show_iso_grid: bool,
    pub show_npcs: bool,
    pub show_items: bool,
    pub animate: bool,
    pub clock: Clock,
    /// Tile highlighted after following a warp.
    pub highlight: Option<(i32, i32)>,
    highlight_token: u64,
    highlight_timer: Option<TimerId>,
    hover_tile: Option<(i32, i32)>,
    selected_tile: Option<(i32, i32)>,
    last_pointer: Option<(i32, i32)>,
    last_hint: String,
    last_tile_status: String,
    last_specials_status: String,
    drag: Option<DragState>,
    last_build: Option<SceneKey>,
    /// Number of actual scene rebuilds (tests and timing).
    pub build_count: u64,
    /// Duration of the last scene build in milliseconds.
    pub last_build_ms: f64,
}

pub const PANEL_TILE: usize = 0;
pub const PANEL_SPECIALS: usize = 1;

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
    #[cfg(test)]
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

    /// Tile under a viewport-relative screen point.
    #[allow(dead_code)]
    pub fn tile_at_point(&self, point: (i32, i32)) -> (i32, i32) {
        let zoom = f64::from(self.zoom.max(1));
        let view_x = self.camera.0 + f64::from(point.0) * 100.0 / zoom;
        let view_y = self.camera.1 + f64::from(point.1) * 100.0 / zoom;
        view_to_tile((0, 0), (view_x.floor() as i32, view_y.floor() as i32))
    }

    /// Tile under a viewport-relative screen point, preferring the leaf of a
    /// stacked spawn/item when the pointer is on it. Leaf hit-testing returns
    /// the shared centre tile so tooltips and the stack chooser target that
    /// tile.
    fn stack_hit_tile(
        &self,
        map: &ProjectMap,
        project: &Project,
        source: &AppBitmapSource,
        point: (i32, i32),
    ) -> (i32, i32) {
        let zoom = f64::from(self.zoom.max(1));
        let view_x = self.camera.0 + f64::from(point.0) * 100.0 / zoom;
        let view_y = self.camera.1 + f64::from(point.1) * 100.0 / zoom;
        if let Some(tile) = leaf_stack_tile_at(self, map, project, source, (view_x, view_y)) {
            return tile;
        }
        view_to_tile((0, 0), (view_x.floor() as i32, view_y.floor() as i32))
    }

    fn sync_center(&mut self) {
        self.center = center_tile_for_camera(self.camera, self.viewport_size, self.zoom);
    }

    fn scene_key(&self) -> SceneKey {
        let (tile_frame, animate_passes) = if self.animate {
            (self.clock.map_tile_frame(), self.clock.animate_passes())
        } else {
            (0, 0)
        };
        SceneKey {
            camera: self.camera,
            zoom: self.zoom,
            view_size: self.viewport_size,
            layers: self.layers,
            show_editor_overlays: self.show_editor_overlays,
            show_specs: self.show_specs,
            show_iso_grid: self.show_iso_grid,
            animate: self.animate,
            show_npcs: self.show_npcs,
            show_items: self.show_items,
            tile_frame,
            animate_passes,
            highlight: self.highlight,
            hover_tile: self.hover_tile,
        }
    }

    fn render_options(&self) -> MapRenderOptions {
        MapRenderOptions {
            layers: self.layers,
            show_editor_overlays: self.show_editor_overlays,
            animate: self.animate,
            center: Some((0, 0)),
            trap_reveal_timer: 0,
            show_specs: self.show_specs,
            show_iso_grid: self.show_iso_grid,
            cursor_tile: self.hover_tile,
            show_npcs: self.show_npcs,
            show_items: self.show_items,
        }
    }

    pub fn group_visible(&self, group: LayerGroup) -> bool {
        match group {
            LayerGroup::Npcs => self.show_npcs,
            LayerGroup::Items => self.show_items,
            _ => group.layers().iter().all(|&layer| self.layers[layer]),
        }
    }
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

fn npc_graphic_from_ref(project: &Project, reference: &RefValue) -> Option<i64> {
    let key = record_ref_key(reference)?;
    let field = graphic_field(project, "npcs", "gfx021")?;
    let record = project.tables.get("npcs")?.get(key)?;
    match record.get(field)? {
        Value::Int(graphic) if (1..=240).contains(graphic) => Some(*graphic),
        _ => None,
    }
}

fn item_graphic_from_ref(project: &Project, reference: &RefValue) -> Option<(i64, bool)> {
    let key = record_ref_key(reference)?;
    let field = graphic_field(project, "items", "gfx023")?;
    let record = project.tables.get("items")?.get(key)?;
    let Value::Int(graphic) = record.get(field)? else {
        return None;
    };
    if *graphic <= 0 {
        return None;
    }
    let is_gold =
        project.lock.table("items").and_then(|lock| lock.id_of(key)) == Some(GOLD_ITEM_ID as u32);
    Some((*graphic, is_gold))
}

/// Display name of a record key, falling back to the key itself.
pub fn record_display_name(project: &Project, table: &str, key: &Key) -> String {
    if table == "maps" {
        return project
            .maps
            .get(key)
            .map(|map| map.header.name.trim().to_owned())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| key.as_str().to_owned());
    }
    if let Some(schema) = project.schema(table)
        && let Some(field) = schema.fields.iter().find(|field| field.role(&Role::Name))
        && let Some(record) = project.tables.get(table).and_then(|t| t.get(key))
        && let Some(Value::Str(name)) = record.get(&field.name)
        && !name.trim().is_empty()
    {
        return name.clone();
    }
    key.as_str().to_owned()
}

fn prefetch_map_bitmaps(source: &AppBitmapSource, map: &ProjectMap) {
    let mut refs = Vec::new();
    if map.header.fill_tile >= 1
        && let Some(id) = map.header.fill_tile.checked_add(100)
        && let Ok(id) = u32::try_from(id)
    {
        refs.push(BitmapRef::new(3, id));
    }
    for (layer_index, layer) in map.graphic_layers.iter().enumerate() {
        let gfx = match layer_index {
            0 | 6 => 3,
            1 => 4,
            2 | 8 => 5,
            3 | 4 => 6,
            5 => 7,
            7 => 22,
            _ => continue,
        };
        for row in &layer.rows {
            for tile in &row.tiles {
                if tile.graphic >= 1
                    && let Ok(id) = u32::try_from(tile.graphic + 100)
                {
                    refs.push(BitmapRef::new(gfx, id));
                }
            }
        }
    }
    source.prefetch(refs);
}

pub fn warp_at(map: &ProjectMap, tile: (i32, i32)) -> Option<&MapWarpRowTile> {
    for row in &map.warp_rows {
        if row.y != tile.1 {
            continue;
        }
        if let Some(found) = row.tiles.iter().find(|tile_entry| tile_entry.x == tile.0) {
            return Some(found);
        }
    }
    None
}

pub fn sign_at(map: &ProjectMap, tile: (i32, i32)) -> Option<&MapSign> {
    map.signs
        .iter()
        .find(|sign| sign.x == tile.0 && sign.y == tile.1)
}

pub fn sign_title(sign: &MapSign) -> String {
    if !sign.title.is_empty() {
        return sign.title.clone();
    }
    if let Some(raw) = &sign.raw {
        let count = usize::try_from(raw.title_length.max(0)).unwrap_or(0);
        return raw.string_data.chars().take(count).collect();
    }
    String::new()
}

pub fn spawns_at(map: &ProjectMap, tile: (i32, i32)) -> Vec<&MapSpawn> {
    map.npcs
        .iter()
        .filter(|spawn| spawn.x == tile.0 && spawn.y == tile.1)
        .collect()
}

pub fn chests_at(map: &ProjectMap, tile: (i32, i32)) -> Vec<&MapItem> {
    map.items
        .iter()
        .filter(|item| item.x == tile.0 && item.y == tile.1)
        .collect()
}

fn has_chest_spec(map: &ProjectMap, tile: (i32, i32)) -> bool {
    map.tile_spec_rows.iter().any(|row| {
        row.y == tile.1
            && row
                .tiles
                .iter()
                .any(|entry| entry.x == tile.0 && entry.tile_spec == 9)
    })
}

/// Stored tile spec at `tile`, if any.
pub fn spec_at(map: &ProjectMap, tile: (i32, i32)) -> Option<i32> {
    map.tile_spec_rows.iter().find_map(|row| {
        (row.y == tile.1)
            .then(|| {
                row.tiles
                    .iter()
                    .find(|entry| entry.x == tile.0)
                    .map(|entry| entry.tile_spec)
            })
            .flatten()
    })
}

/// One-line description of a tile's specials for the document status bar.
pub fn describe_tile(project: &Project, map: &ProjectMap, tile: (i32, i32)) -> String {
    let mut parts = Vec::new();
    if let Some(warp) = warp_at(map, tile) {
        let target = record_ref_key(&warp.warp.destination_map)
            .map(|key| record_display_name(project, "maps", key))
            .unwrap_or_else(|| "(none)".to_owned());
        parts.push(format!(
            "Warp -> {target} ({}, {})",
            warp.warp.destination_x, warp.warp.destination_y
        ));
    }
    if let Some(sign) = sign_at(map, tile) {
        parts.push(format!("Sign: {}", sign_title(sign)));
    }
    if let Some(spec) = spec_at(map, tile) {
        parts.push(format!("Spec: {}", spec_name(spec)));
    }
    let chests = chests_at(map, tile);
    for chest in &chests {
        let item = record_ref_key(&chest.item)
            .map(|key| record_display_name(project, "items", key))
            .unwrap_or_else(|| "(none)".to_owned());
        parts.push(format!("Chest: {item} x{}", chest.amount));
    }
    if chests.is_empty() && has_chest_spec(map, tile) {
        parts.push("Chest".to_owned());
    }
    for spawn in spawns_at(map, tile) {
        let npc = record_ref_key(&spawn.npc)
            .map(|key| record_display_name(project, "npcs", key))
            .unwrap_or_else(|| "(none)".to_owned());
        parts.push(format!("NPC spawn: {npc}"));
    }
    if parts.is_empty() {
        "—".to_owned()
    } else {
        parts.join(" | ")
    }
}

/// Hover tooltip text for warps, signs, tile specs, chest items and every NPC
/// spawn on the tile (one per line so stacked tiles list all of them).
pub fn hover_text(project: &Project, map: &ProjectMap, tile: (i32, i32)) -> String {
    let mut lines = Vec::new();
    if let Some(warp) = warp_at(map, tile) {
        let target = record_ref_key(&warp.warp.destination_map)
            .map(|key| record_display_name(project, "maps", key))
            .unwrap_or_else(|| "(none)".to_owned());
        lines.push(format!(
            "Warp to {target} ({}, {})",
            warp.warp.destination_x, warp.warp.destination_y
        ));
    }
    if let Some(sign) = sign_at(map, tile) {
        let title = sign_title(sign);
        lines.push(if title.is_empty() {
            "Sign".to_owned()
        } else {
            format!("Sign: {title}")
        });
    }
    if let Some(spec) = spec_at(map, tile) {
        lines.push(format!("Spec: {}", spec_name(spec)));
    }
    let chests = chests_at(map, tile);
    for chest in &chests {
        let item = record_ref_key(&chest.item)
            .map(|key| record_display_name(project, "items", key))
            .unwrap_or_else(|| "(none)".to_owned());
        let mut line = format!("Chest item: {item} x{}", chest.amount);
        if chest.key > 0 {
            line.push_str(&format!(" (key {})", chest.key));
        }
        if chest.spawn_time > 0 {
            line.push_str(&format!(" (spawn {}s)", chest.spawn_time));
        }
        lines.push(line);
    }
    if chests.is_empty() && has_chest_spec(map, tile) {
        lines.push("Chest".to_owned());
    }
    for (index, spawn) in spawns_at(map, tile).into_iter().enumerate() {
        let npc = record_ref_key(&spawn.npc)
            .map(|key| record_display_name(project, "npcs", key))
            .unwrap_or_else(|| "(none)".to_owned());
        lines.push(format!("NPC {}: {npc}", index + 1));
    }
    lines.join("\n")
}

/// Every activation choice on `tile`, in deterministic order: warp, then NPC
/// spawns in spawn-list order, then chest item records in list order.
pub fn activation_entries(
    project: &Project,
    map: &ProjectMap,
    tile: (i32, i32),
) -> Vec<ActivationEntry> {
    let mut out = Vec::new();
    if let Some(warp) = warp_at(map, tile)
        && let Some(key) = record_ref_key(&warp.warp.destination_map)
        && project.maps.contains_key(key)
    {
        let target = record_display_name(project, "maps", key);
        out.push(ActivationEntry {
            target: TileTarget::Map {
                key: key.clone(),
                tile: (warp.warp.destination_x, warp.warp.destination_y),
            },
            label: format!("Warp to {target}"),
            detail: format!("({}, {})", warp.warp.destination_x, warp.warp.destination_y),
        });
    }
    for (index, spawn) in map.npcs.iter().enumerate() {
        if spawn.x != tile.0 || spawn.y != tile.1 {
            continue;
        }
        if let Some(key) = record_ref_key(&spawn.npc)
            && project
                .tables
                .get("npcs")
                .is_some_and(|npcs| npcs.contains_key(key))
        {
            let name = record_display_name(project, "npcs", key);
            out.push(ActivationEntry {
                target: TileTarget::Npc(key.clone()),
                label: format!("NPC: {name}"),
                detail: format!("spawn {}", index + 1),
            });
        }
    }
    for (index, item) in map.items.iter().enumerate() {
        if item.x != tile.0 || item.y != tile.1 {
            continue;
        }
        if let Some(key) = record_ref_key(&item.item)
            && project
                .tables
                .get("items")
                .is_some_and(|items| items.contains_key(key))
        {
            let name = record_display_name(project, "items", key);
            out.push(ActivationEntry {
                target: TileTarget::Item(key.clone()),
                label: format!("Item: {name} x{}", item.amount),
                detail: format!("chest item {}", index + 1),
            });
        }
    }
    out
}

/// What a tile activation (double click, Enter, F12) does when unambiguous.
#[allow(dead_code)]
pub fn activation_at(project: &Project, map: &ProjectMap, tile: (i32, i32)) -> Option<TileTarget> {
    activation_entries(project, map, tile)
        .into_iter()
        .next()
        .map(|entry| entry.target)
}

fn sprite_contains(source: &AppBitmapSource, point: (f64, f64), sprite: &Sprite) -> Option<f64> {
    let (width, height) = source.size(sprite.src)?;
    let left = f64::from(sprite.dst.0);
    let top = f64::from(sprite.dst.1);
    let right = left + f64::from(width);
    let bottom = top + f64::from(height);
    if point.0 >= left - 1.0
        && point.0 < right + 1.0
        && point.1 >= top - 1.0
        && point.1 < bottom + 1.0
    {
        let cx = (left + right) / 2.0;
        let cy = (top + bottom) / 2.0;
        Some((point.0 - cx).powi(2) + (point.1 - cy).powi(2))
    } else {
        None
    }
}

fn leaf_stack_tile_at(
    doc: &MapDocument,
    map: &ProjectMap,
    project: &Project,
    source: &AppBitmapSource,
    point: (f64, f64),
) -> Option<(i32, i32)> {
    let mut spawn_tiles: BTreeMap<(i32, i32), Vec<usize>> = BTreeMap::new();
    if doc.show_npcs {
        for (index, spawn) in map.npcs.iter().enumerate() {
            spawn_tiles
                .entry((spawn.x, spawn.y))
                .or_default()
                .push(index);
        }
    }
    let mut item_tiles: BTreeMap<(i32, i32), Vec<usize>> = BTreeMap::new();
    if doc.show_items {
        for (index, item) in map.items.iter().enumerate() {
            item_tiles.entry((item.x, item.y)).or_default().push(index);
        }
    }
    let mut tiles: BTreeMap<(i32, i32), ()> = BTreeMap::new();
    for tile in spawn_tiles.keys().chain(item_tiles.keys()) {
        tiles.insert(*tile, ());
    }
    let mut best: Option<(f64, (i32, i32))> = None;
    for tile in tiles.keys() {
        let spawn_indices = spawn_tiles.get(tile).map_or(&[][..], Vec::as_slice);
        let item_indices = item_tiles.get(tile).map_or(&[][..], Vec::as_slice);
        let spawn_count = spawn_indices.len();
        let total = spawn_count + item_indices.len();
        if total <= 1 {
            continue;
        }
        let origin = tile_to_view((0, 0), *tile);
        for position in 0..total {
            let offset = stack_offset(position, total);
            let shifted = (origin.0 + offset.0, origin.1 + offset.1);
            let sprites = if position >= spawn_count {
                let Some(item) = item_indices
                    .get(position - spawn_count)
                    .and_then(|index| map.items.get(*index))
                else {
                    continue;
                };
                let Some((graphic, is_gold)) = item_graphic_from_ref(project, &item.item) else {
                    continue;
                };
                ground_item_sprites(
                    source,
                    graphic,
                    i64::from(item.amount.max(1)),
                    is_gold,
                    shifted,
                )
            } else {
                let Some(spawn) = spawn_indices
                    .get(position)
                    .and_then(|index| map.npcs.get(*index))
                else {
                    continue;
                };
                let Some(graphic) = npc_graphic_from_ref(project, &spawn.npc) else {
                    continue;
                };
                npc_sprites(
                    graphic,
                    Direction::Down,
                    NpcAction::Stand,
                    0,
                    shifted,
                    None,
                    source,
                )
            };
            for sprite in &sprites {
                if let Some(distance) = sprite_contains(source, point, sprite)
                    && best.as_ref().is_none_or(|(old, _)| distance < *old)
                {
                    best = Some((distance, *tile));
                }
            }
        }
    }
    best.map(|(_, tile)| tile)
}

struct MapSceneHooks<'a> {
    project: &'a Project,
    map: &'a ProjectMap,
    spawns_by_tile: HashMap<(i32, i32), Vec<usize>>,
    items_by_tile: HashMap<(i32, i32), Vec<usize>>,
    clock: Clock,
    animate: bool,
    show_npcs: bool,
    show_items: bool,
    show_editor_overlays: bool,
    source: &'a dyn BitmapSource,
    badges_drawn: HashSet<(i32, i32)>,
}

impl<'a> MapSceneHooks<'a> {
    #[allow(clippy::too_many_arguments)]
    fn new(
        project: &'a Project,
        map: &'a ProjectMap,
        clock: Clock,
        animate: bool,
        show_npcs: bool,
        show_items: bool,
        show_editor_overlays: bool,
        source: &'a dyn BitmapSource,
    ) -> Self {
        let mut spawns_by_tile: HashMap<(i32, i32), Vec<usize>> = HashMap::new();
        for (index, spawn) in map.npcs.iter().enumerate() {
            spawns_by_tile
                .entry((spawn.x, spawn.y))
                .or_default()
                .push(index);
        }
        let mut items_by_tile: HashMap<(i32, i32), Vec<usize>> = HashMap::new();
        for (index, item) in map.items.iter().enumerate() {
            items_by_tile
                .entry((item.x, item.y))
                .or_default()
                .push(index);
        }
        Self {
            project,
            map,
            spawns_by_tile,
            items_by_tile,
            clock,
            animate,
            show_npcs,
            show_items,
            show_editor_overlays,
            source,
            badges_drawn: HashSet::new(),
        }
    }

    fn visible_counts(&self, tile: (i32, i32)) -> (usize, usize) {
        let spawns = if self.show_npcs {
            self.spawns_by_tile.get(&tile).map_or(0, Vec::len)
        } else {
            0
        };
        let items = if self.show_items {
            self.items_by_tile.get(&tile).map_or(0, Vec::len)
        } else {
            0
        };
        (spawns, items)
    }

    fn push_badge(
        &mut self,
        tile: (i32, i32),
        anchor: (i32, i32),
        count: usize,
        scene: &mut Scene,
    ) {
        if !self.show_editor_overlays
            || count <= STACK_BADGE_THRESHOLD
            || !self.badges_drawn.insert(tile)
        {
            return;
        }
        // The badge sits just above-right of the tile diamond.
        let mut sprite = Sprite::new(stack_badge_ref(count), (anchor.0 + 34, anchor.1 - 8));
        sprite.blend = eostudio_render::Blend::Keyed;
        scene.sprites.push(sprite);
    }
}

impl MapHooks for MapSceneHooks<'_> {
    fn ground_items(&mut self, tile: (i32, i32), anchor: (i32, i32), scene: &mut Scene) {
        if !self.show_items {
            return;
        }
        let Some(indices) = self.items_by_tile.get(&tile) else {
            return;
        };
        let (spawn_count, item_count) = self.visible_counts(tile);
        let total = spawn_count + item_count;
        for (position, &index) in indices.iter().enumerate() {
            let Some(item) = self.map.items.get(index) else {
                continue;
            };
            let Some((graphic, is_gold)) = item_graphic_from_ref(self.project, &item.item) else {
                continue;
            };
            let amount = i64::from(item.amount.max(1));
            let offset = stack_offset(spawn_count + position, total);
            let shifted = (anchor.0 + offset.0, anchor.1 + offset.1);
            scene.sprites.extend(ground_item_sprites(
                self.source,
                graphic,
                amount,
                is_gold,
                shifted,
            ));
        }
        self.push_badge(tile, anchor, total, scene);
    }

    fn npcs(&mut self, tile: (i32, i32), anchor: (i32, i32), scene: &mut Scene) {
        if !self.show_npcs {
            return;
        }
        let Some(indices) = self.spawns_by_tile.get(&tile) else {
            return;
        };
        let (spawn_count, item_count) = self.visible_counts(tile);
        let total = spawn_count + item_count;
        for (position, &index) in indices.iter().enumerate() {
            let Some(spawn) = self.map.npcs.get(index) else {
                continue;
            };
            let Some(graphic) = npc_graphic_from_ref(self.project, &spawn.npc) else {
                continue;
            };
            let frame = if self.animate {
                npc_frame_for(self.clock, graphic, NpcAction::Stand, 0).unwrap_or(0)
            } else {
                0
            };
            let offset = stack_offset(position, total);
            let shifted = (anchor.0 + offset.0, anchor.1 + offset.1);
            scene.sprites.extend(npc_sprites(
                graphic,
                Direction::Down,
                NpcAction::Stand,
                frame,
                shifted,
                None,
                self.source,
            ));
        }
        self.push_badge(tile, anchor, total, scene);
    }
}

/// Builds one map scene around an explicit view-space pixel `camera`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_scene_for_camera(
    map: &ProjectMap,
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
    let mut hooks = MapSceneHooks::new(
        project,
        map,
        *clock,
        animate,
        show_npcs,
        show_items,
        options.show_editor_overlays,
        source,
    );
    let mut scene = map_scene(map, view, clock, source, options, &mut hooks);
    if let Some(tile) = highlight {
        let center = options
            .center
            .unwrap_or_else(|| eostudio_render::map::default_view_center(map));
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
    map: &ProjectMap,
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
    let center = options
        .center
        .unwrap_or_else(|| eostudio_render::map::default_view_center(map));
    let camera = camera_for_center(view_size, center, zoom_percent);
    let mut world_options = options.clone();
    world_options.center = Some((0, 0));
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

#[allow(clippy::too_many_arguments)]
fn rebuild_scene(
    ui: &mut Ui<Msg>,
    doc: &mut MapDocument,
    map: &ProjectMap,
    project: &Project,
    source: &AppBitmapSource,
) -> bool {
    let key = doc.scene_key();
    if doc.last_build.as_ref() == Some(&key) {
        return false;
    }
    let options = doc.render_options();
    let start = std::time::Instant::now();
    let (scene, camera) = build_scene_for_camera(
        map,
        project,
        source,
        &options,
        &doc.clock,
        doc.animate,
        doc.show_npcs,
        doc.show_items,
        doc.highlight,
        doc.viewport_size,
        doc.camera,
        doc.zoom,
    );
    doc.last_build_ms = start.elapsed().as_secs_f64() * 1000.0;
    ui[doc.viewport].renderer_mut().set_scene(scene, camera);
    doc.last_build = Some(key);
    doc.build_count += 1;
    true
}

fn sync_controls(ui: &mut Ui<Msg>, doc: &MapDocument) {
    for (index, group) in LayerGroup::ALL.iter().enumerate() {
        let visible = doc.group_visible(*group);
        let button = doc.layer_buttons[index];
        if ui[button].is_checked() != visible {
            ui[button].set_checked(visible);
        }
    }
    if ui[doc.overlay_button].is_checked() != doc.show_editor_overlays {
        ui[doc.overlay_button].set_checked(doc.show_editor_overlays);
    }
    if ui[doc.animate_button].is_checked() != doc.animate {
        ui[doc.animate_button].set_checked(doc.animate);
    }
    if ui[doc.grid_button].is_checked() != doc.show_iso_grid {
        ui[doc.grid_button].set_checked(doc.show_iso_grid);
    }
    if ui[doc.specs_button].is_checked() != doc.show_specs {
        ui[doc.specs_button].set_checked(doc.show_specs);
    }
    let can_zoom_in = doc.zoom < *ZOOM_LEVELS.last().unwrap_or(&ZOOM_DEFAULT);
    let can_zoom_out = doc.zoom > ZOOM_LEVELS[0];
    if ui[doc.zoom_in_button].is_enabled() != can_zoom_in {
        ui[doc.zoom_in_button].set_enabled(can_zoom_in);
    }
    if ui[doc.zoom_out_button].is_enabled() != can_zoom_out {
        ui[doc.zoom_out_button].set_enabled(can_zoom_out);
    }
    let can_reset = doc.zoom != ZOOM_DEFAULT;
    if ui[doc.zoom_reset_button].is_enabled() != can_reset {
        ui[doc.zoom_reset_button].set_enabled(can_reset);
    }
    let caption = format!("{}%", doc.zoom);
    if ui[doc.zoom_label].caption() != caption {
        ui[doc.zoom_label].set_caption(caption);
    }
    if ui[doc.legend_panel].is_visible() != doc.show_specs {
        ui[doc.legend_panel].set_visible(doc.show_specs);
    }
    for (_, label, _) in &doc.legend_items {
        if ui[*label].is_visible() != doc.show_specs {
            ui[*label].set_visible(doc.show_specs);
        }
    }
    if ui[doc.viewport].is_animating() != doc.animate {
        ui[doc.viewport].set_animating(doc.animate);
    }
}

fn update_status(ui: &mut Ui<Msg>, doc: &mut MapDocument, project: &Project, map: &ProjectMap) {
    let tile_text = match doc.hover_tile {
        Some((x, y)) => format!("Tile ({x}, {y})"),
        None => "Tile: —".to_owned(),
    };
    let specials = match doc.hover_tile {
        Some(tile) => describe_tile(project, map, tile),
        None => "—".to_owned(),
    };
    if doc.last_tile_status != tile_text {
        ui[doc.status].set_text(PANEL_TILE, tile_text.clone());
        doc.last_tile_status = tile_text;
    }
    if doc.last_specials_status != specials {
        ui[doc.status].set_text(PANEL_SPECIALS, specials.clone());
        doc.last_specials_status = specials;
    }
}

fn update_hover(
    ui: &mut Ui<Msg>,
    doc: &mut MapDocument,
    map: &ProjectMap,
    project: &Project,
    source: &AppBitmapSource,
) {
    let tile = doc
        .last_pointer
        .map(|point| doc.stack_hit_tile(map, project, source, point));
    let tile_changed = doc.hover_tile != tile;
    doc.hover_tile = tile;
    if tile_changed {
        rebuild_scene(ui, doc, map, project, source);
    }
    let hint = tile
        .map(|tile| hover_text(project, map, tile))
        .unwrap_or_default();
    if hint != doc.last_hint {
        ui[doc.viewport].set_hint(hint.clone());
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

    fn toggle_layer(&self, group: LayerGroup, visible: bool) -> Msg {
        match self {
            Self::Document(doc) => Msg::Map(MapMsg::ToggleLayer {
                doc: doc.clone(),
                group,
                visible,
            }),
            Self::Picker => Msg::CoordPicker(CoordPickerMsg::ToggleLayer { group, visible }),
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

/// Builds the map document widgets inside `dock`.
#[allow(clippy::too_many_arguments)]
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
    let map = project.maps.get(key);
    let name = map
        .map(|map| map.header.name.trim().to_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| key.as_str().to_owned());
    let doc_key = DocKey::Map(key.clone());
    let panel_id = doc_key.panel_id();
    let content = Panel::new().bevel_outer(Bevel::None);
    let (panel, content) =
        ui.dock_document(dock, DockPanel::new(name.as_str()).id(panel_id), content);
    let document = build_map_view_into(
        ui,
        content,
        key,
        project,
        source,
        initial_center,
        highlight,
        view,
        MapMessageTarget::Document(doc_key),
    );
    (panel, document)
}

/// Builds the shared map viewer (toolbar, status bar, viewport and specs
/// legend) inside `content`. Shared by map documents and the modal coordinate
/// picker; M7's map editor extends this same component.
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
    let map = project.maps.get(key);
    let toolbar = ui.add(
        content,
        Panel::new()
            .bevel_outer(Bevel::Lowered)
            .align(Align::Top)
            .bounds(0, 0, 0, 50),
    );

    let mut layer_buttons_vec = Vec::with_capacity(LayerGroup::ALL.len());
    let mut x = 6;
    for group in LayerGroup::ALL {
        let width = group.width();
        let button = ui.add(
            toolbar,
            Button::new(group.caption())
                .toggle(true)
                .checked(true)
                .hint(format!("Show or hide {}", group.caption()))
                .bounds(x, 3, width, 21)
                .on_toggle({
                    let target = target.clone();
                    move |visible| target.toggle_layer(group, visible)
                }),
        );
        layer_buttons_vec.push(button);
        x += width + 4;
    }
    let layer_buttons: [Handle<Button<Msg>>; 8] = layer_buttons_vec
        .try_into()
        .unwrap_or_else(|_| unreachable!("one button per layer group"));

    let overlay_button = ui.add(
        toolbar,
        Button::new("Editor overlays")
            .toggle(true)
            .checked(true)
            .hint("Show warp, sign, chest and NPC spawn markers")
            .bounds(6, 26, 92, 21)
            .on_toggle({
                let target = target.clone();
                move |visible| target.toggle_overlays(visible)
            }),
    );
    let animate_button = ui.add(
        toolbar,
        Button::new("Animate")
            .toggle(true)
            .checked(true)
            .hint("Animate tiles and standing NPCs")
            .bounds(102, 26, 62, 21)
            .on_toggle({
                let target = target.clone();
                move |animate| target.toggle_animate(animate)
            }),
    );
    let grid_button = ui.add(
        toolbar,
        Button::new("Grid")
            .toggle(true)
            .checked(false)
            .hint("Show or hide the iso grid overlay")
            .bounds(168, 26, 56, 21)
            .on_toggle({
                let target = target.clone();
                move |visible| target.toggle_grid(visible)
            }),
    );
    let specs_button = ui.add(
        toolbar,
        Button::new("Specs")
            .toggle(true)
            .checked(false)
            .hint("Show or hide the tile-specs layer")
            .bounds(228, 26, 54, 21)
            .on_toggle({
                let target = target.clone();
                move |visible| target.toggle_specs(visible)
            }),
    );
    let zoom_out_button = ui.add(
        toolbar,
        Button::new("-")
            .hint("Zoom out (Ctrl+-)")
            .bounds(288, 26, 24, 21)
            .on_click({
                let target = target.clone();
                target.zoom_out()
            }),
    );
    let zoom_label = ui.add(
        toolbar,
        Label::new("100%")
            .show_accel_char(false)
            .hint("Current zoom level")
            .bounds(316, 30, 44, 14),
    );
    let zoom_in_button = ui.add(
        toolbar,
        Button::new("+")
            .hint("Zoom in (Ctrl+=)")
            .bounds(364, 26, 24, 21)
            .on_click({
                let target = target.clone();
                target.zoom_in()
            }),
    );
    let zoom_reset_button = ui.add(
        toolbar,
        Button::new("1:1")
            .hint("Actual size, 100% (Ctrl+0)")
            .bounds(392, 26, 48, 21)
            .on_click({
                let target = target.clone();
                target.zoom_actual()
            }),
    );

    let status = ui.add(
        content,
        StatusBar::new()
            .size_grip(false)
            .align(Align::Bottom)
            .bounds(0, 0, 0, 20)
            .panel(StatusPanel::new("Tile: —").width(160))
            .panel(StatusPanel::new("—").spring()),
    );

    // Specs legend: shown while the Specs layer is on, listing every spec
    // present in the map with its colour/glyph and count.
    let legend_panel = ui.add(
        content,
        Panel::new()
            .bevel_outer(Bevel::Lowered)
            .align(Align::Right)
            .bounds(0, 0, 188, 0)
            .visible(false),
    );
    let mut legend_items = Vec::new();
    if let Some(map) = map {
        let mut counts: BTreeMap<i32, usize> = BTreeMap::new();
        for row in &map.tile_spec_rows {
            for tile in &row.tiles {
                *counts.entry(tile.tile_spec).or_insert(0) += 1;
            }
        }
        ui.add(
            legend_panel,
            Label::new("Specs legend")
                .show_accel_char(false)
                .bounds(8, 4, 172, 14),
        );
        if counts.is_empty() {
            ui.add(
                legend_panel,
                Label::new("No tile specs")
                    .show_accel_char(false)
                    .bounds(8, 22, 172, 14),
            );
        } else {
            for (index, (spec, count)) in counts.into_iter().enumerate() {
                let style = spec_style(spec);
                let text = format!("{}  {} ({})", style.glyph, spec_name(spec), count);
                let label = ui.add(
                    legend_panel,
                    Label::new(text)
                        .show_accel_char(false)
                        .text_color(Color::new(
                            style.color[0],
                            style.color[1],
                            style.color[2],
                            255,
                        ))
                        .bounds(8, 22 + index as i32 * 16, 172, 14),
                );
                legend_items.push((spec, label, count));
            }
        }
    }

    let viewport = ui.add(
        content,
        Viewport::new(SceneViewport::new(source.clone()))
            .align(Align::Client)
            .focusable(true)
            .animate(true)
            .hint("Map view")
            .on_mouse({
                let target = target.clone();
                move |event| Some(target.mouse(event))
            })
            .on_key({
                let target = target.clone();
                move |event| {
                    let handled = matches!(
                        event.key,
                        BevelKey::Left
                            | BevelKey::Right
                            | BevelKey::Up
                            | BevelKey::Down
                            | BevelKey::Enter
                            | BevelKey::F(12)
                            | BevelKey::Char('+' | '=' | '-' | '0')
                    );
                    handled.then(|| target.key(event.clone()))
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

    let center = initial_center.unwrap_or_else(|| {
        map.map(eostudio_render::map::default_view_center)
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
        layer_buttons,
        overlay_button,
        animate_button,
        grid_button,
        specs_button,
        zoom_out_button,
        zoom_in_button,
        zoom_reset_button,
        zoom_label,
        legend_panel,
        legend_items,
        camera,
        center,
        zoom,
        viewport_size,
        layers: view.layers,
        show_editor_overlays: view.show_editor_overlays,
        show_specs: view.show_specs,
        show_iso_grid: view.show_iso_grid,
        show_npcs: view.show_npcs,
        show_items: view.show_items,
        animate: view.animate,
        clock: Clock::default(),
        highlight,
        highlight_token: if highlight_present { 1 } else { 0 },
        highlight_timer: None,
        hover_tile: None,
        selected_tile: highlight,
        last_pointer: None,
        last_hint: String::new(),
        last_tile_status: String::new(),
        last_specials_status: String::new(),
        drag: None,
        last_build: None,
        build_count: 0,
        last_build_ms: 0.0,
    };
    if highlight_present && let Some(message) = target.highlight_expired(document.highlight_token) {
        document.highlight_timer = Some(ui.set_timer(Duration::from_millis(1200), message));
    }
    if let Some(map) = map {
        prefetch_map_bitmaps(source, map);
        rebuild_scene(ui, &mut document, map, project, source);
        update_status(ui, &mut document, project, map);
    }
    sync_controls(ui, &document);
    document
}

/// Captures a document's current view toggles.
pub fn view_state(doc: &MapDocument) -> MapViewState {
    MapViewState {
        layers: doc.layers,
        show_editor_overlays: doc.show_editor_overlays,
        show_specs: doc.show_specs,
        show_iso_grid: doc.show_iso_grid,
        show_npcs: doc.show_npcs,
        show_items: doc.show_items,
        animate: doc.animate,
    }
}

/// Applies app-wide view toggles to a map document, rebuilding its scene and
/// syncing its toolbar and legend when anything changed.
pub fn apply_view_state(
    ui: &mut Ui<Msg>,
    doc: &mut MapDocument,
    map: &ProjectMap,
    project: &Project,
    source: &AppBitmapSource,
    view: &MapViewState,
) {
    if &view_state(doc) == view {
        return;
    }
    doc.layers = view.layers;
    doc.show_editor_overlays = view.show_editor_overlays;
    doc.show_specs = view.show_specs;
    doc.show_iso_grid = view.show_iso_grid;
    doc.show_npcs = view.show_npcs;
    doc.show_items = view.show_items;
    doc.animate = view.animate;
    sync_controls(ui, doc);
    rebuild_scene(ui, doc, map, project, source);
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
    map: &ProjectMap,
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

pub fn handle_resize(
    ui: &mut Ui<Msg>,
    doc: &mut MapDocument,
    map: &ProjectMap,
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
    map: &ProjectMap,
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

pub fn set_layer_group(
    ui: &mut Ui<Msg>,
    doc: &mut MapDocument,
    map: &ProjectMap,
    project: &Project,
    source: &AppBitmapSource,
    group: LayerGroup,
    visible: bool,
) {
    match group {
        LayerGroup::Npcs => doc.show_npcs = visible,
        LayerGroup::Items => doc.show_items = visible,
        _ => {
            for &layer in group.layers() {
                doc.layers[layer] = visible;
            }
        }
    }
    sync_controls(ui, doc);
    rebuild_scene(ui, doc, map, project, source);
}

pub fn set_editor_overlays(
    ui: &mut Ui<Msg>,
    doc: &mut MapDocument,
    map: &ProjectMap,
    project: &Project,
    source: &AppBitmapSource,
    visible: bool,
) {
    doc.show_editor_overlays = visible;
    sync_controls(ui, doc);
    rebuild_scene(ui, doc, map, project, source);
}

pub fn set_iso_grid(
    ui: &mut Ui<Msg>,
    doc: &mut MapDocument,
    map: &ProjectMap,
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
    map: &ProjectMap,
    project: &Project,
    source: &AppBitmapSource,
    visible: bool,
) {
    if doc.show_specs != visible {
        doc.show_specs = visible;
        sync_controls(ui, doc);
        rebuild_scene(ui, doc, map, project, source);
    }
}

pub fn set_animate(
    ui: &mut Ui<Msg>,
    doc: &mut MapDocument,
    map: &ProjectMap,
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
    map: &ProjectMap,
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
    map: &ProjectMap,
    project: &Project,
    source: &AppBitmapSource,
    zoom: u16,
) {
    zoom_to_at(ui, doc, map, project, source, zoom, None);
}

pub fn zoom_in(
    ui: &mut Ui<Msg>,
    doc: &mut MapDocument,
    map: &ProjectMap,
    project: &Project,
    source: &AppBitmapSource,
) {
    let target = next_zoom_in(doc.zoom);
    zoom_to_at(ui, doc, map, project, source, target, None);
}

pub fn zoom_out(
    ui: &mut Ui<Msg>,
    doc: &mut MapDocument,
    map: &ProjectMap,
    project: &Project,
    source: &AppBitmapSource,
) {
    let target = next_zoom_out(doc.zoom);
    zoom_to_at(ui, doc, map, project, source, target, None);
}

pub fn zoom_actual(
    ui: &mut Ui<Msg>,
    doc: &mut MapDocument,
    map: &ProjectMap,
    project: &Project,
    source: &AppBitmapSource,
) {
    zoom_to_at(ui, doc, map, project, source, ZOOM_DEFAULT, None);
}

fn scroll_by_screen(
    ui: &mut Ui<Msg>,
    doc: &mut MapDocument,
    map: &ProjectMap,
    project: &Project,
    source: &AppBitmapSource,
    dx: i32,
    dy: i32,
) {
    if dx == 0 && dy == 0 {
        return;
    }
    let camera = scroll_camera(doc.camera, doc.zoom, dx, dy);
    if camera != doc.camera {
        doc.camera = camera;
        doc.sync_center();
        rebuild_scene(ui, doc, map, project, source);
        update_hover(ui, doc, map, project, source);
    }
}

/// Handles one mouse event; returns a tile to activate on a double click.
pub fn handle_mouse(
    ui: &mut Ui<Msg>,
    doc: &mut MapDocument,
    map: &ProjectMap,
    project: &Project,
    source: &AppBitmapSource,
    event: MouseEvent,
) -> Option<(i32, i32)> {
    let point = (event.position.x, event.position.y);
    match event.kind {
        MouseKind::Down(MouseButton::Left) if event.clicks >= 2 => {
            doc.drag = None;
            doc.last_pointer = Some(point);
            update_hover(ui, doc, map, project, source);
            return Some(doc.stack_hit_tile(map, project, source, point));
        }
        MouseKind::Down(MouseButton::Left)
        | MouseKind::Down(MouseButton::Middle)
        | MouseKind::Down(MouseButton::Right) => {
            doc.drag = Some(DragState {
                start_pos: point,
                start_camera: doc.camera,
                zoom_percent: doc.zoom,
            });
            doc.last_pointer = Some(point);
            if matches!(event.kind, MouseKind::Down(MouseButton::Left)) {
                doc.selected_tile = Some(doc.stack_hit_tile(map, project, source, point));
            }
            update_hover(ui, doc, map, project, source);
        }
        MouseKind::Up(_) => {
            doc.drag = None;
        }
        MouseKind::Move => {
            doc.last_pointer = Some(point);
            if let Some(drag) = doc.drag
                && (event.buttons.left || event.buttons.middle || event.buttons.right)
            {
                let dx = point.0.saturating_sub(drag.start_pos.0);
                let dy = point.1.saturating_sub(drag.start_pos.1);
                let camera = pan_camera_for_drag(drag.start_camera, drag.zoom_percent, dx, dy);
                if camera != doc.camera {
                    doc.camera = camera;
                    doc.sync_center();
                    rebuild_scene(ui, doc, map, project, source);
                }
            }
            update_hover(ui, doc, map, project, source);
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
        MouseKind::Wheel(delta) => {
            if delta == 0 {
                return None;
            }
            if event.modifiers.ctrl {
                let direction = if delta > 0 { 1 } else { -1 };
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
            } else if event.modifiers.shift {
                scroll_by_screen(ui, doc, map, project, source, -delta * WHEEL_PAN_PX, 0);
            } else {
                scroll_by_screen(ui, doc, map, project, source, 0, -delta * WHEEL_PAN_PX);
            }
        }
        MouseKind::HorizontalWheel(delta) if delta != 0 && !event.modifiers.ctrl => {
            scroll_by_screen(ui, doc, map, project, source, delta * WHEEL_PAN_PX, 0);
        }
        _ => {}
    }
    None
}

/// Handles a viewport key event; returns a tile to activate on Enter/F12.
pub fn handle_key(
    ui: &mut Ui<Msg>,
    doc: &mut MapDocument,
    map: &ProjectMap,
    project: &Project,
    source: &AppBitmapSource,
    event: &KeyEvent,
) -> Option<(i32, i32)> {
    if !event.pressed {
        return None;
    }
    let ctrl_only = event.modifiers.ctrl && !event.modifiers.alt && !event.modifiers.logo;
    if ctrl_only {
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
    let step = if event.modifiers.shift {
        ARROW_PAN_PX * FAST_PAN_MULTIPLIER
    } else {
        ARROW_PAN_PX
    };
    match event.key {
        BevelKey::Left => scroll_by_screen(ui, doc, map, project, source, -step, 0),
        BevelKey::Right => scroll_by_screen(ui, doc, map, project, source, step, 0),
        BevelKey::Up => scroll_by_screen(ui, doc, map, project, source, 0, -step),
        BevelKey::Down => scroll_by_screen(ui, doc, map, project, source, 0, step),
        BevelKey::Enter | BevelKey::F(12) => {
            return doc.hover_tile.or(doc.selected_tile);
        }
        BevelKey::Char('+') | BevelKey::Char('=') => zoom_in(ui, doc, map, project, source),
        BevelKey::Char('-') => zoom_out(ui, doc, map, project, source),
        _ => {}
    }
    None
}

/// Centers the view on `tile` and optionally highlights it briefly.
pub fn center_on(
    ui: &mut Ui<Msg>,
    doc: &mut MapDocument,
    map: &ProjectMap,
    project: &Project,
    source: &AppBitmapSource,
    tile: Option<(i32, i32)>,
) {
    if let Some(tile) = tile {
        doc.camera = camera_for_center(doc.viewport_size, tile, doc.zoom);
        doc.center = tile;
        doc.selected_tile = Some(tile);
        doc.last_pointer = None;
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
    map: &ProjectMap,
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
    }
    doc.highlight = highlight;
    rebuild_scene(ui, doc, map, project, source);
    update_hover(ui, doc, map, project, source);
}

/// Refreshes the status bar and hover hint after programmatic changes.
pub fn refresh_hover(
    ui: &mut Ui<Msg>,
    doc: &mut MapDocument,
    map: &ProjectMap,
    project: &Project,
    source: &AppBitmapSource,
) {
    update_hover(ui, doc, map, project, source);
}

/// Builds the one reusable tile-activation chooser (`PickList`) added to the
/// main form; double-clicking a tile with several spawns/items fills it.
pub fn activation_picker() -> PickList<Msg> {
    PickList::new()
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
