//! Minimap overview dock for the map editor (M7 D32).
//!
//! The minimap is a dock pane so it behaves like the Palette, Entity List and
//! Map Properties docks: View > Minimap toggles it, it stays visible beside the
//! right-hand map docks, follows the active map and survives map tab switches.
//! It draws a sampled overview of the whole map and a bright viewport
//! rectangle; clicking or dragging centres the map view without changing zoom
//! or edit state. Redraws after edits/panning are throttled with a short
//! one-shot timer.

use std::time::{Duration, Instant};

use bevel::{
    Bevel, Canvas, Color, DockHost, DockPanel, DockSide, Handle, Key as BevelKey, KeyEvent,
    MouseButton, MouseEvent, MouseKind, Panel, Point, Rect, TimerId, Ui,
};
use eostudio_core::keys::Key;
use eostudio_core::map_model::{MapDocument, graphic_cell, map_height, map_width};
use eostudio_core::schema::Schema;
use eostudio_render::map::view_to_tile;

use crate::app::App;
use crate::map_doc::{self, MapDocument as ViewDocument};
use crate::msg::{MapMsg, Msg};

/// Stable dock panel id for the Minimap.
pub const MINIMAP_PANEL_ID: &str = "map-minimap";
/// Minimum time between minimap redraws after rapid edits/panning.
pub const REFRESH_INTERVAL: Duration = Duration::from_millis(60);
/// Accessible name of the minimap canvas.
pub const MINIMAP_ACCESSIBLE_NAME: &str = "Map Minimap";
/// Tooltip and accessible description of the minimap canvas.
pub const MINIMAP_HINT: &str =
    "Overview of the whole map; click or drag, or press the arrow keys, to move the map view";

/// Canvas geometry of the fitted map rectangle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MinimapGeometry {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    /// Map grid dimensions in tiles (header width/height + 1).
    pub cells_x: i32,
    pub cells_y: i32,
}

impl MinimapGeometry {
    /// Top-left canvas point of tile `(x, y)` (inclusive range `0..=cells-1`).
    pub fn tile_origin(self, tile: (i32, i32)) -> (i32, i32) {
        let sx = f64::from(self.width) / f64::from(self.cells_x.max(1));
        let sy = f64::from(self.height) / f64::from(self.cells_y.max(1));
        (
            self.x + (f64::from(tile.0).clamp(0.0, f64::from(self.cells_x)) * sx).round() as i32,
            self.y + (f64::from(tile.1).clamp(0.0, f64::from(self.cells_y)) * sy).round() as i32,
        )
    }

    /// Canvas rectangle covering the inclusive tile range `x0..=x1, y0..=y1`.
    pub fn tile_rect(self, x0: i32, y0: i32, x1: i32, y1: i32) -> Rect {
        let (left, top) = self.tile_origin((x0, y0));
        let (right, bottom) = self.tile_origin((x1.saturating_add(1), y1.saturating_add(1)));
        Rect::new(left, top, (right - left).max(1), (bottom - top).max(1))
    }

    /// Tile under a canvas-local point, clamped to the map's inclusive range.
    pub fn point_to_tile(self, point: Point) -> (i32, i32) {
        let sx = f64::from(self.cells_x.max(1)) / f64::from(self.width.max(1));
        let sy = f64::from(self.cells_y.max(1)) / f64::from(self.height.max(1));
        let tx =
            ((f64::from(point.x - self.x) * sx).floor() as i32).clamp(0, (self.cells_x - 1).max(0));
        let ty =
            ((f64::from(point.y - self.y) * sy).floor() as i32).clamp(0, (self.cells_y - 1).max(0));
        (tx, ty)
    }
}

/// Fits the whole map inside the canvas with a small margin, preserving aspect.
pub fn geometry(
    canvas_size: (i32, i32),
    map_width_tiles: i32,
    map_height_tiles: i32,
) -> Option<MinimapGeometry> {
    let margin = 8;
    let avail_w = canvas_size.0 - margin * 2;
    let avail_h = canvas_size.1 - margin * 2;
    if avail_w <= 0 || avail_h <= 0 || map_width_tiles <= 0 || map_height_tiles <= 0 {
        return None;
    }
    let cells_x = map_width_tiles + 1;
    let cells_y = map_height_tiles + 1;
    let scale =
        (f64::from(avail_w) / f64::from(cells_x)).min(f64::from(avail_h) / f64::from(cells_y));
    let width = ((f64::from(cells_x) * scale).floor() as i32).max(1);
    let height = ((f64::from(cells_y) * scale).floor() as i32).max(1);
    let x = (canvas_size.0 - width) / 2;
    let y = (canvas_size.1 - height) / 2;
    Some(MinimapGeometry {
        x,
        y,
        width,
        height,
        cells_x,
        cells_y,
    })
}

