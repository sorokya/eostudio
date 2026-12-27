//! Minimap overview dock for the map editor (M7 D32, plan 3 "Seeing").
//!
//! The minimap is a dock pane so it behaves like the Palette, Entity List and
//! Map Properties docks. It draws an isometric (diamond) overview of the whole
//! map using the average colour of each tile's ground bitmap (including the
//! map's fill tile), plus the current view frame. The map base image is rebuilt
//! only when the map content or canvas size changes, so panning redraws only
//! the cached image and its moving view frame.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use bevel::{
    Bevel, Canvas, Color, DockHost, DockPanel, DockSide, Handle, Image, Key as BevelKey, KeyEvent,
    MouseButton, MouseEvent, MouseKind, Panel, Point, Rect, TimerId, Ui,
};
use eostudio_core::keys::Key;
use eostudio_core::map_model::{GraphicLayer, MapDocument, layer_fill_tile, map_height, map_width};
use eostudio_core::schema::{GraphicLayerDef, Schema};
#[cfg(test)]
use eostudio_render::BitmapSource;
use eostudio_render::map::view_to_tile;
use eostudio_render::{BitmapRef, Rgba8};

use crate::app::App;
use crate::bitmap_source::AppBitmapSource;
use crate::map_doc::{self, MapDocument as ViewDocument};
use crate::msg::{MapMsg, Msg};

/// Stable dock panel id for the Minimap.
pub const MINIMAP_PANEL_ID: &str = "map-minimap";
/// Minimum time between minimap base-image redraws after rapid edits.
pub const REFRESH_INTERVAL: Duration = Duration::from_millis(60);
/// Retry interval while ground bitmap colours are still decoding.
pub const COLOR_RETRY_INTERVAL: Duration = Duration::from_millis(20);
/// Base-image chunks stay small enough to pack into bevel's shared image atlas.
const CHUNK_WIDTH: i32 = 64;
const CHUNK_HEIGHT: i32 = 32;
/// Accessible name of the minimap canvas.
pub const MINIMAP_ACCESSIBLE_NAME: &str = "Map Minimap";
/// Tooltip and accessible description of the minimap canvas.
pub const MINIMAP_HINT: &str =
    "Overview of the whole map; click or drag, or press the arrow keys, to move the map view";

/// Canvas geometry of the fitted isometric (diamond) map bounding box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MinimapGeometry {
    pub x: i32,
    pub y: i32,
    /// Bounding-box width of the whole map diamond.
    pub width: i32,
    /// Bounding-box height of the whole map diamond.
    pub height: i32,
    /// Map grid dimensions in tiles (header width/height + 1).
    pub cells_x: i32,
    pub cells_y: i32,
}

impl MinimapGeometry {
    fn units(self) -> f64 {
        f64::from(self.cells_x + self.cells_y).max(1.0)
    }

    fn half_step(self) -> (f64, f64) {
        let units = self.units();
        (
            f64::from(self.width) / units,
            f64::from(self.height) / units,
        )
    }

    /// Top-left canvas point of tile `(x, y)`'s isometric diamond (tests).
    #[cfg(test)]
    pub fn tile_origin(self, tile: (i32, i32)) -> (i32, i32) {
        let (dx, dy) = self.half_step();
        let x =
            f64::from(self.x) + f64::from(tile.0 - tile.1 + self.cells_y.saturating_sub(1)) * dx;
        let y = f64::from(self.y) + f64::from(tile.0 + tile.1) * dy;
        (x.round() as i32, y.round() as i32)
    }

