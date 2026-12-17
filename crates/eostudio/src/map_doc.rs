//! Read-only map document: a bevel `Viewport` hosting `SceneViewport` and the
//! R2 map scene builder (M4 A9).
//!
//! The document owns a view centre tile, 1x/2x zoom, layer group toggles, the
//! editor overlay marker toggle, animation clock and the tile under the
//! cursor. Following a warp reuses (or opens) the destination document and
//! centres it on the destination tile with a brief highlight.

use std::collections::{BTreeMap, HashSet};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use bevel::{
    Align, Bevel, Button, Color, DockHost, DockPanel, Drawing, DropDownPanel, Handle,
    Key as BevelKey, KeyEvent, Label, MouseButton, MouseEvent, MouseKind, Panel, PickList, PickRow,
    Point, Rect, Size, StatusBar, StatusPanel, TimerId, Ui, Viewport,
};
use eostudio_core::gfx_ids::GOLD_ITEM_ID;
use eostudio_core::keys::Key;
use eostudio_core::map_model::{
    MapDocument as CoreMapDocument, entity_amount, entity_coord, entity_coord_triples,
    entity_direction, entity_first_ref, entity_layer_by_role, entity_layer_records,
    entity_records_at, enum_value_i32, layer_fill_tile, map_display_name, spec_attr_str,
    spec_i32_at, spec_variant,
};
use eostudio_core::project::Project;
use eostudio_core::record::{Record, RefValue, Value};
use eostudio_core::schema::{EntityLayerDef, Role, Schema};
use eostudio_render::effects::ground_item_sprites;
use eostudio_render::gpu::SceneViewport;
use eostudio_render::map::{
    EDITOR_MARKER_GFX, MapHooks, MapPreview, MapRenderOptions, MapSceneCache, MapSpatialIndex,
    PreviewEntityKind, STACK_BADGE_THRESHOLD, preview_blend, spec_name, spec_style,
    stack_badge_ref, stack_offset, tile_to_view, view_to_tile,
};
use eostudio_render::{
    BitmapRef, BitmapSource, Camera, Clock, Direction, IRect, NpcAction, Scene, Sprite,
    npc_frame_for, npc_sprites,
};

use crate::bitmap_source::{AppBitmapSource, HIGHLIGHT_MARKER};
use crate::documents::DocKey;
use crate::map_edit::{self, layers, tools};
use crate::msg::{CoordPickerMsg, MapMsg, Msg};
use eostudio::thumbs::ThumbService;

/// Zoom levels offered by the map view (percent).
pub const ZOOM_LEVELS: [u16; 6] = [25, 50, 100, 200, 300, 400];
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
pub const SELECT_HINT: &str =
    "Drag to select an area; right-click for Copy / Cut / Paste / Delete; Esc to deselect";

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
            layers: Vec::new(),
            show_editor_overlays: true,
            show_specs: false,
            show_iso_grid: false,
            show_npcs: true,
            show_items: true,
            animate: true,
        }
    }
}

impl MapViewState {
    /// Whether graphic layer `index` is visible; missing entries default to on.
    pub fn layer_visible(&self, index: usize) -> bool {
        self.layers.get(index).copied().unwrap_or(true)
    }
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
    selection: Option<map_edit::select::Selection>,
    paste_preview: Option<map_edit::clipboard::PastePreview>,
}

#[derive(Debug)]
struct HoverDetail {
    tile: Option<(i32, i32)>,
    hint: String,
    specials: String,
}