/// Tile under a minimap canvas point (for tests and the mouse handler).
pub fn tile_at_canvas_point(
    canvas_size: (i32, i32),
    map: &MapDocument,
    schema: &Schema,
    point: Point,
) -> Option<(i32, i32)> {
    let width = map_width(map, schema);
    let height = map_height(map, schema);
    let geometry = geometry(canvas_size, width, height)?;
    Some(geometry.point_to_tile(point))
}

/// Inclusive tile rectangle (`x0, y0, x1, y1`) visible in the map viewport,
/// clamped to the map's `0..=width` / `0..=height` range.
pub fn viewport_tile_rect(
    doc: &ViewDocument,
    map_width_tiles: i32,
    map_height_tiles: i32,
) -> (i32, i32, i32, i32) {
    let zoom = f64::from(doc.zoom.max(1));
    let world_x0 = doc.camera.0;
    let world_y0 = doc.camera.1;
    let world_x1 = world_x0 + f64::from(doc.viewport_size.0.max(1)) * 100.0 / zoom;
    let world_y1 = world_y0 + f64::from(doc.viewport_size.1.max(1)) * 100.0 / zoom;
    let corners = [
        (world_x0, world_y0),
        (world_x1, world_y0),
        (world_x0, world_y1),
        (world_x1, world_y1),
    ];
    let mut min_x = i32::MAX;
    let mut min_y = i32::MAX;
    let mut max_x = i32::MIN;
    let mut max_y = i32::MIN;
    for (cx, cy) in corners {
        let tile = view_to_tile((0, 0), (cx.floor() as i32, cy.floor() as i32));
        min_x = min_x.min(tile.0);
        min_y = min_y.min(tile.1);
        max_x = max_x.max(tile.0);
        max_y = max_y.max(tile.1);
    }
    min_x = min_x.clamp(0, map_width_tiles.max(0));
    min_y = min_y.clamp(0, map_height_tiles.max(0));
    max_x = max_x.clamp(min_x, map_width_tiles.max(0));
    max_y = max_y.clamp(min_y, map_height_tiles.max(0));
    (min_x, min_y, max_x, max_y)
}

/// Canvas rectangle of the map viewport for an existing map document.
pub fn viewport_rect(
    canvas_size: (i32, i32),
    map_width_tiles: i32,
    map_height_tiles: i32,
    doc: &ViewDocument,
) -> Option<Rect> {
    let geometry = geometry(canvas_size, map_width_tiles, map_height_tiles)?;
    let (x0, y0, x1, y1) = viewport_tile_rect(doc, map_width_tiles, map_height_tiles);
    Some(geometry.tile_rect(x0, y0, x1, y1))
}