    /// Canvas rectangle covering the projected tile range `x0..=x1, y0..=y1`.
    pub fn tile_rect(self, x0: i32, y0: i32, x1: i32, y1: i32) -> Rect {
        let (dx, dy) = self.half_step();
        let left = f64::from(self.x) + f64::from(x0 - y1 + self.cells_y.saturating_sub(1)) * dx;
        let right =
            f64::from(self.x) + f64::from(x1 - y0 + self.cells_y.saturating_sub(1) + 2) * dx;
        let top = f64::from(self.y) + f64::from(x0 + y0) * dy;
        let bottom = f64::from(self.y) + f64::from(x1 + y1 + 2) * dy;
        let left = left.floor() as i32;
        let top = top.floor() as i32;
        let right = right.ceil() as i32;
        let bottom = bottom.ceil() as i32;
        Rect::new(left, top, (right - left).max(1), (bottom - top).max(1))
    }

    /// Tile under a canvas-local point, clamped to the map's inclusive range.
    pub fn point_to_tile(self, point: Point) -> (i32, i32) {
        let (dx, dy) = self.half_step();
        if dx <= 0.0 || dy <= 0.0 {
            return (0, 0);
        }
        let x_unit = (f64::from(point.x)
            - f64::from(self.x)
            - f64::from(self.cells_y.saturating_sub(1)) * dx)
            / dx;
        let y_unit = (f64::from(point.y) - f64::from(self.y)) / dy;
        let tx = ((x_unit + y_unit - 1.0) / 2.0).floor() as i32;
        let ty = ((y_unit - x_unit + 1.0) / 2.0).floor() as i32;
        (
            tx.clamp(0, (self.cells_x - 1).max(0)),
            ty.clamp(0, (self.cells_y - 1).max(0)),
        )
    }
}

/// Fits the whole isometric map diamond inside the canvas with a small margin.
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
    let units = f64::from(cells_x + cells_y).max(1.0);
    let scale = (f64::from(avail_w) / (32.0 * units)).min(f64::from(avail_h) / (16.0 * units));
    let width = ((32.0 * units * scale).floor() as i32).max(1);
    let height = ((16.0 * units * scale).floor() as i32).max(1);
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

fn average_rgba_color(image: &Rgba8) -> Option<[u8; 3]> {
    let mut sum = [0u64; 3];
    let mut count = 0u64;
    for pixel in image.pixels.as_chunks::<4>().0 {
        if pixel[3] == 0 {
            continue;
        }
        if pixel[0] == 0 && pixel[1] == 0 && pixel[2] == 0 {
            continue;
        }
        sum[0] += u64::from(pixel[0]);
        sum[1] += u64::from(pixel[1]);
        sum[2] += u64::from(pixel[2]);
        count += 1;
    }
    if count == 0 {
        return None;
    }
    Some([
        ((sum[0] + count / 2) / count) as u8,
        ((sum[1] + count / 2) / count) as u8,
        ((sum[2] + count / 2) / count) as u8,
    ])
}

/// Average opaque/non-keyed RGB colour of one tile bitmap (waits for decode;
/// used by tests and callers outside the live minimap draw).
#[cfg(test)]
pub fn average_bitmap_color(
    source: &dyn BitmapSource,
    gfx_file: &str,
    resource: u32,
) -> Option<[u8; 3]> {
    let gfx = gfx_file.strip_prefix("gfx")?.parse::<u16>().ok()?;
    let image = source.pixels(BitmapRef::new(gfx, resource))?;
    average_rgba_color(&image)
}

/// Peeks at a decoded tile bitmap without blocking: `None` when it is still
/// decoding, `Some(None)` when it is absent and `Some(Some(rgb))` when ready.
fn average_bitmap_color_cached(
    source: &AppBitmapSource,
    gfx_file: &str,
    resource: u32,
) -> Option<Option<[u8; 3]>> {
    let gfx = gfx_file.strip_prefix("gfx")?.parse::<u16>().ok()?;
    source
        .cached_pixels(BitmapRef::new(gfx, resource))
        .map(|image| image.and_then(|image| average_rgba_color(&image)))
}