/// Widgets and state for one open map document.
#[derive(Debug)]
pub struct MapDocument {
    pub key: Key,
    pub viewport: Handle<Viewport<Msg, SceneViewport>>,
    pub status: Handle<StatusBar>,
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
    /// Per-graphic-layer visibility in schema order.
    pub layers: Vec<bool>,
    pub show_editor_overlays: bool,
    pub show_specs: bool,
    pub show_iso_grid: bool,
    pub show_npcs: bool,
    pub show_items: bool,
    pub animate: bool,
    pub back_button: Handle<Button<Msg>>,
    pub forward_button: Handle<Button<Msg>>,
    /// Toolbar brush shape drop-down (editable maps only).
    pub shape_button: Option<Handle<DropDownPanel<Msg>>>,
    pub clipboard_scope_button: Option<Handle<Button<Msg>>>,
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
    /// Cached map extents and entity/spatial indexes, rebuilt once when the
    /// map changes instead of on every pan event.
    scene_cache: MapSceneCache,
    /// Cached `(tile, hover hint, status detail)` for the tile under the pointer.
    hover_detail: Option<HoverDetail>,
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
    /// Toolbar tool buttons paired with their tools.
    pub tool_buttons: Vec<(tools::Tool, Handle<Button<Msg>>)>,
    /// Whether this view is an editable map document (not the modal picker).
    pub editable: bool,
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
#[allow(dead_code)]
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
        map: &CoreMapDocument,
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
            layers: self.layers.clone(),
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
            selection: self.edit.selection,
            paste_preview: self.edit.paste_preview,
        }
    }

    fn render_options(&self) -> MapRenderOptions {
        MapRenderOptions {
            layers: self.layers.clone(),
            show_editor_overlays: self.show_editor_overlays,
            animate: self.animate,
            center: Some((0, 0)),
            trap_reveal_timer: 0,
            show_specs: self.show_specs,
            show_iso_grid: self.show_iso_grid,
            cursor_tile: self.hover_tile,
            show_npcs: self.show_npcs,
            show_items: self.show_items,
            preview: None,
        }
    }

    pub fn layer_visible(&self, index: usize) -> bool {
        self.layers.get(index).copied().unwrap_or(true)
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

/// Display name of a record key, falling back to the key itself.
pub fn record_display_name(project: &Project, table: &str, key: &Key) -> String {
    if table == "maps" {
        return project
            .map_documents
            .get(key)
            .and_then(|map| {
                project
                    .map_schema()
                    .map(|schema| map_display_name(key, map, schema))
            })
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
        let label = field
            .hints
            .label
            .clone()
            .unwrap_or_else(|| field.name.replace('_', " "));
        match record.get(&field.name) {
            Some(Value::Int(number)) if *number != 0 => {
                line.push_str(&format!(" ({label} {number})"));
            }
            Some(Value::Enum(variant)) if variant != "0" => {
                line.push_str(&format!(" ({label} {variant})"));
            }
            Some(Value::Bool(true)) => line.push_str(&format!(" ({label})")),
            Some(Value::Int(_)) => {
                let _ = schema;
            }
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
        parts.push(format!("Warp -> {target} ({x}, {y})"));
    }
    if let Some(sign) = sign_at(map, schema, tile) {
        parts.push(format!("Sign: {}", sign_title(sign)));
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
                "{}: {item_name} x{}",
                layer.label,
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
        let label = entity_ref_label(layer);
        for spawn in spawns_at(map, schema, tile) {
            let npc_name = entity_ref_target(layer, spawn)
                .map(|(table, key)| record_display_name(project, &table, &key))
                .unwrap_or_else(|| "(none)".to_owned());
            parts.push(format!("{label} spawn: {npc_name}"));
        }
    }
    if parts.is_empty() {
        "—".to_owned()
    } else {
        parts.join(" | ")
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
                "{}: {item_name} x{}",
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
                    label: format!("Item: {name} x{}", entity_amount(layer, record)),
                    detail: format!("item spawn {}", index + 1),
                });
            }
        }
    }
    out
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
    map: &CoreMapDocument,
    project: &Project,
    source: &AppBitmapSource,
    point: (f64, f64),
) -> Option<(i32, i32)> {
    let schema = project.map_schema()?;
    let npc_layer = entity_layer_by_role(schema, "npc_spawn");
    let item_layer = entity_layer_by_role(schema, "item_spawn");
    let mut spawn_tiles: BTreeMap<(i32, i32), Vec<usize>> = BTreeMap::new();
    if doc.show_npcs
        && let Some(layer) = npc_layer
    {
        for (index, record) in entity_layer_records(map, &layer.key).iter().enumerate() {
            if let Some(tile) = entity_coord(&layer.fields, record) {
                spawn_tiles.entry(tile).or_default().push(index);
            }
        }
    }
    let mut item_tiles: BTreeMap<(i32, i32), Vec<usize>> = BTreeMap::new();
    if doc.show_items
        && let Some(layer) = item_layer
    {
        for (index, record) in entity_layer_records(map, &layer.key).iter().enumerate() {
            if let Some(tile) = entity_coord(&layer.fields, record) {
                item_tiles.entry(tile).or_default().push(index);
            }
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
                let Some(layer) = item_layer else {
                    continue;
                };
                let Some(record) = item_indices
                    .get(position - spawn_count)
                    .and_then(|index| entity_layer_records(map, &layer.key).get(*index))
                else {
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
                ground_item_sprites(
                    source,
                    graphic,
                    i64::from(entity_amount(layer, record).max(1)),
                    is_gold,
                    shifted,
                )
            } else {
                let Some(layer) = npc_layer else {
                    continue;
                };
                let Some(record) = spawn_indices
                    .get(position)
                    .and_then(|index| entity_layer_records(map, &layer.key).get(*index))
                else {
                    continue;
                };
                let Some(reference) = entity_first_ref(layer, record) else {
                    continue;
                };
                let Some(graphic) =
                    npc_graphic_from_ref(project, &reference.table, reference.value)
                else {
                    continue;
                };
                let direction = entity_direction(layer, record)
                    .and_then(Direction::from_u8)
                    .unwrap_or(Direction::Down);
                npc_sprites(
                    graphic,
                    direction,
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
    map: &'a CoreMapDocument,
    schema: &'a Schema,
    index: &'a MapSpatialIndex,
    clock: Clock,
    animate: bool,
    show_npcs: bool,
    show_items: bool,
    show_editor_overlays: bool,
    source: &'a dyn BitmapSource,
    badges_drawn: HashSet<(i32, i32)>,
    preview: Option<MapPreview>,
}

impl<'a> MapSceneHooks<'a> {
    #[allow(clippy::too_many_arguments)]
    fn new(
        project: &'a Project,
        map: &'a CoreMapDocument,
        schema: &'a Schema,
        index: &'a MapSpatialIndex,
        clock: Clock,
        animate: bool,
        show_npcs: bool,
        show_items: bool,
        show_editor_overlays: bool,
        source: &'a dyn BitmapSource,
        preview: Option<MapPreview>,
    ) -> Self {
        Self {
            project,
            map,
            schema,
            index,
            clock,
            animate,
            show_npcs,
            show_items,
            show_editor_overlays,
            source,
            badges_drawn: HashSet::new(),
            preview,
        }
    }

    fn visible_counts(&self, tile: (i32, i32)) -> (usize, usize) {
        let spawns = if self.show_npcs {
            self.index.entity_count_at("npc_spawn", tile)
        } else {
            0
        };
        let items = if self.show_items {
            self.index.entity_count_at("item_spawn", tile)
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
        let mut sprite = Sprite::new(stack_badge_ref(count), (anchor.0 + 34, anchor.1 - 8));
        sprite.blend = eostudio_render::Blend::Keyed;
        scene.sprites.push(sprite);
    }
}

impl MapHooks for MapSceneHooks<'_> {
    fn ground_items(&mut self, tile: (i32, i32), anchor: (i32, i32), scene: &mut Scene) {
        if self.show_items
            && self.index.entity_count_at("item_spawn", tile) > 0
            && let Some(layer) = entity_layer_by_role(self.schema, "item_spawn")
        {
            let (spawn_count, item_count) = self.visible_counts(tile);
            let total = spawn_count + item_count;
            let records = entity_layer_records(self.map, &layer.key);
            for (position, index) in self.index.entity_indices_at("item_spawn", tile).enumerate() {
                let Some(record) = records.get(index) else {
                    continue;
                };
                let Some(reference) = entity_first_ref(layer, record) else {
                    continue;
                };
                let Some((graphic, is_gold)) =
                    item_graphic_from_ref(self.project, &reference.table, reference.value)
                else {
                    continue;
                };
                let amount = i64::from(entity_amount(layer, record).max(1));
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
        if let Some(preview) = &self.preview {
            for entity in preview
                .entities
                .iter()
                .filter(|entity| entity.kind == PreviewEntityKind::Item && entity.tile == tile)
            {
                let shifted = (anchor.0 + entity.offset.0, anchor.1 + entity.offset.1);
                let mut sprites = ground_item_sprites(
                    self.source,
                    entity.graphic,
                    entity.amount,
                    entity.is_gold,
                    shifted,
                );
                for sprite in &mut sprites {
                    sprite.blend = preview_blend(sprite.blend, preview.alpha);
                }
                scene.sprites.extend(sprites);
            }
        }
    }

    fn npcs(&mut self, tile: (i32, i32), anchor: (i32, i32), scene: &mut Scene) {
        if self.show_npcs
            && self.index.entity_count_at("npc_spawn", tile) > 0
            && let Some(layer) = entity_layer_by_role(self.schema, "npc_spawn")
        {
            let (spawn_count, item_count) = self.visible_counts(tile);
            let total = spawn_count + item_count;
            let records = entity_layer_records(self.map, &layer.key);
            for (position, index) in self.index.entity_indices_at("npc_spawn", tile).enumerate() {
                let Some(record) = records.get(index) else {
                    continue;
                };
                let Some(reference) = entity_first_ref(layer, record) else {
                    continue;
                };
                let Some(graphic) =
                    npc_graphic_from_ref(self.project, &reference.table, reference.value)
                else {
                    continue;
                };
                let frame = if self.animate {
                    npc_frame_for(self.clock, graphic, NpcAction::Stand, 0).unwrap_or(0)
                } else {
                    0
                };
                let direction = entity_direction(layer, record)
                    .and_then(Direction::from_u8)
                    .unwrap_or(Direction::Down);
                let offset = stack_offset(position, total);
                let shifted = (anchor.0 + offset.0, anchor.1 + offset.1);
                scene.sprites.extend(npc_sprites(
                    graphic,
                    direction,
                    NpcAction::Stand,
                    frame,
                    shifted,
                    None,
                    self.source,
                ));
            }
            self.push_badge(tile, anchor, total, scene);
        }
        if let Some(preview) = &self.preview {
            for entity in preview
                .entities
                .iter()
                .filter(|entity| entity.kind == PreviewEntityKind::Npc && entity.tile == tile)
            {
                let frame = if self.animate {
                    npc_frame_for(self.clock, entity.graphic, NpcAction::Stand, 0).unwrap_or(0)
                } else {
                    0
                };
                let shifted = (anchor.0 + entity.offset.0, anchor.1 + entity.offset.1);
                let mut sprites = npc_sprites(
                    entity.graphic,
                    entity.direction,
                    NpcAction::Stand,
                    frame,
                    shifted,
                    None,
                    self.source,
                );
                for sprite in &mut sprites {
                    sprite.blend = preview_blend(sprite.blend, preview.alpha);
                }
                scene.sprites.extend(sprites);
            }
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
    cache.prepare(map, schema, source);
    let index = cache.index();
    let mut hooks = MapSceneHooks::new(
        project,
        map,
        schema,
        index,
        *clock,
        animate,
        show_npcs,
        show_items,
        options.show_editor_overlays,
        source,
        options.preview.clone(),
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
    map: &CoreMapDocument,
    project: &Project,
    source: &AppBitmapSource,
) -> bool {
    let key = doc.scene_key();
    if doc.last_build.as_ref() == Some(&key) {
        return false;
    }
    let mut options = doc.render_options();
    let schema_for_preview = project.map_schema();
    options.preview = if doc.editable {
        schema_for_preview.and_then(|schema| {
            crate::map_edit::preview::build_preview(
                project,
                map,
                schema,
                &doc.edit,
                doc.hover_tile,
                doc.show_npcs,
                doc.show_items,
            )
        })
    } else {
        None
    };
    let start = std::time::Instant::now();
    let mut filtered_map;
    let render_map = if let Some(schema) = project.map_schema() {
        let hidden: Vec<String> = schema
            .map
            .as_ref()
            .map(|map_schema| {
                map_schema
                    .entity_layers
                    .iter()
                    .filter(|layer| {
                        !doc.edit
                            .entity_visible
                            .get(&layer.key)
                            .copied()
                            .unwrap_or(true)
                    })
                    .map(|layer| layer.key.clone())
                    .filter(|key| {
                        map.entity_layers
                            .get(key)
                            .is_some_and(|records| !records.is_empty())
                    })
                    .collect()
            })
            .unwrap_or_default();
        if hidden.is_empty() {
            map
        } else {
            filtered_map = map.clone();
            for key in hidden {
                filtered_map.entity_layers.insert(key, Vec::new());
            }
            &filtered_map
        }
    } else {
        map
    };
    let (mut scene, camera) = build_scene_for_camera_cached(
        render_map,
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
    doc.last_build_ms = start.elapsed().as_secs_f64() * 1000.0;
    ui[doc.viewport].renderer_mut().set_scene(scene, camera);
    doc.last_build = Some(key);
    doc.build_count += 1;
    true
}

fn sync_controls(ui: &mut Ui<Msg>, doc: &MapDocument) {
    for (tool, button) in &doc.tool_buttons {
        let active = doc.edit.tool == *tool;
        if ui[*button].is_checked() != active {
            ui[*button].set_checked(active);
        }
    }
    layers::sync(ui, doc);
    if let Some(shape_button) = doc.shape_button {
        let caption = format!("Brush: {}", doc.edit.shape.summary());
        if ui[shape_button].caption() != caption {
            ui[shape_button].set_caption(caption);
        }
        let shape = doc.edit.shape.clone();
        ui[shape_button].draw(|drawing| draw_shape_panel(drawing, &shape));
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
    if let Some(button) = doc.clipboard_scope_button {
        let caption = doc.edit.clipboard_scope.label();
        if ui[button].caption() != caption {
            ui[button].set_caption(caption);
        }
        let all = doc.edit.clipboard_scope.all_visible();
        if ui[button].is_checked() != all {
            ui[button].set_checked(all);
        }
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

fn update_status(
    ui: &mut Ui<Msg>,
    doc: &mut MapDocument,
    project: &Project,
    map: &CoreMapDocument,
) {
    let tile_text = match doc.hover_tile {
        Some((x, y)) => format!("Tile ({x}, {y})"),
        None => "Tile: —".to_owned(),
    };
    let specials = if doc.edit.tool == tools::Tool::Select {
        SELECT_HINT.to_owned()
    } else {
        match &doc.hover_detail {
            Some(detail) if detail.tile == doc.hover_tile => detail.specials.clone(),
            _ => match doc.hover_tile {
                Some(tile) => describe_tile(project, map, tile),
                None => "—".to_owned(),
            },
        }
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
    let name = project
        .map_documents
        .get(key)
        .zip(project.map_schema())
        .map(|(map, schema)| map_display_name(key, map, schema))
        .unwrap_or_else(|| key.as_str().to_owned());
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

/// Builds the shared map viewer (toolbar, status bar, viewport and specs
/// legend) inside `content`. Shared by map documents and the modal coordinate
/// picker; M7's map editor extends this same component.
const SHAPE_PANEL_W: i32 = 168;
const SHAPE_PANEL_H: i32 = 124;
const SHAPE_PRESET_Y: i32 = 4;
const SHAPE_PRESET_W: i32 = 36;
const SHAPE_PRESET_H: i32 = 20;
const SHAPE_PRESET_X: i32 = 6;
const SHAPE_PRESET_STEP: i32 = 40;
const SHAPE_GRID_X: i32 = 35;
const SHAPE_GRID_Y: i32 = 30;
const SHAPE_CELL_W: i32 = 18;
const SHAPE_CELL_H: i32 = 16;
const SHAPE_CELL_STEP_X: i32 = 20;
const SHAPE_CELL_STEP_Y: i32 = 18;
const SHAPE_PRESETS: [i32; 4] = [1, 2, 3, 5];

fn draw_shape_panel(drawing: &mut Drawing, shape: &tools::BrushShape) {
    let face = Color::rgb(0xf0f0f0);
    let ink = Color::rgb(0x202020);
    let border = Color::rgb(0x707070);
    let blue = Color::rgb(0x2050a0);
    let white = Color::rgb(0xffffff);
    drawing.fill_rect(Rect::new(0, 0, SHAPE_PANEL_W, SHAPE_PANEL_H), face);
    for (index, size) in SHAPE_PRESETS.into_iter().enumerate() {
        let x = SHAPE_PRESET_X + index as i32 * SHAPE_PRESET_STEP;
        let rect = Rect::new(x, SHAPE_PRESET_Y, SHAPE_PRESET_W, SHAPE_PRESET_H);
        let selected = *shape == tools::BrushShape::preset(size);
        drawing.rectangle(
            rect,
            if selected { blue } else { border },
            if selected { blue } else { white },
        );
        let label = format!("{size}×{size}");
        drawing.text(
            Point::new(x + 8, SHAPE_PRESET_Y + 4),
            label,
            if selected { white } else { ink },
        );
    }
    for dy in -2..=2 {
        for dx in -2..=2 {
            let x = SHAPE_GRID_X + (dx + 2) * SHAPE_CELL_STEP_X;
            let y = SHAPE_GRID_Y + (dy + 2) * SHAPE_CELL_STEP_Y;
            let rect = Rect::new(x, y, SHAPE_CELL_W, SHAPE_CELL_H);
            let on = shape.get(dx, dy);
            drawing.rectangle(rect, border, if on { blue } else { white });
        }
    }
}

fn shape_edit_at(point: Point) -> Option<map_edit::MapEditMsg> {
    if point.y >= SHAPE_PRESET_Y && point.y < SHAPE_PRESET_Y + SHAPE_PRESET_H {
        for (index, size) in SHAPE_PRESETS.into_iter().enumerate() {
            let x = SHAPE_PRESET_X + index as i32 * SHAPE_PRESET_STEP;
            if point.x >= x && point.x < x + SHAPE_PRESET_W {
                return Some(map_edit::MapEditMsg::SetShapePreset { size });
            }
        }
    }
    let gx = point.x - SHAPE_GRID_X;
    let gy = point.y - SHAPE_GRID_Y;
    if gx >= 0 && gy >= 0 {
        let col = gx / SHAPE_CELL_STEP_X;
        let row = gy / SHAPE_CELL_STEP_Y;
        let in_cell =
            gx % SHAPE_CELL_STEP_X < SHAPE_CELL_W && gy % SHAPE_CELL_STEP_Y < SHAPE_CELL_H;
        if (0..5).contains(&col) && (0..5).contains(&row) && in_cell {
            return Some(map_edit::MapEditMsg::ToggleShapeCell {
                dx: col - 2,
                dy: row - 2,
            });
        }
    }
    None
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
    let toolbar = ui.add(
        content,
        Panel::new()
            .bevel_outer(Bevel::Lowered)
            .align(Align::Top)
            .bounds(0, 0, 0, 28),
    );
    let editing_doc_key = match &target {
        MapMessageTarget::Document(doc) => Some(doc.clone()),
        MapMessageTarget::Picker => None,
    };

    let mut edit_state = map_edit::EditState::new(schema);
    if let Some(project_map_schema) = schema {
        edit_state.ensure_defaults(project, project_map_schema);
    }

    let left_panel = ui.add(
        toolbar,
        Panel::new()
            .bevel_outer(Bevel::None)
            .align(Align::Left)
            .bounds(0, 0, 278, 28),
    );
    let right_panel = ui.add(
        toolbar,
        Panel::new()
            .bevel_outer(Bevel::None)
            .align(Align::Right)
            .bounds(0, 0, 318, 28),
    );

    let mut tool_buttons = Vec::new();
    if editable {
        let mut tool_x = 4;
        for tool in tools::Tool::ALL {
            let button = ui.add(
                left_panel,
                Button::new("")
                    .image(tool.icon())
                    .toggle(true)
                    .checked(edit_state.tool == tool)
                    .hint(tool.hint())
                    .bounds(tool_x, 3, 22, 22)
                    .on_toggle({
                        let doc_key = editing_doc_key.clone();
                        move |_| match &doc_key {
                            Some(doc) => Msg::Map(MapMsg::Edit {
                                doc: doc.clone(),
                                edit: map_edit::MapEditMsg::SetTool(tool),
                            }),
                            None => Msg::Help(crate::msg::HelpMsg::MessageBoxClosed),
                        }
                    }),
            );
            tool_buttons.push((tool, button));
            tool_x += 24;
        }
    }

    let shape_button = if editable {
        editing_doc_key.as_ref().map(|doc_key| {
            let doc = doc_key.clone();
            let shape = edit_state.shape.clone();
            let mut panel = DropDownPanel::new(format!("Brush: {}", shape.summary()))
                .panel_size(SHAPE_PANEL_W + 8, SHAPE_PANEL_H + 8)
                .hint("Brush shape and quick presets")
                .bounds(126, 3, 82, 22)
                .on_click(move |point| {
                    let Some(edit) = shape_edit_at(point) else {
                        return Msg::Help(crate::msg::HelpMsg::MessageBoxClosed);
                    };
                    Msg::Map(MapMsg::Edit {
                        doc: doc.clone(),
                        edit,
                    })
                });
            let shape = shape.clone();
            panel.draw(|drawing| draw_shape_panel(drawing, &shape));
            ui.add(left_panel, panel)
        })
    } else {
        None
    };

    let clipboard_scope_button = if editable {
        editing_doc_key.as_ref().map(|doc_key| {
            let doc_key = doc_key.clone();
            ui.add(
                left_panel,
                Button::new(edit_state.clipboard_scope.label())
                    .toggle(true)
                    .checked(edit_state.clipboard_scope.all_visible())
                    .hint("Copy, cut and delete all visible layers or only the active layer")
                    .bounds(212, 3, 62, 22)
                    .on_toggle(move |all| {
                        let scope = if all {
                            map_edit::clipboard::ClipboardScope::AllVisible
                        } else {
                            map_edit::clipboard::ClipboardScope::ActiveLayer
                        };
                        Msg::Map(MapMsg::Edit {
                            doc: doc_key.clone(),
                            edit: map_edit::MapEditMsg::SetClipboardScope(scope),
                        })
                    }),
            )
        })
    } else {
        None
    };

    let back_button = ui.add(
        right_panel,
        Button::new("<")
            .enabled(false)
            .hint("Back in map history (Alt+Left)")
            .bounds(4, 3, 18, 22)
            .on_click(map_edit_button(
                editing_doc_key.as_ref(),
                map_edit::MapEditMsg::NavigateBack,
            )),
    );
    let forward_button = ui.add(
        right_panel,
        Button::new(">")
            .enabled(false)
            .hint("Forward in map history (Alt+Right)")
            .bounds(24, 3, 18, 22)
            .on_click(map_edit_button(
                editing_doc_key.as_ref(),
                map_edit::MapEditMsg::NavigateForward,
            )),
    );
    let grid_button = ui.add(
        right_panel,
        Button::new("Grid")
            .toggle(true)
            .checked(false)
            .hint("Show or hide the iso grid overlay")
            .bounds(46, 3, 32, 22)
            .on_toggle({
                let target = target.clone();
                move |visible| target.toggle_grid(visible)
            }),
    );
    let specs_button = ui.add(
        right_panel,
        Button::new("Specs")
            .toggle(true)
            .checked(false)
            .hint("Show or hide the tile-specs layer")
            .bounds(80, 3, 34, 22)
            .on_toggle({
                let target = target.clone();
                move |visible| target.toggle_specs(visible)
            }),
    );
    let animate_button = ui.add(
        right_panel,
        Button::new("Animate")
            .toggle(true)
            .checked(true)
            .hint("Animate tiles and standing NPCs")
            .bounds(116, 3, 46, 22)
            .on_toggle({
                let target = target.clone();
                move |animate| target.toggle_animate(animate)
            }),
    );
    let overlay_button = ui.add(
        right_panel,
        Button::new("Overlays")
            .toggle(true)
            .checked(true)
            .hint("Editor overlays: show warp, sign, item and NPC spawn markers")
            .bounds(164, 3, 48, 22)
            .on_toggle({
                let target = target.clone();
                move |visible| target.toggle_overlays(visible)
            }),
    );
    let zoom_out_button = ui.add(
        right_panel,
        Button::new("-")
            .hint("Zoom out (Ctrl+-)")
            .bounds(216, 3, 18, 22)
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
            .bounds(236, 7, 30, 14),
    );
    let zoom_in_button = ui.add(
        right_panel,
        Button::new("+")
            .hint("Zoom in (Ctrl+=)")
            .bounds(268, 3, 18, 22)
            .on_click({
                let target = target.clone();
                target.zoom_in()
            }),
    );
    let zoom_reset_button = ui.add(
        right_panel,
        Button::new("1:1")
            .hint("Actual size, 100% (Ctrl+0)")
            .bounds(288, 3, 26, 22)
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
            .panel(StatusPanel::new("Tile: —").width(120))
            .panel(StatusPanel::new("—").spring()),
    );

    let layer_entries = schema.map(layers::layer_entries).unwrap_or_default();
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
    if let (Some(map), Some(schema)) = (map, schema) {
        let mut counts: BTreeMap<i32, usize> = BTreeMap::new();
        if let Some(grid_def) = eostudio_core::map_model::spec_grid_def(schema)
            && let Some(grid) = map.grid_layers.get(&grid_def.key)
        {
            for row in &grid.rows {
                for tile in &row.tiles {
                    *counts
                        .entry(enum_value_i32(schema, &grid_def.enum_name, &tile.value))
                        .or_insert(0) += 1;
                }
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
                let style = spec_style(schema, spec);
                let text = format!("{}  {} ({})", style.glyph, spec_name(schema, spec), count);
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
                            BevelKey::Escape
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
        layers: (0..definitions.len())
            .map(|index| view.layer_visible(index))
            .collect(),
        show_editor_overlays: view.show_editor_overlays,
        show_specs: view.show_specs,
        show_iso_grid: view.show_iso_grid,
        show_npcs: view.show_npcs,
        show_items: view.show_items,
        animate: view.animate,
        back_button,
        forward_button,
        shape_button,
        clipboard_scope_button,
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
        scene_cache: MapSceneCache::new(),
        hover_detail: None,
        build_count: 0,
        last_build_ms: 0.0,
        layer_entries,
        edit: edit_state,
        layers_ui,
        tool_buttons,
        editable,
    };
    if highlight_present && let Some(message) = target.highlight_expired(document.highlight_token) {
        document.highlight_timer = Some(ui.set_timer(Duration::from_millis(1200), message));
    }
    if let (Some(map), Some(schema)) = (map, schema) {
        if editable {
            layers::ensure_state(&mut document, schema, view);
        }
        prefetch_map_bitmaps(source, map, schema);
        rebuild_scene(ui, &mut document, map, project, source);
        update_status(ui, &mut document, project, map);
    }
    layers::sync(ui, &document);
    sync_controls(ui, &document);
    document
}

/// Captures a document's current view toggles.
pub fn view_state(doc: &MapDocument) -> MapViewState {
    MapViewState {
        layers: doc.layers.clone(),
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
    doc.show_specs = view.show_specs;
    doc.show_iso_grid = view.show_iso_grid;
    doc.show_npcs = view.show_npcs;
    doc.show_items = view.show_items;
    doc.animate = view.animate;
    if let Some(schema) = project.map_schema() {
        layers::sync_from_flags(doc, schema);
    }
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
    doc.last_build = None;
    rebuild_scene(ui, doc, map, project, source);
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
    doc.show_editor_overlays = visible;
    sync_controls(ui, doc);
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
    match event.kind {
        MouseKind::Down(MouseButton::Left)
            if event.clicks >= 2 && doc.edit.tool != tools::Tool::Select =>
        {
            doc.drag = None;
            doc.last_pointer = Some(point);
            update_hover(ui, doc, map, project, source);
            return Some(doc.stack_hit_tile(map, project, source, point));
        }
        MouseKind::Down(MouseButton::Left) => {
            doc.drag = None;
            doc.last_pointer = Some(point);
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
            update_hover_inner(ui, doc, map, project, source, camera_changed);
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
            zoom_step_at(ui, doc, map, project, source, delta, point);
        }
        MouseKind::WheelPixels { y, .. } if y != 0.0 => {
            let direction = if y < 0.0 { 1 } else { -1 };
            zoom_step_at(ui, doc, map, project, source, direction, point);
        }
        MouseKind::HorizontalWheel(delta) if delta != 0 => {
            zoom_step_at(ui, doc, map, project, source, delta, point);
        }
        MouseKind::Zoom { delta, .. } if delta != 0.0 => {
            let direction = if delta > 0.0 { 1 } else { -1 };
            zoom_step_at(ui, doc, map, project, source, direction, point);
        }
        _ => {}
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
    match event.key {
        BevelKey::Enter | BevelKey::F(12) => {
            return doc.hover_tile.or(doc.selected_tile);
        }
        BevelKey::Char('+') | BevelKey::Char('=') => zoom_in(ui, doc, map, project, source),
        BevelKey::Char('-') => zoom_out(ui, doc, map, project, source),
        BevelKey::Char(ch) => {
            if let Some(tool) = tools::Tool::from_shortcut(ch) {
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

/// Centers the view on `tile` and optionally highlights it briefly.
pub fn center_on(
    ui: &mut Ui<Msg>,
    doc: &mut MapDocument,
    map: &CoreMapDocument,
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