/// State and widgets of the Minimap dock.
#[derive(Debug)]
pub struct MinimapDock {
    pub panel: Handle<DockPanel>,
    pub canvas: Handle<Canvas<Msg>>,
    pub size: (i32, i32),
    pub map_key: Option<Key>,
    pub last_draw: Option<Instant>,
    pub last_signature: Option<MinimapSignature>,
    pub pending_signature: Option<MinimapSignature>,
    pub timer: Option<TimerId>,
    /// Number of completed draws (tests and timing).
    pub draw_count: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MinimapSignature {
    pub map_key: Key,
    pub revision: u64,
    pub camera: (u64, u64),
    pub zoom: u16,
    pub viewport_size: (i32, i32),
}

/// Builds the Minimap dock pane in the right-hand map column.
pub fn build_dock(ui: &mut Ui<Msg>, dock: Handle<DockHost<Msg>>, map_key: &Key) -> MinimapDock {
    let body = Panel::new().bevel_outer(Bevel::None);
    let (panel, body) = ui.dock_tool(
        dock,
        DockPanel::new("Minimap")
            .id(MINIMAP_PANEL_ID)
            .hint("Map overview with the current view area")
            .closable(false),
        DockSide::Right,
        body,
    );
    let canvas = ui.add(
        body,
        Canvas::new()
            .align(bevel::Align::Client)
            .color(Color::rgb(0x181c20))
            .focusable(true)
            .accessible_name(MINIMAP_ACCESSIBLE_NAME)
            .hint(MINIMAP_HINT)
            .on_mouse(|event| Some(Msg::Map(MapMsg::MinimapMouse { event })))
            .on_key(|event| {
                event.pressed.then(|| {
                    Msg::Map(MapMsg::MinimapKey {
                        event: event.clone(),
                    })
                })
            })
            .on_resize(|size| Msg::Map(MapMsg::MinimapResize { size })),
    );
    MinimapDock {
        panel,
        canvas,
        size: (260, 200),
        map_key: Some(map_key.clone()),
        last_draw: None,
        last_signature: None,
        pending_signature: None,
        timer: None,
        draw_count: 0,
    }
}

/// Signature of everything the minimap depends on.
pub fn signature(
    map_key: &Key,
    revision: u64,
    map: &MapDocument,
    schema: &Schema,
    doc: &ViewDocument,
) -> MinimapSignature {
    let _ = (map, schema);
    MinimapSignature {
        map_key: map_key.clone(),
        revision,
        camera: (doc.camera.0.to_bits(), doc.camera.1.to_bits()),
        zoom: doc.zoom,
        viewport_size: doc.viewport_size,
    }
}

fn ground_key(schema: &Schema) -> Option<&str> {
    schema
        .map
        .as_ref()
        .and_then(|map| map.graphic_layers.first())
        .map(|layer| layer.key.as_str())
}

fn tile_color(map: &MapDocument, schema: &Schema, tile: (i32, i32)) -> Option<Color> {
    if map_doc::warp_at(map, schema, tile).is_some() {
        return Some(Color::rgb(0x4a7cdc));
    }
    if map_doc::spec_at(map, schema, tile).is_some() {
        return Some(Color::rgb(0xc88a32));
    }
    let key = ground_key(schema)?;
    let value = graphic_cell(map, key, tile.0, tile.1)?;
    if value <= 0 {
        return None;
    }
    const PALETTE: [[u8; 3]; 8] = [
        [0x3c, 0x6b, 0x3a],
        [0x4a, 0x78, 0x42],
        [0x5a, 0x6e, 0x46],
        [0x60, 0x7c, 0x58],
        [0x4c, 0x64, 0x54],
        [0x6a, 0x76, 0x50],
        [0x45, 0x5c, 0x6c],
        [0x58, 0x52, 0x44],
    ];
    let index = (value.unsigned_abs() as usize) % PALETTE.len();
    Some(Color::new(
        PALETTE[index][0],
        PALETTE[index][1],
        PALETTE[index][2],
        255,
    ))
}

/// Draws the minimap for one map view.
pub fn draw(
    ui: &mut Ui<Msg>,
    dock: &mut MinimapDock,
    map_key: &Key,
    map: &MapDocument,
    schema: &Schema,
    doc: &ViewDocument,
    revision: u64,
) {
    let size = dock.size;
    let width = map_width(map, schema);
    let height = map_height(map, schema);
    let geometry = geometry(size, width, height);
    let viewport = viewport_rect(size, width, height, doc);
    let map_cells = (width + 1, height + 1);
    ui[dock.canvas].draw(|d| {
        d.fill_rect(
            Rect::new(0, 0, size.0.max(1), size.1.max(1)),
            Color::rgb(0x181c20),
        );
        let Some(geometry) = geometry else {
            return;
        };
        d.fill_rect(
            Rect::new(geometry.x, geometry.y, geometry.width, geometry.height),
            Color::rgb(0x242a30),
        );
        let step = ((map_cells.0.max(map_cells.1) as f64) / 140.0)
            .ceil()
            .max(1.0) as i32;
        let mut y = 0;
        while y <= height {
            let mut x = 0;
            while x <= width {
                if let Some(color) = tile_color(map, schema, (x, y)) {
                    let (left, top) = geometry.tile_origin((x, y));
                    let (right, bottom) = geometry
                        .tile_origin(((x + step).min(width + 1), (y + step).min(height + 1)));
                    d.fill_rect(
                        Rect::new(left, top, (right - left).max(1), (bottom - top).max(1)),
                        color,
                    );
                }
                x += step;
            }
            y += step;
        }
        if let Some(view) = viewport {
            d.frame_rect(view, Color::rgb(0xffffff));
            d.frame_rect(
                Rect::new(
                    view.x + 1,
                    view.y + 1,
                    (view.width - 2).max(1),
                    (view.height - 2).max(1),
                ),
                Color::rgb(0x20a0ff),
            );
        }
    });
    dock.last_signature = Some(signature(map_key, revision, map, schema, doc));
    dock.pending_signature = None;
    dock.last_draw = Some(Instant::now());
    dock.draw_count += 1;
}

/// Ensures the dock has a pending redraw, throttled to [`REFRESH_INTERVAL`].
pub fn request_refresh(
    ui: &mut Ui<Msg>,
    dock: &mut MinimapDock,
    map_key: &Key,
    map: &MapDocument,
    schema: &Schema,
    doc: &ViewDocument,
    revision: u64,
) {
    let sig = signature(map_key, revision, map, schema, doc);
    if dock.last_signature.as_ref() == Some(&sig)
        || (dock.pending_signature.as_ref() == Some(&sig) && dock.timer.is_some())
    {
        return;
    }
    let now = Instant::now();
    let due = dock
        .last_draw
        .is_none_or(|last| now.duration_since(last) >= REFRESH_INTERVAL);
    if due {
        draw(ui, dock, map_key, map, schema, doc, revision);
    } else {
        dock.pending_signature = Some(sig);
        if dock.timer.is_none() {
            let elapsed = dock
                .last_draw
                .map(|last| now.duration_since(last))
                .unwrap_or(REFRESH_INTERVAL);
            let remaining = REFRESH_INTERVAL
                .saturating_sub(elapsed)
                .max(Duration::from_millis(1));
            dock.timer = Some(ui.set_timer(remaining, Msg::Map(MapMsg::MinimapTick)));
        }
    }
}

/// Handles click/drag on the minimap canvas: centres the map view on the tile
/// under the pointer.
pub fn handle_mouse(app: &mut App, ui: &mut Ui<Msg>, event: MouseEvent) {
    let navigate = match event.kind {
        MouseKind::Down(MouseButton::Left) => true,
        MouseKind::Move => event.buttons.left,
        _ => false,
    };
    if !navigate {
        return;
    }
    let Some(size) = app.minimap_dock.as_ref().map(|dock| dock.size) else {
        return;
    };
    let Some(map_key) = app.current_map_key(ui) else {
        return;
    };
    let tile = {
        let Some(open) = app.open.as_ref() else {
            return;
        };
        let Some(schema) = open.project.map_schema() else {
            return;
        };
        let Some(map) = open.project.map_documents.get(&map_key) else {
            return;
        };
        tile_at_canvas_point(size, map, schema, event.position)
    };
    if let Some(tile) = tile {
        center_on_tile(app, ui, &map_key, tile);
    }
}

/// Handles keyboard navigation on the minimap canvas: arrow keys move the map
/// view one tile at a time without changing zoom.
pub fn handle_key(app: &mut App, ui: &mut Ui<Msg>, event: &KeyEvent) {
    if !event.pressed {
        return;
    }
    let delta = match event.key {
        BevelKey::Left => (-1, 0),
        BevelKey::Right => (1, 0),
        BevelKey::Up => (0, -1),
        BevelKey::Down => (0, 1),
        _ => return,
    };
    let Some(map_key) = app.current_map_key(ui) else {
        return;
    };
    let Some(center) = app
        .documents
        .iter()
        .find(|document| document.key == crate::documents::DocKey::Map(map_key.clone()))
        .and_then(|document| document.map.as_ref())
        .map(|doc| doc.center)
    else {
        return;
    };
    let bounds = {
        let Some(open) = app.open.as_ref() else {
            return;
        };
        let Some(schema) = open.project.map_schema() else {
            return;
        };
        let Some(map) = open.project.map_documents.get(&map_key) else {
            return;
        };
        (map_width(map, schema), map_height(map, schema))
    };
    let tile = (
        (center.0 + delta.0).clamp(0, bounds.0),
        (center.1 + delta.1).clamp(0, bounds.1),
    );
    center_on_tile(app, ui, &map_key, tile);
}

fn center_on_tile(app: &mut App, ui: &mut Ui<Msg>, map_key: &Key, tile: (i32, i32)) {
    let Some(index) = app
        .documents
        .iter()
        .position(|document| document.key == crate::documents::DocKey::Map(map_key.clone()))
    else {
        return;
    };
    let Some(open) = app.open.as_ref() else {
        return;
    };
    let Some(map) = open.project.map_documents.get(map_key) else {
        return;
    };
    let Some(source) = app.bitmaps.as_ref() else {
        return;
    };
    if let Some(doc) = app.documents[index].map.as_mut() {
        map_doc::center_view(ui, doc, map, &open.project, source, tile);
    }
}