/// Average colour of the tile's effective ground graphic, including the map's
/// fill tile. Explicit blank Ground tiles (stored 0) stay background-coloured.
#[cfg(test)]
pub fn tile_color(
    map: &MapDocument,
    schema: &Schema,
    tile: (i32, i32),
    source: &dyn BitmapSource,
    colors: &mut HashMap<(String, u32), Option<[u8; 3]>>,
) -> Option<Color> {
    let def = schema.map.as_ref()?.graphic_layers.first()?;
    let value = eostudio_core::map_model::graphic_cell(map, &def.key, tile.0, tile.1)
        .unwrap_or_else(|| layer_fill_tile(map, def));
    if value <= 0 {
        return None;
    }
    let resource = value
        .checked_add(def.resource_offset)
        .and_then(|resource| u32::try_from(resource).ok())?;
    let key = (def.gfx.clone(), resource);
    let color = if let Some(cached) = colors.get(&key) {
        *cached
    } else {
        let computed = average_bitmap_color(source, &def.gfx, resource);
        colors.insert(key, computed);
        computed
    }?;
    Some(Color::new(color[0], color[1], color[2], 255))
}

fn explicit_ground_graphic(layer: &GraphicLayer, x: i32, y: i32) -> Option<i32> {
    let row_index = layer.rows.binary_search_by_key(&y, |row| row.y).ok()?;
    let row = layer.rows.get(row_index)?;
    let tile_index = row.tiles.binary_search_by_key(&x, |tile| tile.x).ok()?;
    row.tiles.get(tile_index).map(|tile| tile.graphic)
}

fn color_for_ground_value(
    value: i32,
    def: &GraphicLayerDef,
    source: &AppBitmapSource,
    colors: &mut HashMap<(String, u32), Option<[u8; 3]>>,
    pending: &mut std::collections::HashSet<(String, u32)>,
) -> Option<Color> {
    if value <= 0 {
        return None;
    }
    let resource = value
        .checked_add(def.resource_offset)
        .and_then(|resource| u32::try_from(resource).ok())?;
    let key = (def.gfx.clone(), resource);
    if let Some(cached) = colors.get(&key) {
        return cached.map(|color| Color::new(color[0], color[1], color[2], 255));
    }
    if pending.contains(&key) {
        return None;
    }
    match average_bitmap_color_cached(source, &def.gfx, resource) {
        Some(computed) => {
            let color = computed.map(|color| Color::new(color[0], color[1], color[2], 255));
            colors.insert(key, computed);
            color
        }
        None => {
            if let Some(gfx) = def
                .gfx
                .strip_prefix("gfx")
                .and_then(|g| g.parse::<u16>().ok())
            {
                source.prefetch([BitmapRef::new(gfx, resource)]);
            }
            pending.insert(key);
            None
        }
    }
}

/// Key of the cached minimap base image: map, revision and canvas size.
type MinimapBaseCacheKey = (Key, u64, (i32, i32));
/// Packed base-image chunks with their canvas offsets.
type MinimapBaseChunks = Vec<(Point, Image)>;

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
    /// Whether some ground colours are still decoding in the background.
    pub pending_colors: bool,
    colors: HashMap<(String, u32), Option<[u8; 3]>>,
    base_cache: Option<(MinimapBaseCacheKey, MinimapBaseChunks)>,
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
        pending_colors: false,
        colors: HashMap::new(),
        base_cache: None,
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

