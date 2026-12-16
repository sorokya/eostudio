//! Read-only map document: a bevel `Viewport` hosting `SceneViewport` and the
//! R2 map scene builder (M4 A9).
//!
//! The document owns a view centre tile, 1x/2x zoom, layer group toggles, the
//! editor overlay marker toggle, animation clock and the tile under the
//! cursor. Following a warp reuses (or opens) the destination document and
//! centres it on the destination tile with a brief highlight.

use std::collections::HashMap;
use std::time::Duration;

use bevel::{
    Align, Bevel, Button, DockHost, DockPanel, Handle, Key as BevelKey, KeyEvent, MouseButton,
    MouseEvent, MouseKind, Panel, Size, StatusBar, StatusPanel, TimerId, Ui, Viewport,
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
    tile_to_view, view_scroll_offset, view_to_tile,
};
use eostudio_render::{
    BitmapRef, BitmapSource, Camera, Clock, Direction, IRect, NpcAction, Scene, Sprite, map_scene,
    npc_frame_for, npc_sprites,
};

use crate::bitmap_source::{AppBitmapSource, HIGHLIGHT_MARKER};
use crate::documents::DocKey;
use crate::msg::{MapMsg, Msg};

/// The README/task layer groups offered as toolbar toggles.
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
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct DragState {
    start_pos: (i32, i32),
    start_scroll: (i32, i32),
    zoom: u8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct SceneKey {
    center: (i32, i32),
    zoom: u8,
    view_size: (i32, i32),
    layers: [bool; 9],
    show_editor_overlays: bool,
    animate: bool,
    show_npcs: bool,
    show_items: bool,
    tile_frame: u8,
    animate_passes: u64,
    highlight: Option<(i32, i32)>,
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
    pub zoom1_button: Handle<Button<Msg>>,
    pub zoom2_button: Handle<Button<Msg>>,
    /// View centre tile.
    pub center: (i32, i32),
    /// Integer zoom, 1 or 2.
    pub zoom: u8,
    /// Logical viewport size reported by `on_resize`.
    pub viewport_size: (i32, i32),
    /// Per-layer visibility in the renderer's `LAYER_*` order.
    pub layers: [bool; 9],
    pub show_editor_overlays: bool,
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

impl MapDocument {
    /// Screen-logical point of the centre of `tile`'s footprint.
    #[cfg(test)]
    pub fn tile_screen_point(&self, tile: (i32, i32)) -> (i32, i32) {
        let (camera, _) = camera_for(self.viewport_size, self.zoom);
        let (origin_x, origin_y) = tile_to_view(self.center, tile);
        let zoom = i32::from(self.zoom.clamp(1, 2));
        (
            (origin_x + 32 - camera.x) * zoom,
            (origin_y + 16 - camera.y) * zoom,
        )
    }

    /// Tile under a viewport-relative screen point.
    pub fn tile_at_point(&self, point: (i32, i32)) -> (i32, i32) {
        let (camera, _) = camera_for(self.viewport_size, self.zoom);
        let zoom = i32::from(self.zoom.clamp(1, 2));
        let view_point = (
            camera.x + point.0.div_euclid(zoom),
            camera.y + point.1.div_euclid(zoom),
        );
        view_to_tile(self.center, view_point)
    }

    fn scene_key(&self) -> SceneKey {
        let (tile_frame, animate_passes) = if self.animate {
            (self.clock.map_tile_frame(), self.clock.animate_passes())
        } else {
            (0, 0)
        };
        SceneKey {
            center: self.center,
            zoom: self.zoom,
            view_size: self.viewport_size,
            layers: self.layers,
            show_editor_overlays: self.show_editor_overlays,
            animate: self.animate,
            show_npcs: self.show_npcs,
            show_items: self.show_items,
            tile_frame,
            animate_passes,
            highlight: self.highlight,
        }
    }

    fn render_options(&self) -> MapRenderOptions {
        MapRenderOptions {
            layers: self.layers,
            show_editor_overlays: self.show_editor_overlays,
            animate: self.animate,
            center: Some(self.center),
            trap_reveal_timer: 0,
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

fn camera_for(view_size: (i32, i32), zoom: u8) -> (Camera, IRect) {
    let zoom = zoom.clamp(1, 2);
    let z = i32::from(zoom);
    let width = view_size.0.max(1);
    let height = view_size.1.max(1);
    // Put the centre tile's diamond centre (310, 150) at the viewport centre.
    let camera_x = 310 - width / (2 * z);
    let camera_y = 150 - height / (2 * z);
    let view_w = (width + z - 1) / z + 2;
    let view_h = (height + z - 1) / z + 2;
    (
        Camera::new(camera_x, camera_y, zoom),
        IRect::new(camera_x, camera_y, view_w.max(1), view_h.max(1)),
    )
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

/// Hover tooltip text for warps, signs and NPC spawns.
pub fn hover_text(project: &Project, map: &ProjectMap, tile: (i32, i32)) -> String {
    if let Some(warp) = warp_at(map, tile) {
        let target = record_ref_key(&warp.warp.destination_map)
            .map(|key| record_display_name(project, "maps", key))
            .unwrap_or_else(|| "(none)".to_owned());
        return format!(
            "Warp to {target} ({}, {})",
            warp.warp.destination_x, warp.warp.destination_y
        );
    }
    if let Some(sign) = sign_at(map, tile) {
        let title = sign_title(sign);
        return if title.is_empty() {
            "Sign".to_owned()
        } else {
            format!("Sign: {title}")
        };
    }
    if let Some(spawn) = spawns_at(map, tile).first() {
        let npc = record_ref_key(&spawn.npc)
            .map(|key| record_display_name(project, "npcs", key))
            .unwrap_or_else(|| "(none)".to_owned());
        return format!("NPC: {npc}");
    }
    String::new()
}

/// What a tile activation (double click, Enter, F12) does.
pub fn activation_at(project: &Project, map: &ProjectMap, tile: (i32, i32)) -> Option<TileTarget> {
    if let Some(warp) = warp_at(map, tile)
        && let Some(key) = record_ref_key(&warp.warp.destination_map)
        && project.maps.contains_key(key)
    {
        return Some(TileTarget::Map {
            key: key.clone(),
            tile: (warp.warp.destination_x, warp.warp.destination_y),
        });
    }
    for spawn in spawns_at(map, tile) {
        if let Some(key) = record_ref_key(&spawn.npc)
            && project
                .tables
                .get("npcs")
                .is_some_and(|npcs| npcs.contains_key(key))
        {
            return Some(TileTarget::Npc(key.clone()));
        }
    }
    None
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
    source: &'a dyn BitmapSource,
}

impl<'a> MapSceneHooks<'a> {
    fn new(
        project: &'a Project,
        map: &'a ProjectMap,
        clock: Clock,
        animate: bool,
        show_npcs: bool,
        show_items: bool,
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
            source,
        }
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
        for &index in indices {
            let Some(item) = self.map.items.get(index) else {
                continue;
            };
            let Some((graphic, is_gold)) = item_graphic_from_ref(self.project, &item.item) else {
                continue;
            };
            let amount = i64::from(item.amount.max(1));
            scene.sprites.extend(ground_item_sprites(
                self.source,
                graphic,
                amount,
                is_gold,
                anchor,
            ));
        }
    }

    fn npcs(&mut self, tile: (i32, i32), anchor: (i32, i32), scene: &mut Scene) {
        if !self.show_npcs {
            return;
        }
        let Some(indices) = self.spawns_by_tile.get(&tile) else {
            return;
        };
        for &index in indices {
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
            scene.sprites.extend(npc_sprites(
                graphic,
                Direction::Down,
                NpcAction::Stand,
                frame,
                anchor,
                None,
                self.source,
            ));
        }
    }
}

/// Builds one map scene for `view_size` logical pixels at `zoom`.
#[allow(clippy::too_many_arguments)]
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
    zoom: u8,
) -> (Scene, Camera) {
    let (camera, view) = camera_for(view_size, zoom);
    let mut hooks =
        MapSceneHooks::new(project, map, *clock, animate, show_npcs, show_items, source);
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
    (scene, camera)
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
    let (scene, camera) = build_scene_for_map(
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
    if ui[doc.zoom1_button].is_checked() != (doc.zoom == 1) {
        ui[doc.zoom1_button].set_checked(doc.zoom == 1);
    }
    if ui[doc.zoom2_button].is_checked() != (doc.zoom == 2) {
        ui[doc.zoom2_button].set_checked(doc.zoom == 2);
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

fn update_hover(ui: &mut Ui<Msg>, doc: &mut MapDocument, map: &ProjectMap, project: &Project) {
    let tile = doc.last_pointer.map(|(x, y)| doc.tile_at_point((x, y)));
    doc.hover_tile = tile;
    let hint = tile
        .map(|tile| hover_text(project, map, tile))
        .unwrap_or_default();
    if hint != doc.last_hint {
        ui[doc.viewport].set_hint(hint.clone());
        doc.last_hint = hint;
    }
    update_status(ui, doc, project, map);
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
                    let doc = doc_key.clone();
                    move |visible| {
                        Msg::Map(MapMsg::ToggleLayer {
                            doc: doc.clone(),
                            group,
                            visible,
                        })
                    }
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
                let doc = doc_key.clone();
                move |visible| {
                    Msg::Map(MapMsg::ToggleOverlays {
                        doc: doc.clone(),
                        visible,
                    })
                }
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
                let doc = doc_key.clone();
                move |animate| {
                    Msg::Map(MapMsg::ToggleAnimate {
                        doc: doc.clone(),
                        animate,
                    })
                }
            }),
    );
    let zoom1_button = ui.add(
        toolbar,
        Button::new("1×")
            .toggle(true)
            .checked(true)
            .hint("Zoom 1x")
            .bounds(168, 26, 34, 21)
            .on_click(Msg::Map(MapMsg::SetZoom {
                doc: doc_key.clone(),
                zoom: 1,
            })),
    );
    let zoom2_button = ui.add(
        toolbar,
        Button::new("2×")
            .toggle(true)
            .checked(false)
            .hint("Zoom 2x")
            .bounds(206, 26, 34, 21)
            .on_click(Msg::Map(MapMsg::SetZoom {
                doc: doc_key.clone(),
                zoom: 2,
            })),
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

    let viewport = ui.add(
        content,
        Viewport::new(SceneViewport::new(source.clone()))
            .align(Align::Client)
            .focusable(true)
            .animate(true)
            .hint("Map view")
            .on_mouse({
                let doc = doc_key.clone();
                move |event| {
                    Some(Msg::Map(MapMsg::Mouse {
                        doc: doc.clone(),
                        event,
                    }))
                }
            })
            .on_key({
                let doc = doc_key.clone();
                move |event| {
                    let handled = matches!(
                        event.key,
                        BevelKey::Left
                            | BevelKey::Right
                            | BevelKey::Up
                            | BevelKey::Down
                            | BevelKey::Enter
                            | BevelKey::F(12)
                            | BevelKey::Char('+' | '=' | '-')
                    );
                    handled.then(|| {
                        Msg::Map(MapMsg::Key {
                            doc: doc.clone(),
                            event: event.clone(),
                        })
                    })
                }
            })
            .on_resize({
                let doc = doc_key.clone();
                move |size| {
                    Msg::Map(MapMsg::Resize {
                        doc: doc.clone(),
                        size,
                    })
                }
            })
            .on_frame({
                let doc = doc_key.clone();
                move |since| {
                    Msg::Map(MapMsg::Frame {
                        doc: doc.clone(),
                        since,
                    })
                }
            }),
    );

    let center = initial_center.unwrap_or_else(|| {
        map.map(eostudio_render::map::default_view_center)
            .unwrap_or((0, 0))
    });
    let highlight_present = highlight.is_some();
    let mut document = MapDocument {
        key: key.clone(),
        viewport,
        status,
        layer_buttons,
        overlay_button,
        animate_button,
        zoom1_button,
        zoom2_button,
        center,
        zoom: 1,
        viewport_size: (620, 300),
        layers: [true; 9],
        show_editor_overlays: true,
        show_npcs: true,
        show_items: true,
        animate: true,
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
    if highlight_present {
        document.highlight_timer = Some(ui.set_timer(
            Duration::from_millis(1200),
            Msg::Map(MapMsg::HighlightExpired {
                doc: doc_key.clone(),
                token: document.highlight_token,
            }),
        ));
    }
    if let Some(map) = map {
        prefetch_map_bitmaps(source, map);
        rebuild_scene(ui, &mut document, map, project, source);
        update_status(ui, &mut document, project, map);
    }
    sync_controls(ui, &document);
    (panel, document)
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
    doc.viewport_size = new_size;
    rebuild_scene(ui, doc, map, project, source);
    update_hover(ui, doc, map, project);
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

pub fn set_zoom(
    ui: &mut Ui<Msg>,
    doc: &mut MapDocument,
    map: &ProjectMap,
    project: &Project,
    source: &AppBitmapSource,
    zoom: u8,
) {
    let zoom = zoom.clamp(1, 2);
    if doc.zoom == zoom {
        sync_controls(ui, doc);
        return;
    }
    doc.zoom = zoom;
    sync_controls(ui, doc);
    rebuild_scene(ui, doc, map, project, source);
    update_hover(ui, doc, map, project);
}

fn pan_by(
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
    doc.center = (
        doc.center.0.saturating_add(dx),
        doc.center.1.saturating_add(dy),
    );
    rebuild_scene(ui, doc, map, project, source);
    update_hover(ui, doc, map, project);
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
            update_hover(ui, doc, map, project);
            return Some(doc.tile_at_point(point));
        }
        MouseKind::Down(MouseButton::Left) | MouseKind::Down(MouseButton::Middle) => {
            doc.drag = Some(DragState {
                start_pos: point,
                start_scroll: view_scroll_offset(doc.center),
                zoom: doc.zoom,
            });
            doc.last_pointer = Some(point);
            if matches!(event.kind, MouseKind::Down(MouseButton::Left)) {
                doc.selected_tile = Some(doc.tile_at_point(point));
            }
            update_hover(ui, doc, map, project);
        }
        MouseKind::Up(_) => {
            doc.drag = None;
        }
        MouseKind::Move => {
            doc.last_pointer = Some(point);
            if let Some(drag) = doc.drag
                && (event.buttons.left || event.buttons.middle)
            {
                let zoom = f64::from(drag.zoom.max(1));
                let dx_view = f64::from(point.0 - drag.start_pos.0) / zoom;
                let dy_view = f64::from(point.1 - drag.start_pos.1) / zoom;
                let scroll_x = f64::from(drag.start_scroll.0) + dx_view;
                let scroll_y = f64::from(drag.start_scroll.1) + dy_view;
                let cx = (-scroll_x / 64.0 - scroll_y / 32.0).round() as i32;
                let cy = (scroll_x / 64.0 - scroll_y / 32.0).round() as i32;
                if (cx, cy) != doc.center {
                    doc.center = (cx, cy);
                    rebuild_scene(ui, doc, map, project, source);
                }
            }
            update_hover(ui, doc, map, project);
        }
        MouseKind::Enter => {
            doc.last_pointer = Some(point);
            update_hover(ui, doc, map, project);
        }
        MouseKind::Leave => {
            if doc.drag.is_none() {
                doc.last_pointer = None;
                update_hover(ui, doc, map, project);
            }
        }
        MouseKind::Wheel(delta) => {
            if event.modifiers.ctrl && delta != 0 {
                let zoom = if delta > 0 { 2 } else { 1 };
                set_zoom(ui, doc, map, project, source, zoom);
            }
        }
        MouseKind::HorizontalWheel(_) => {}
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
    let plain = !event.modifiers.ctrl && !event.modifiers.alt && !event.modifiers.logo;
    if !plain {
        return None;
    }
    match event.key {
        BevelKey::Left => pan_by(ui, doc, map, project, source, -1, 1),
        BevelKey::Right => pan_by(ui, doc, map, project, source, 1, -1),
        BevelKey::Up => pan_by(ui, doc, map, project, source, -1, -1),
        BevelKey::Down => pan_by(ui, doc, map, project, source, 1, 1),
        BevelKey::Enter | BevelKey::F(12) => {
            return doc.hover_tile.or(doc.selected_tile);
        }
        BevelKey::Char('+') | BevelKey::Char('=') => set_zoom(ui, doc, map, project, source, 2),
        BevelKey::Char('-') => set_zoom(ui, doc, map, project, source, 1),
        _ => {}
    }
    None
}

/// Moves the document centre and optionally highlights the destination tile.
pub fn center_on(
    ui: &mut Ui<Msg>,
    doc: &mut MapDocument,
    map: &ProjectMap,
    project: &Project,
    source: &AppBitmapSource,
    tile: Option<(i32, i32)>,
) {
    if let Some(tile) = tile {
        doc.center = tile;
        doc.selected_tile = Some(tile);
        doc.last_pointer = None;
        set_highlight(ui, doc, Some(tile));
    }
    rebuild_scene(ui, doc, map, project, source);
    update_hover(ui, doc, map, project);
}

/// Refreshes the status bar and hover hint after programmatic changes.
pub fn refresh_hover(ui: &mut Ui<Msg>, doc: &mut MapDocument, map: &ProjectMap, project: &Project) {
    update_hover(ui, doc, map, project);
}