fn sample_base_pixels(
    map: &MapDocument,
    schema: &Schema,
    size: (i32, i32),
    source: &AppBitmapSource,
    colors: &mut HashMap<(String, u32), Option<[u8; 3]>>,
) -> (Vec<u8>, Option<MinimapGeometry>, bool) {
    let width = size.0.max(1);
    let height = size.1.max(1);
    let mut buffer = vec![0u8; (width as usize) * (height as usize) * 4];
    for pixel in buffer.as_chunks_mut::<4>().0 {
        pixel[..4].copy_from_slice(&[0x18, 0x1c, 0x20, 255]);
    }
    let map_w = map_width(map, schema);
    let map_h = map_height(map, schema);
    let geometry = geometry(size, map_w, map_h);
    let mut pending = std::collections::HashSet::new();
    if let Some(geometry) = geometry
        && let Some(def) = schema
            .map
            .as_ref()
            .and_then(|map_schema| map_schema.graphic_layers.first())
    {
        let (dx, dy) = geometry.half_step();
        if dx > 0.0 && dy > 0.0 {
            let fill = layer_fill_tile(map, def);
            let layer = map.graphic_layers.get(&def.key);
            let max_x = map_w.max(0);
            let max_y = map_h.max(0);
            let set_pixel = |buffer: &mut [u8], x: i32, y: i32, color: Color| {
                if x < 0 || y < 0 || x >= width || y >= height {
                    return;
                }
                let at = ((y as usize) * (width as usize) + x as usize) * 4;
                buffer[at] = color.r;
                buffer[at + 1] = color.g;
                buffer[at + 2] = color.b;
                buffer[at + 3] = 255;
            };
            let mut tile_colors: HashMap<(i32, i32), Option<Color>> = HashMap::new();
            for py in 0..height {
                let v = (f64::from(py) - f64::from(geometry.y)) / dy;
                let b = v - 1.0;
                for px in 0..width {
                    let u = (f64::from(px) - f64::from(geometry.x)) / dx;
                    let a = u - f64::from(geometry.cells_y);
                    // Inverse of the tile-centre projection: round the
                    // continuous tile coordinates to the diamond containing
                    // this canvas pixel.
                    let tx = ((a + b) * 0.5 + 0.5).floor() as i32;
                    let ty = ((b - a) * 0.5 + 0.5).floor() as i32;
                    if tx < 0 || ty < 0 || tx > max_x || ty > max_y {
                        continue;
                    }
                    let color = if let Some(cached) = tile_colors.get(&(tx, ty)) {
                        *cached
                    } else {
                        let value = layer
                            .and_then(|layer| explicit_ground_graphic(layer, tx, ty))
                            .unwrap_or(fill);
                        let color =
                            color_for_ground_value(value, def, source, colors, &mut pending);
                        tile_colors.insert((tx, ty), color);
                        color
                    };
                    if let Some(color) = color {
                        set_pixel(&mut buffer, px, py, color);
                    }
                }
            }
        }
    }
    let pending = !pending.is_empty();
    (buffer, geometry, pending)
}

fn build_base_image(
    map: &MapDocument,
    schema: &Schema,
    size: (i32, i32),
    source: &AppBitmapSource,
    colors: &mut HashMap<(String, u32), Option<[u8; 3]>>,
) -> Option<(MinimapBaseChunks, bool)> {
    let (buffer, _geometry, pending) = sample_base_pixels(map, schema, size, source, colors);
    let width = size.0.max(1);
    let height = size.1.max(1);
    let mut chunks = Vec::new();
    for top in (0..height).step_by(CHUNK_HEIGHT as usize) {
        let chunk_height = CHUNK_HEIGHT.min(height - top);
        for left in (0..width).step_by(CHUNK_WIDTH as usize) {
            let chunk_width = CHUNK_WIDTH.min(width - left);
            let mut rgba = Vec::with_capacity((chunk_width * chunk_height * 4) as usize);
            for row in 0..chunk_height {
                let start = (((top + row) * width + left) * 4) as usize;
                let end = start + (chunk_width * 4) as usize;
                rgba.extend_from_slice(&buffer[start..end]);
            }
            let image = Image::from_rgba(
                u32::try_from(chunk_width).ok()?,
                u32::try_from(chunk_height).ok()?,
                rgba,
            )
            .ok()?;
            chunks.push((Point::new(left, top), image));
        }
    }
    Some((chunks, pending))
}
/// Draws the minimap for one map view, reusing the cached base image when the
/// map content and canvas size are unchanged (so panning only moves the frame).
#[allow(clippy::too_many_arguments)]
pub fn draw(
    ui: &mut Ui<Msg>,
    dock: &mut MinimapDock,
    map_key: &Key,
    map: &MapDocument,
    schema: &Schema,
    doc: &ViewDocument,
    revision: u64,
    source: &AppBitmapSource,
) {
    let size = (dock.size.0.max(1), dock.size.1.max(1));
    let width = map_width(map, schema);
    let height = map_height(map, schema);
    let base_key = (map_key.clone(), revision, size);
    let chunks = match &dock.base_cache {
        Some((key, chunks)) if *key == base_key && !dock.pending_colors => chunks.clone(),
        _ => {
            let Some((chunks, pending)) =
                build_base_image(map, schema, size, source, &mut dock.colors)
            else {
                return;
            };
            dock.pending_colors = pending;
            dock.base_cache = Some((base_key, chunks.clone()));
            if pending {
                if dock.timer.is_none() {
                    dock.timer =
                        Some(ui.set_timer(COLOR_RETRY_INTERVAL, Msg::Map(MapMsg::MinimapTick)));
                }
            } else if let Some(timer) = dock.timer.take() {
                ui.kill_timer(timer);
            }
            chunks
        }
    };
    let viewport = viewport_rect(size, width, height, doc);
    ui[dock.canvas].draw(move |d| {
        for (at, image) in &chunks {
            d.image(*at, image);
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

/// Ensures the dock has a pending redraw. A pan/zoom frame-only change redraws
/// immediately from the cached base image; map content changes are throttled.
#[allow(clippy::too_many_arguments)]
pub fn request_refresh(
    ui: &mut Ui<Msg>,
    dock: &mut MinimapDock,
    map_key: &Key,
    map: &MapDocument,
    schema: &Schema,
    doc: &ViewDocument,
    revision: u64,
    source: &AppBitmapSource,
) {
    let sig = signature(map_key, revision, map, schema, doc);
    if !dock.pending_colors
        && (dock.last_signature.as_ref() == Some(&sig)
            || (dock.pending_signature.as_ref() == Some(&sig) && dock.timer.is_some()))
    {
        return;
    }
    let base_key = (
        map_key.clone(),
        revision,
        (dock.size.0.max(1), dock.size.1.max(1)),
    );
    let frame_only = !dock.pending_colors
        && dock
            .base_cache
            .as_ref()
            .is_some_and(|(key, _)| *key == base_key);
    if frame_only {
        draw(ui, dock, map_key, map, schema, doc, revision, source);
        return;
    }
    let now = Instant::now();
    let due = dock.pending_colors
        || dock
            .last_draw
            .is_none_or(|last| now.duration_since(last) >= REFRESH_INTERVAL);
    if due {
        draw(ui, dock, map_key, map, schema, doc, revision, source);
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

/// Pixel buffer and geometry for minimap coverage tests.
#[cfg(test)]
pub(crate) fn base_pixels_for_test(
    map: &MapDocument,
    schema: &Schema,
    size: (i32, i32),
    source: &AppBitmapSource,
    colors: &mut HashMap<(String, u32), Option<[u8; 3]>>,
) -> (Vec<u8>, Option<MinimapGeometry>, bool) {
    sample_base_pixels(map, schema, size, source, colors)
}

/// Times one cold base-image build for the minimap perf test.
#[cfg(test)]
pub(crate) fn timed_base_image_build(
    map: &MapDocument,
    schema: &Schema,
    size: (i32, i32),
    source: &AppBitmapSource,
) -> (f64, bool) {
    let mut colors = HashMap::new();
    let started = Instant::now();
    let result = build_base_image(map, schema, size, source, &mut colors);
    let ms = started.elapsed().as_secs_f64() * 1000.0;
    (ms, result.is_some_and(|(_, pending)| pending))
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
