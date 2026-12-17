//! Right-hand Palette/Properties dock that follows the active schema layer
//! (M7 D25): graphic layer tile palette with a dense thumbnail grid, grid
//! layer enum value tile grid (spec glyphs with hover names), and entity layer form generated
//! from the layer's schema fields (stack layers get a compact entry list with
//! Add/Remove).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use bevel::{
    Align, Bevel, Button, Canvas, CheckBox, ColorRole, ComboBox, ComboStyle, DockHost, DockPanel,
    DockSide, Drawing, Edit, Handle, Image, ImageList, Label, LinkLabel, ListItem, ListView,
    ListViewStyle, Panel, Point, Rect, ScrollBox, SpinEdit, Ui,
};

use eostudio_core::edit::FieldPath;
use eostudio_core::keys::Key;
use eostudio_core::map_model::sign_text;
use eostudio_core::project::Project;
use eostudio_core::record::{Record, RefValue, Value};
use eostudio_core::schema::{
    EntityLayerDef, Field, FieldPresentation, FieldRef, FieldType, GraphicLayerDef, GridLayerDef,
    Role, Schema,
};
use eostudio_render::map::spec_marker_ref;
use eostudio_render::{BitmapRef, BitmapSource};

use crate::app::App;
use crate::bitmap_source::AppBitmapSource;
use crate::documents::DocKey;
use crate::editor::ref_field::PickerValueKind;
use crate::map_edit::layers::LayerId;
use crate::map_edit::properties::{
    door_state, lookup_choices, presentation_help, presentation_label,
};
use crate::map_edit::{EditState, MapEditMsg, record_value_path};
use crate::msg::{MapMsg, Msg};
use eostudio::thumbs::{ThumbKey, ThumbService, ThumbSize};

/// Stable dock panel id for Palette / Properties.
pub const PALETTE_PANEL_ID: &str = "map-palette";
/// Default width of the right-hand Palette/Properties column.
pub const PALETTE_WIDTH: i32 = 280;
/// One tile cell in the dense palette grid.
const TILE_CELL: i32 = 36;
/// Width of the palette canvas (fits seven cells beside the scroll bar).
const GRID_WIDTH: i32 = PALETTE_WIDTH - 22;
/// Padding around palette grid thumbnails.
const GRID_PAD: i32 = 1;

/// A build key deciding when the dynamic palette content must be rebuilt.
#[derive(Debug, Clone, PartialEq, Eq)]
struct BuildKey {
    layer: LayerId,
    stamp_len: usize,
    stamp_selected: usize,
}

#[derive(Debug)]
struct GraphicGridState {
    /// `(stored graphic, resource id)` entries in palette order.
    rows: Vec<(i32, u32)>,
    /// Static 32×32 thumbnails by stored graphic id.
    thumbs: HashMap<i32, Image>,
    /// Generated animation frame thumbnails by `(stored graphic, frame)`.
    frames: HashMap<(i32, u8), Image>,
    frame: u8,
    animation_frames: u8,
    animated: bool,
    hover_hint: String,
}

impl PaletteUi {
    /// Number of entries in the active tile palette (tests).
    #[cfg(test)]
    pub fn tile_count(&self) -> usize {
        self.graphic_entries.len().max(self.grid_entries.len())
    }

    /// Number of animation frame thumbnails currently cached (tests).
    #[cfg(test)]
    pub fn animated_frame_count(&self) -> usize {
        self.grid
            .as_ref()
            .map(|grid| {
                grid.lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .frames
                    .len()
            })
            .unwrap_or(0)
    }
}

impl GraphicGridState {
    fn image(&self, graphic: i32) -> Option<&Image> {
        if self.animated && self.animation_frames > 1 {
            let frame = self.frame % self.animation_frames;
            if let Some(image) = self.frames.get(&(graphic, frame)) {
                return Some(image);
            }
        }
        self.thumbs.get(&graphic)
    }
}

#[derive(Debug)]
struct StampRow {
    caption: String,
    icon_key: Option<ThumbKey>,
    fallback_image: usize,
}

#[derive(Debug)]
pub struct PaletteUi {
    pub panel: Handle<DockPanel>,
    pub body: Handle<Panel>,
    pub map_key: Option<Key>,
    pub content: Option<Handle<Panel>>,
    pub list: Option<Handle<ListView<Msg>>>,
    pub canvas: Option<Handle<Canvas<Msg>>>,
    pub scroll: Option<Handle<ScrollBox>>,
    pub ref_links: HashMap<String, Handle<LinkLabel<Msg>>>,
    /// Generated stamp field widgets by path (forms and tests).
    pub stamp_combos: HashMap<String, Handle<ComboBox<Msg>>>,
    pub stamp_checks: HashMap<String, Handle<CheckBox<Msg>>>,
    pub stamp_ints: HashMap<String, Handle<SpinEdit<Msg>>>,
    pub stamp_texts: HashMap<String, Handle<Edit<Msg>>>,
    /// Lookup row values and captions by field path; row 0 is `(none)`.
    pub stamp_lookup_values: HashMap<String, Vec<Option<i64>>>,
    pub stamp_lookup_labels: HashMap<String, Vec<String>>,
    /// Coordinate picker button for a stamp coordinate triple, when present.
    pub stamp_coord_pick: Option<Handle<Button<Msg>>>,
    build_key: Option<BuildKey>,
    grid: Option<Arc<Mutex<GraphicGridState>>>,
    grid_selected: i32,
    grid_layer: Option<String>,
    stamp_rows: Vec<StampRow>,
    images: ImageList,
    thumb_indices: HashMap<ThumbKey, usize>,
    gfx_file: Option<String>,
    graphic_entries: Vec<(i32, u32)>,
    grid_entries: Vec<(i32, String)>,
}

/// Stored graphic values in a graphic layer's palette (resource ids above the
/// layer's offset, mapped to stored graphic numbers).
pub fn graphic_palette_graphics(project: &Project, layer: &GraphicLayerDef) -> Vec<i32> {
    let mut values: Vec<i32> = project
        .gfx_ids(&layer.gfx)
        .into_iter()
        .filter_map(|id| {
            let graphic = i64::from(id) - i64::from(layer.resource_offset);
            (graphic >= 1)
                .then_some(graphic)
                .and_then(|v| i32::try_from(v).ok())
        })
        .collect();
    values.sort_unstable();
    values.dedup();
    values
}

/// Builds the right-hand Palette / Properties dock panel (empty until refreshed).
pub fn build_dock(
    ui: &mut Ui<Msg>,
    dock: Handle<DockHost<Msg>>,
    _doc_key: &DocKey,
    _edit: &EditState,
) -> PaletteUi {
    let body = Panel::new().bevel_outer(Bevel::None);
    let (panel, body) = ui.dock_tool(
        dock,
        DockPanel::new("Palette / Properties")
            .id(PALETTE_PANEL_ID)
            .closable(false),
        DockSide::Right,
        body,
    );
    PaletteUi {
        panel,
        body,
        map_key: match _doc_key {
            DocKey::Map(key) => Some(key.clone()),
            _ => None,
        },
        content: None,
        list: None,
        canvas: None,
        scroll: None,
        ref_links: HashMap::new(),
        stamp_combos: HashMap::new(),
        stamp_checks: HashMap::new(),
        stamp_ints: HashMap::new(),
        stamp_texts: HashMap::new(),
        stamp_lookup_values: HashMap::new(),
        stamp_lookup_labels: HashMap::new(),
        stamp_coord_pick: None,
        build_key: None,
        grid: None,
        grid_selected: 0,
        grid_layer: None,
        stamp_rows: Vec::new(),
        images: ImageList::new(16, 16),
        thumb_indices: HashMap::new(),
        gfx_file: None,
        graphic_entries: Vec::new(),
        grid_entries: Vec::new(),
    }
}

/// Refreshes the active layer's palette/properties content. `force` rebuilds
/// even when the layer and stack list are unchanged (for example after an eye
/// dropper pick or a reference pick).
#[allow(clippy::too_many_arguments)]
pub fn refresh(
    ui: &mut Ui<Msg>,
    palette: &mut PaletteUi,
    doc_key: &DocKey,
    edit: &EditState,
    clock: &eostudio_render::Clock,
    schema: &Schema,
    project: &Project,
    source: &AppBitmapSource,
    thumbs: Option<&ThumbService>,
    force: bool,
) {
    let active = edit.active_layer.clone();
    let stamp_info = match &active {
        LayerId::Entity(key) => edit
            .stamp(key)
            .map(|stamp| (stamp.records.len(), stamp.selected))
            .unwrap_or((0, 0)),
        _ => (0, 0),
    };
    let key = BuildKey {
        layer: active.clone(),
        stamp_len: stamp_info.0,
        stamp_selected: stamp_info.1,
    };
    let needs_rebuild = force || palette.build_key.as_ref() != Some(&key);
    if needs_rebuild {
        rebuild_content(
            ui, palette, doc_key, edit, clock, schema, project, source, thumbs,
        );
        palette.build_key = Some(key);
        // A freshly shown entity form starts at its first field, never at a
        // stale offset from a taller form that was scrolled down.
        if matches!(active, LayerId::Entity(_))
            && let Some(scroll) = palette.scroll
        {
            ui[scroll].scroll_to(Point::new(0, 0));
        }
    } else {
        refresh_dynamic(ui, palette, edit, &active, clock, schema, source);
    }
}

fn new_content(ui: &mut Ui<Msg>, palette: &mut PaletteUi) -> Handle<Panel> {
    if let Some(old) = palette.content.take() {
        ui.remove(old);
    }
    palette.list = None;
    palette.canvas = None;
    palette.scroll = None;
    palette.ref_links.clear();
    palette.stamp_combos.clear();
    palette.stamp_checks.clear();
    palette.stamp_ints.clear();
    palette.stamp_texts.clear();
    palette.stamp_lookup_values.clear();
    palette.stamp_lookup_labels.clear();
    palette.stamp_coord_pick = None;
    palette.grid = None;
    palette.stamp_rows.clear();
    palette.images = ImageList::new(16, 16);
    palette.thumb_indices.clear();
    palette.gfx_file = None;
    palette.graphic_entries.clear();
    palette.grid_entries.clear();
    palette.grid_layer = None;
    let content = ui.add(
        palette.body,
        Panel::new()
            .bevel_outer(Bevel::None)
            .align(Align::Client)
            .bounds(0, 0, 0, 0),
    );
    palette.content = Some(content);
    content
}

fn content_heading(ui: &mut Ui<Msg>, content: Handle<Panel>, caption: &str) {
    let heading = ui.add(
        content,
        Panel::new()
            .bevel_outer(Bevel::None)
            .align(Align::Top)
            .bounds(0, 0, 0, 22),
    );
    ui.add(
        heading,
        Label::new(caption)
            .show_accel_char(false)
            .bold(true)
            .bounds(6, 4, PALETTE_WIDTH - 12, 14),
    );
}

#[allow(clippy::too_many_arguments)]
fn rebuild_content(
    ui: &mut Ui<Msg>,
    palette: &mut PaletteUi,
    doc_key: &DocKey,
    edit: &EditState,
    clock: &eostudio_render::Clock,
    schema: &Schema,
    project: &Project,
    source: &AppBitmapSource,
    thumbs: Option<&ThumbService>,
) {
    let content = new_content(ui, palette);
    match &edit.active_layer {
        LayerId::Graphic(key) => {
            let Some(def) = schema.graphic_layer(key).cloned() else {
                content_heading(ui, content, "Graphic layer");
                return;
            };
            build_graphic_palette(
                ui, palette, content, doc_key, &def, edit, clock, project, thumbs,
            );
        }
        LayerId::Grid(key) => {
            let Some(def) = schema.grid_layer(key).cloned() else {
                content_heading(ui, content, "Grid layer");
                return;
            };
            content_heading(ui, content, &def.label);
            build_grid_palette(ui, palette, content, doc_key, &def, edit, schema, source);
        }
        LayerId::Entity(key) => {
            let Some(def) = schema.entity_layer(key).cloned() else {
                content_heading(ui, content, "Entity layer");
                return;
            };
            content_heading(ui, content, &def.label);
            build_entity_palette(
                ui, palette, content, doc_key, &def, edit, schema, project, thumbs,
            );
        }
    }
}

fn graphic_frame(def: &GraphicLayerDef, clock: &eostudio_render::Clock) -> u8 {
    if def.animation == eostudio_core::schema::AnimationRule::Wall {
        clock.map_wall_frame()
    } else {
        clock.map_tile_frame()
    }
}

fn graphic_frame_thumbnail(
    source: &AppBitmapSource,
    def: &GraphicLayerDef,
    resource: u32,
    frame: u8,
) -> Option<Image> {
    let gfx = def.gfx.strip_prefix("gfx")?.parse::<u16>().ok()?;
    let bitmap = BitmapRef::new(gfx, resource);
    let (width, height) = source.size(bitmap)?;
    if def.animation == eostudio_core::schema::AnimationRule::None
        || width <= def.animation_threshold
        || def.animation_frames <= 1
    {
        return None;
    }
    let frames = u32::from(def.animation_frames);
    let frame_width = width / frames;
    if frame_width == 0 {
        return None;
    }
    let frame = u32::from(frame % def.animation_frames);
    crate::gfx_preview::bitmap_thumbnail(
        source,
        bitmap,
        Some((frame_width * frame, 0, frame_width, height)),
        Some(32),
    )
}

fn grid_columns() -> usize {
    ((GRID_WIDTH - 2 * GRID_PAD) / TILE_CELL).max(1) as usize
}

fn grid_canvas_height(rows: usize) -> i32 {
    let columns = grid_columns();
    let bands = rows.div_ceil(columns).max(1);
    bands as i32 * TILE_CELL + 2 * GRID_PAD
}

fn draw_graphic_canvas(ui: &mut Ui<Msg>, palette: &PaletteUi) {
    let (Some(canvas), Some(grid)) = (palette.canvas, palette.grid.clone()) else {
        return;
    };
    let state = grid.lock().unwrap_or_else(|error| error.into_inner());
    let selected = palette.grid_selected;
    let rows: Vec<(i32, Option<Image>)> = state
        .rows
        .iter()
        .map(|(graphic, _)| (*graphic, state.image(*graphic).cloned()))
        .collect();
    let columns = grid_columns();
    let width = GRID_WIDTH;
    let height = grid_canvas_height(state.rows.len());
    let white = bevel::Color::rgb(0xffffff);
    let gold = bevel::Color::rgb(0xe8b020);
    let pale = bevel::Color::rgb(0xfff2b8);
    ui[canvas].draw(move |d: &mut Drawing| {
        d.fill_rect(Rect::new(0, 0, width, height), white);
        for (index, (graphic, image)) in rows.iter().enumerate() {
            let col = (index % columns) as i32;
            let row = (index / columns) as i32;
            let x = GRID_PAD + col * TILE_CELL;
            let y = GRID_PAD + row * TILE_CELL;
            let cell = Rect::new(x + 1, y + 1, TILE_CELL - 2, TILE_CELL - 2);
            let is_selected = *graphic == selected;
            if is_selected {
                d.fill_rect(cell, pale);
            }
            if let Some(image) = image {
                let w = image.width() as i32;
                let h = image.height() as i32;
                let left = cell.x + (cell.width - w) / 2;
                let top = cell.y + (cell.height - h) / 2;
                d.image(Point::new(left, top), image);
            }
            if is_selected {
                d.frame_rect(cell, gold);
                d.frame_rect(cell.inset(1), gold);
            }
        }
    });
}
#[allow(clippy::too_many_arguments)]
fn build_graphic_palette(
    ui: &mut Ui<Msg>,
    palette: &mut PaletteUi,
    content: Handle<Panel>,
    doc_key: &DocKey,
    def: &GraphicLayerDef,
    edit: &EditState,
    clock: &eostudio_render::Clock,
    project: &Project,
    thumbs: Option<&ThumbService>,
) {
    let graphics = graphic_palette_graphics(project, def);
    palette.graphic_entries = graphics
        .iter()
        .map(|graphic| {
            let resource = i64::from(*graphic) + i64::from(def.resource_offset);
            let resource = u32::try_from(resource).unwrap_or(0);
            (*graphic, resource)
        })
        .collect();
    let selected = edit.graphic_selected(&def.key);
    palette.grid_selected = selected;
    palette.grid_layer = Some(def.key.clone());
    palette.gfx_file = Some(def.gfx.clone());
    let animation_frames = if def.animation == eostudio_core::schema::AnimationRule::None {
        0
    } else {
        def.animation_frames
    };
    let rows = palette.graphic_entries.clone();
    let grid = Arc::new(Mutex::new(GraphicGridState {
        rows: rows.clone(),
        thumbs: HashMap::new(),
        frames: HashMap::new(),
        frame: graphic_frame(def, clock),
        animation_frames,
        animated: animation_frames > 1,
        hover_hint: String::new(),
    }));

    let scroll = ui.add(
        content,
        ScrollBox::new().align(Align::Client).bounds(0, 0, 0, 0),
    );
    let grid_for_mouse = grid.clone();
    let canvas = ui.add(
        scroll,
        Canvas::new()
            .bounds(0, 0, GRID_WIDTH, grid_canvas_height(rows.len()))
            .on_mouse({
                let doc = doc_key.clone();
                let layer = def.key.clone();
                move |event| {
                    let state = grid_for_mouse
                        .lock()
                        .unwrap_or_else(|error| error.into_inner());
                    let columns = grid_columns();
                    match event.kind {
                        bevel::MouseKind::Down(bevel::MouseButton::Left) => {
                            let x = event.position.x - GRID_PAD;
                            let y = event.position.y - GRID_PAD;
                            if x < 0 || y < 0 {
                                return None;
                            }
                            let col = (x / TILE_CELL) as usize;
                            let row = (y / TILE_CELL) as usize;
                            if col >= columns {
                                return None;
                            }
                            let index = row * columns + col;
                            let graphic = state.rows.get(index).map(|(graphic, _)| *graphic)?;
                            Some(Msg::Map(MapMsg::Edit {
                                doc: doc.clone(),
                                edit: MapEditMsg::SelectGraphicTile {
                                    layer: layer.clone(),
                                    graphic,
                                },
                            }))
                        }
                        bevel::MouseKind::Wheel(lines) => Some(Msg::Map(MapMsg::Edit {
                            doc: doc.clone(),
                            edit: MapEditMsg::ScrollPalette {
                                layer: layer.clone(),
                                delta: lines * TILE_CELL * 2,
                            },
                        })),
                        bevel::MouseKind::WheelPixels { y, .. } => Some(Msg::Map(MapMsg::Edit {
                            doc: doc.clone(),
                            edit: MapEditMsg::ScrollPalette {
                                layer: layer.clone(),
                                delta: y.round() as i32,
                            },
                        })),
                        _ => None,
                    }
                }
            }),
    );
    palette.grid = Some(grid.clone());
    palette.canvas = Some(canvas);
    palette.scroll = Some(scroll);

    // Seed images from the thumbnail cache and request missing ones.
    if let Some(thumbs) = thumbs {
        let mut state = grid.lock().unwrap_or_else(|error| error.into_inner());
        for &(graphic, resource) in &palette.graphic_entries {
            let key = ThumbKey::new(def.gfx.clone(), resource, ThumbSize::Large32);
            let image = thumbs.get(&key).or_else(|| thumbs.request(key.clone()));
            if let Some(image) = image {
                state.thumbs.insert(graphic, image);
            }
        }
    }
    draw_graphic_canvas(ui, palette);
    ensure_selected_visible(ui, palette);
}

fn ensure_selected_visible(ui: &mut Ui<Msg>, palette: &PaletteUi) {
    let (Some(scroll), Some(grid)) = (palette.scroll, palette.grid.as_ref()) else {
        return;
    };
    let (rows, selected_index) = {
        let state = grid.lock().unwrap_or_else(|error| error.into_inner());
        let index = state
            .rows
            .iter()
            .position(|(value, _)| *value == palette.grid_selected);
        (state.rows.len(), index)
    };
    let columns = grid_columns();
    if let Some(index) = selected_index
        && index < rows
    {
        let band = (index / columns) as i32;
        let y = band * TILE_CELL;
        let height = ui.widget_rect(scroll).map_or(200, |rect| rect.height);
        let position = ui[scroll].position();
        let top = position.y;
        let bottom = top + height;
        let target = if y < top {
            y
        } else if y + TILE_CELL > bottom {
            y + TILE_CELL - height
        } else {
            position.y
        };
        if target != position.y {
            ui[scroll].scroll_to(Point::new(0, target.max(0)));
        }
    }
}

/// Scrolls the graphic palette by `delta` logical pixels (wheel / touchpad).
pub fn scroll_palette(ui: &mut Ui<Msg>, palette: &mut PaletteUi, layer: &str, delta: i32) {
    if palette.grid_layer.as_deref() != Some(layer) {
        return;
    }
    let Some(scroll) = palette.scroll else {
        return;
    };
    let position = ui[scroll].position();
    ui[scroll].scroll_to(Point::new(0, (position.y - delta).max(0)));
}

fn palette_cell_index(point: bevel::Point) -> Option<usize> {
    let x = point.x - GRID_PAD;
    let y = point.y - GRID_PAD;
    if x < 0 || y < 0 {
        return None;
    }
    let columns = grid_columns();
    let col = (x / TILE_CELL) as usize;
    let row = (y / TILE_CELL) as usize;
    (col < columns).then_some(row * columns + col)
}

#[allow(clippy::too_many_arguments)]
fn build_grid_palette(
    ui: &mut Ui<Msg>,
    palette: &mut PaletteUi,
    content: Handle<Panel>,
    doc_key: &DocKey,
    def: &GridLayerDef,
    edit: &EditState,
    schema: &Schema,
    source: &AppBitmapSource,
) {
    let Some(definition) = schema.enum_def(&def.enum_name) else {
        content_heading(ui, content, &def.label);
        return;
    };
    let mut entries: Vec<(i32, String)> = Vec::new();
    let mut rows_values: Vec<(i32, u32)> = Vec::new();
    let mut thumbs: HashMap<i32, Image> = HashMap::new();
    let mut labels: HashMap<i32, String> = HashMap::new();
    let mut variants: Vec<(&String, i64)> = definition
        .values
        .iter()
        .map(|(variant, number)| (variant, *number))
        .collect();
    variants.sort_by_key(|(_, number)| *number);
    for (variant, number) in variants {
        let Ok(value) = i32::try_from(number) else {
            continue;
        };
        let label = definition
            .attr(variant, "label")
            .and_then(|value| value.as_str())
            .map(str::to_owned)
            .unwrap_or_else(|| variant.replace('_', " "));
        if let Some(image) =
            crate::gfx_preview::bitmap_thumbnail(source, spec_marker_ref(value), None, Some(32))
        {
            thumbs.insert(value, image);
        }
        entries.push((value, label.clone()));
        labels.insert(value, label);
        rows_values.push((value, 0));
    }
    palette.grid_entries = entries;
    let selected = edit.grid_selected(&def.key);
    palette.grid_selected = selected;
    palette.grid_layer = Some(def.key.clone());
    palette.gfx_file = None;
    let rows = rows_values.clone();
    let grid = Arc::new(Mutex::new(GraphicGridState {
        rows: rows_values,
        thumbs,
        frames: HashMap::new(),
        frame: 0,
        animation_frames: 0,
        animated: false,
        hover_hint: String::new(),
    }));
    let scroll = ui.add(
        content,
        ScrollBox::new().align(Align::Client).bounds(0, 0, 0, 0),
    );
    let grid_for_mouse = grid.clone();
    let canvas = ui.add(
        scroll,
        Canvas::new()
            .bounds(0, 0, GRID_WIDTH, grid_canvas_height(rows.len()))
            .on_mouse({
                let doc = doc_key.clone();
                let layer = def.key.clone();
                move |event| {
                    let mut state = grid_for_mouse
                        .lock()
                        .unwrap_or_else(|error| error.into_inner());
                    match event.kind {
                        bevel::MouseKind::Down(bevel::MouseButton::Left) => {
                            let index = palette_cell_index(event.position)?;
                            let value = state.rows.get(index).map(|(value, _)| *value)?;
                            Some(Msg::Map(MapMsg::Edit {
                                doc: doc.clone(),
                                edit: MapEditMsg::SelectGridValue {
                                    layer: layer.clone(),
                                    value,
                                },
                            }))
                        }
                        bevel::MouseKind::Move | bevel::MouseKind::Enter => {
                            let hint = palette_cell_index(event.position)
                                .and_then(|index| state.rows.get(index))
                                .and_then(|(value, _)| labels.get(value))
                                .cloned()
                                .unwrap_or_default();
                            if state.hover_hint == hint {
                                return None;
                            }
                            state.hover_hint = hint.clone();
                            Some(Msg::Map(MapMsg::PaletteHint { hint }))
                        }
                        bevel::MouseKind::Leave => {
                            if state.hover_hint.is_empty() {
                                return None;
                            }
                            state.hover_hint.clear();
                            Some(Msg::Map(MapMsg::PaletteHint {
                                hint: String::new(),
                            }))
                        }
                        bevel::MouseKind::Wheel(lines) => Some(Msg::Map(MapMsg::Edit {
                            doc: doc.clone(),
                            edit: MapEditMsg::ScrollPalette {
                                layer: layer.clone(),
                                delta: lines * TILE_CELL * 2,
                            },
                        })),
                        bevel::MouseKind::WheelPixels { y, .. } => Some(Msg::Map(MapMsg::Edit {
                            doc: doc.clone(),
                            edit: MapEditMsg::ScrollPalette {
                                layer: layer.clone(),
                                delta: y.round() as i32,
                            },
                        })),
                        _ => None,
                    }
                }
            }),
    );
    palette.grid = Some(grid.clone());
    palette.canvas = Some(canvas);
    palette.scroll = Some(scroll);
    draw_graphic_canvas(ui, palette);
    ensure_selected_visible(ui, palette);
}

#[allow(clippy::too_many_arguments)]
fn build_entity_palette(
    ui: &mut Ui<Msg>,
    palette: &mut PaletteUi,
    content: Handle<Panel>,
    doc_key: &DocKey,
    def: &EntityLayerDef,
    edit: &EditState,
    schema: &Schema,
    project: &Project,
    thumbs: Option<&ThumbService>,
) {
    let Some(stamp) = edit.stamp(&def.key) else {
        return;
    };
    let selected_index = stamp.selected.min(stamp.records.len().saturating_sub(1));
    if def.stack {
        let list_panel = ui.add(
            content,
            Panel::new()
                .bevel_outer(Bevel::None)
                .align(Align::Top)
                .bounds(0, 0, 0, 78),
        );
        let rows_records = stamp.records.clone();
        let mut images = ImageList::new(16, 16);
        let mut table_fallbacks: HashMap<String, usize> = HashMap::new();
        let mut stamp_rows = Vec::with_capacity(rows_records.len());
        for (index, record) in rows_records.iter().enumerate() {
            let (caption, icon_key, table) = stamp_entry(def, record, project, index);
            let fallback_image = *table_fallbacks
                .entry(table.clone())
                .or_insert_with(|| images.push(eostudio::table_icons::table_icon(&table)));
            if let Some(key) = &icon_key
                && !palette.thumb_indices.contains_key(key)
                && let Some(thumbs) = thumbs
                && let Some(image) = thumbs.get(key).or_else(|| thumbs.request(key.clone()))
            {
                let image_index = images.push(image);
                palette.thumb_indices.insert(key.clone(), image_index);
            }
            stamp_rows.push(StampRow {
                caption,
                icon_key,
                fallback_image,
            });
        }
        palette.images = images;
        palette.stamp_rows = stamp_rows;
        let list = ui.add(
            list_panel,
            ListView::new()
                .style(ListViewStyle::List)
                .show_header(false)
                .images(palette.images.clone())
                .bounds(8, 2, PALETTE_WIDTH - 16, 48)
                .on_change({
                    let doc = doc_key.clone();
                    let layer = def.key.clone();
                    move |row| {
                        Msg::Map(MapMsg::Edit {
                            doc: doc.clone(),
                            edit: MapEditMsg::SelectStamp {
                                layer: layer.clone(),
                                index: row.unwrap_or(0),
                            },
                        })
                    }
                }),
        );
        ui[list].set_items(stamp_list_items(palette));
        ui[list].set_images(palette.images.clone());
        ui[list].select(Some(selected_index));
        palette.list = Some(list);
        let add_caption = add_caption(def);
        ui.add(
            list_panel,
            Button::new(add_caption.as_str())
                .hint("Add another entry to this stack")
                .bounds(8, 54, 92, 20)
                .on_click({
                    let doc = doc_key.clone();
                    let layer = def.key.clone();
                    Msg::Map(MapMsg::Edit {
                        doc,
                        edit: MapEditMsg::AddStampRecord { layer },
                    })
                }),
        );
        ui.add(
            list_panel,
            Button::new("Remove")
                .hint("Remove the selected entry")
                .bounds(104, 54, 76, 20)
                .on_click({
                    let doc = doc_key.clone();
                    let layer = def.key.clone();
                    Msg::Map(MapMsg::Edit {
                        doc,
                        edit: MapEditMsg::RemoveStampRecord {
                            layer,
                            index: selected_index,
                        },
                    })
                }),
        );
    }
    let Some(record) = stamp.selected_record() else {
        return;
    };
    if def.role.as_deref() == Some("sign") {
        build_sign_form(ui, palette, content, doc_key, def, record);
        return;
    }
    let scroll = ui.add(
        content,
        ScrollBox::new()
            .align(Align::Client)
            .bounds(0, 0, PALETTE_WIDTH, 0),
    );
    palette.scroll = Some(scroll);
    let mut fields = Vec::new();
    collect_stamp_fields(&def.fields, "", "", record, &mut fields, true);
    let form_width = PALETTE_WIDTH - 24;
    let total_rows: i32 = fields
        .iter()
        .map(|stamp_field| {
            let presentation = stamp_field.field.presentation_for(record);
            let mut rows = 1;
            if presentation.widget.as_deref() == Some("door") {
                rows += 1;
            }
            if stamp_field.coord.is_some() {
                rows += 1;
            }
            rows
        })
        .sum();
    let height = 4 + total_rows * 24;
    let form = ui.add(
        scroll,
        Panel::new()
            .bevel_outer(Bevel::None)
            .bounds(0, 0, form_width, height.max(48)),
    );
    let mut y = 4;
    for stamp_field in fields {
        let presentation = stamp_field.field.presentation_for(record);
        let label_text = format!("{}:", stamp_field.label);
        ui.add(
            form,
            Label::new(label_text.as_str())
                .show_accel_char(false)
                .hint(presentation_help(&presentation))
                .bounds(6, y + 3, 98, 14),
        );
        let value = record_value_path(record, &stamp_field.path).cloned();
        let extra = build_stamp_field(
            ui,
            palette,
            form,
            doc_key,
            def,
            &stamp_field,
            &presentation,
            value.as_ref(),
            y,
            schema,
            project,
        );
        y += 24 * (1 + extra);
    }
}

fn add_caption(def: &EntityLayerDef) -> String {
    let label = def.label.trim();
    if label.to_ascii_lowercase().starts_with("npc") {
        "+ Add NPC".to_owned()
    } else if label.to_ascii_lowercase().contains("item") {
        "+ Add item".to_owned()
    } else {
        "+ Add".to_owned()
    }
}

fn stamp_list_items(palette: &PaletteUi) -> Vec<ListItem> {
    palette
        .stamp_rows
        .iter()
        .map(|row| {
            let image = row
                .icon_key
                .as_ref()
                .and_then(|key| palette.thumb_indices.get(key).copied())
                .unwrap_or(row.fallback_image);
            ListItem::new(row.caption.clone()).image(image)
        })
        .collect()
}

/// Returns the stamp entry's caption (the referenced record's name, or
/// `(no NPC)`-style placeholder), its icon thumbnail key and the table whose
/// generic icon is the fallback.
fn stamp_entry(
    def: &EntityLayerDef,
    record: &Record,
    project: &Project,
    index: usize,
) -> (String, Option<ThumbKey>, String) {
    for field in &def.fields {
        let Some(FieldRef::Table(table)) = &field.reference else {
            continue;
        };
        let label = field
            .hints
            .label
            .clone()
            .unwrap_or_else(|| humanize(&field.name));
        let key = match record.get(&field.name) {
            Some(Value::Ref(RefValue::Key(key))) => Some(key.clone()),
            Some(Value::Ref(RefValue::Dangling(id))) => {
                return (format!("(missing #{id})"), None, table.clone());
            }
            Some(Value::Int(number)) if *number > 0 => project
                .lock
                .table(table)
                .and_then(|lock| lock.key_of(*number as u32))
                .cloned(),
            _ => None,
        };
        let Some(key) = key else {
            return (format!("(no {label})"), None, table.clone());
        };
        let name = crate::map_doc::record_display_name(project, table, &key);
        let caption = if name.is_empty() {
            format!("(no {label})")
        } else {
            name
        };
        let icon_key = project
            .tables
            .get(table)
            .and_then(|records| records.get(&key))
            .and_then(|record| eostudio::thumbs::record_icon(project, table, record));
        return (caption, icon_key, table.clone());
    }
    (format!("{} {}", def.label, index + 1), None, String::new())
}

struct StampCoord {
    map_path: String,
    x_path: String,
    y_path: String,
    x_bounds: (i64, i64),
    y_bounds: (i64, i64),
}

struct StampField {
    label: String,
    path: String,
    field: Field,
    coord: Option<StampCoord>,
}

fn int_field_bounds(field: &Field) -> (i64, i64) {
    match &field.ty {
        FieldType::Int { min, max } => (*min, *max),
        _ => (0, 64008),
    }
}

fn collect_stamp_fields(
    fields: &[Field],
    label_prefix: &str,
    path_prefix: &str,
    record: &Record,
    out: &mut Vec<StampField>,
    top_level: bool,
) {
    for field in fields {
        if field.reserved || !field.applies_to(record) {
            continue;
        }
        let presentation = field.presentation_for(record);
        if top_level
            && presentation
                .roles
                .iter()
                .any(|role| matches!(role, Role::CoordX(_) | Role::CoordY(_)))
        {
            continue;
        }
        let label = presentation_label(field, &presentation);
        let full_label = if label_prefix.is_empty() {
            label
        } else {
            format!("{label_prefix} {label}")
        };
        let path = if path_prefix.is_empty() {
            field.name.clone()
        } else {
            format!("{path_prefix}.{}", field.name)
        };
        if let FieldType::Struct(subfields) = &field.ty {
            let full_path_prefix = if path_prefix.is_empty() {
                field.name.clone()
            } else {
                format!("{path_prefix}.{}", field.name)
            };
            collect_stamp_fields(
                subfields,
                &full_label,
                &full_path_prefix,
                record,
                out,
                false,
            );
            continue;
        }
        if matches!(field.ty, FieldType::List { .. }) {
            continue;
        }
        let coord = presentation.roles.iter().find_map(|role| {
            let Role::CoordMap(group) = role else {
                return None;
            };
            let x_field = fields.iter().find(|candidate| {
                candidate
                    .roles_for(record)
                    .iter()
                    .any(|role| matches!(role, Role::CoordX(candidate_group) if candidate_group == group))
            })?;
            let y_field = fields.iter().find(|candidate| {
                candidate
                    .roles_for(record)
                    .iter()
                    .any(|role| matches!(role, Role::CoordY(candidate_group) if candidate_group == group))
            })?;
            let sub_path = |name: &str| {
                if path_prefix.is_empty() {
                    name.to_owned()
                } else {
                    format!("{path_prefix}.{name}")
                }
            };
            Some(StampCoord {
                map_path: path.clone(),
                x_path: sub_path(&x_field.name),
                y_path: sub_path(&y_field.name),
                x_bounds: int_field_bounds(x_field),
                y_bounds: int_field_bounds(y_field),
            })
        });
        out.push(StampField {
            label: full_label,
            path,
            field: field.clone(),
            coord,
        });
    }
}

fn humanize(name: &str) -> String {
    let mut out = String::new();
    for (index, part) in name.split('_').enumerate() {
        if index > 0 {
            out.push(' ');
        }
        let mut chars = part.chars();
        if let Some(first) = chars.next() {
            out.extend(first.to_uppercase());
            out.extend(chars);
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn build_sign_form(
    ui: &mut Ui<Msg>,
    palette: &mut PaletteUi,
    content: Handle<Panel>,
    doc_key: &DocKey,
    def: &EntityLayerDef,
    record: &Record,
) {
    let text = sign_text(record);
    // Content sits under the 24-px section heading; keep the form controls in
    // a scrollable body so taller sign forms (or a shorter pane) stay reachable.
    let scroll = ui.add(
        content,
        ScrollBox::new()
            .align(Align::Client)
            .bounds(0, 0, PALETTE_WIDTH, 0),
    );
    palette.scroll = Some(scroll);
    let form_width = PALETTE_WIDTH - 24;
    let form = ui.add(
        scroll,
        Panel::new()
            .bevel_outer(Bevel::None)
            .bounds(0, 0, form_width, 224),
    );
    ui.add(
        form,
        Label::new("Title:")
            .show_accel_char(false)
            .bounds(6, 4, 240, 14),
    );
    ui.add(
        form,
        Edit::new(text.title)
            .on_change({
                let doc = doc_key.clone();
                let layer = def.key.clone();
                move |text| {
                    Msg::Map(MapMsg::Edit {
                        doc: doc.clone(),
                        edit: MapEditMsg::StampSignTitle {
                            layer: layer.clone(),
                            text,
                        },
                    })
                }
            })
            .bounds(6, 20, form_width - 12, 21),
    );
    ui.add(
        form,
        Label::new("Message:")
            .show_accel_char(false)
            .bounds(6, 48, 240, 14),
    );
    ui.add(
        form,
        bevel::Memo::new(text.message)
            .word_wrap(true)
            .scroll_bars(bevel::ScrollBars::Vertical)
            .on_change({
                let doc = doc_key.clone();
                let layer = def.key.clone();
                move |text| {
                    Msg::Map(MapMsg::Edit {
                        doc: doc.clone(),
                        edit: MapEditMsg::StampSignMessage {
                            layer: layer.clone(),
                            text,
                        },
                    })
                }
            })
            .bounds(6, 64, form_width - 12, 152),
    );
}

#[allow(clippy::too_many_arguments)]
fn build_stamp_field(
    ui: &mut Ui<Msg>,
    palette: &mut PaletteUi,
    form: Handle<Panel>,
    doc_key: &DocKey,
    def: &EntityLayerDef,
    stamp_field: &StampField,
    presentation: &FieldPresentation,
    value: Option<&Value>,
    y: i32,
    schema: &Schema,
    project: &Project,
) -> i32 {
    let x = 108;
    let width = PALETTE_WIDTH - 24 - x - 6;
    let path = stamp_field.path.clone();
    let field = &stamp_field.field;
    let help = presentation_help(presentation);
    let table_ref = match &presentation.reference {
        Some(FieldRef::Table(table)) => Some(table.clone()),
        _ => None,
    };
    if let Some(table) = table_ref {
        let current = value;
        let (caption, broken) = match current {
            Some(Value::Ref(RefValue::Key(key))) => (
                crate::map_doc::record_display_name(project, table.as_str(), key),
                false,
            ),
            Some(Value::Ref(RefValue::Dangling(id))) => (format!("#{id}"), true),
            Some(Value::Int(number)) if *number > 0 => {
                let key = project
                    .lock
                    .table(&table)
                    .and_then(|lock| lock.key_of(*number as u32));
                match key {
                    Some(key) => (
                        crate::map_doc::record_display_name(project, table.as_str(), key),
                        false,
                    ),
                    None => (format!("#{number}"), true),
                }
            }
            _ => ("(none)".to_owned(), false),
        };
        let mut link = LinkLabel::new(caption)
            .image(eostudio::table_icons::table_icon(&table))
            .hint(help.clone())
            .bounds(x, y + 2, width - 24, 16)
            .on_click({
                let doc = doc_key.clone();
                let layer = def.key.clone();
                let path = path.clone();
                let table = table.clone();
                Msg::Map(MapMsg::Edit {
                    doc,
                    edit: MapEditMsg::StampRefPick {
                        layer,
                        path,
                        table,
                        filter: None,
                    },
                })
            });
        if broken {
            link = link.text_color(ColorRole::ErrorText);
        }
        let link = ui.add(form, link);
        palette
            .ref_links
            .insert(format!("{}|{}", def.key, path), link);
        ui.add(
            form,
            Button::new("")
                .image(crate::art::drop_arrow())
                .hint("Choose a record")
                .bounds(x + width - 22, y, 22, 21)
                .on_click({
                    let doc = doc_key.clone();
                    let layer = def.key.clone();
                    let path = path.clone();
                    let table = table.clone();
                    Msg::Map(MapMsg::Edit {
                        doc,
                        edit: MapEditMsg::StampRefPick {
                            layer,
                            path,
                            table,
                            filter: None,
                        },
                    })
                }),
        );
        if let Some(coord) = &stamp_field.coord {
            let pick = ui.add(
                form,
                Button::new("Pick on map\u{2026}")
                    .hint("Choose the destination map, X and Y on the map")
                    .bounds(x, y + 24, width, 21)
                    .on_click({
                        let doc = doc_key.clone();
                        let layer = def.key.clone();
                        let map_path = coord.map_path.clone();
                        let x_path = coord.x_path.clone();
                        let y_path = coord.y_path.clone();
                        let x_bounds = coord.x_bounds;
                        let y_bounds = coord.y_bounds;
                        Msg::Map(MapMsg::Edit {
                            doc,
                            edit: MapEditMsg::StampPickCoord {
                                layer,
                                map_path,
                                x_path,
                                y_path,
                                x_bounds,
                                y_bounds,
                            },
                        })
                    }),
            );
            palette.stamp_coord_pick = Some(pick);
            return 1;
        }
        return 0;
    }
    if presentation.widget.as_deref() == Some("door") {
        let raw = match value {
            Some(Value::Int(number)) => i32::try_from(*number).unwrap_or(0),
            _ => 0,
        };
        let (checked, current_key) = door_state(raw);
        let check = ui.add(
            form,
            CheckBox::new("")
                .checked(checked)
                .hint(help.clone())
                .bounds(x, y + 2, width, 17)
                .on_change({
                    let doc = doc_key.clone();
                    let layer = def.key.clone();
                    let path = path.clone();
                    move |checked| {
                        Msg::Map(MapMsg::Edit {
                            doc: doc.clone(),
                            edit: MapEditMsg::StampDoorState {
                                layer: layer.clone(),
                                path: path.clone(),
                                checked,
                            },
                        })
                    }
                }),
        );
        palette.stamp_checks.insert(path.clone(), check);
        ui.add(
            form,
            Label::new("Key:")
                .show_accel_char(false)
                .bounds(6, y + 24 + 3, 98, 14),
        );
        if let Some(lookup) = &presentation.lookup {
            let entries = lookup_choices(project, lookup);
            let mut items = vec!["(none)".to_owned()];
            let mut values: Vec<Option<i64>> = vec![None];
            for entry in entries {
                items.push(entry.label);
                values.push(Some(entry.value));
            }
            let selected = current_key
                .and_then(|key| values.iter().position(|value| *value == Some(key)))
                .unwrap_or(0);
            let combo_values = values.clone();
            let combo_items = items.clone();
            let combo = ui.add(
                form,
                ComboBox::new()
                    .style(ComboStyle::DropDownList)
                    .items(items)
                    .selected(selected)
                    .hint(help.clone())
                    .bounds(x, y + 24, width, 21)
                    .on_change({
                        let doc = doc_key.clone();
                        let layer = def.key.clone();
                        let path = path.clone();
                        move |row| {
                            let key = row.and_then(|row| combo_values.get(row).copied().flatten());
                            Msg::Map(MapMsg::Edit {
                                doc: doc.clone(),
                                edit: MapEditMsg::StampDoorKey {
                                    layer: layer.clone(),
                                    path: path.clone(),
                                    key,
                                },
                            })
                        }
                    }),
            );
            palette.stamp_combos.insert(path.clone(), combo);
            palette.stamp_lookup_values.insert(path.clone(), values);
            palette
                .stamp_lookup_labels
                .insert(path.clone(), combo_items);
        }
        return 1;
    }
    if let Some(lookup) = &presentation.lookup {
        let entries = lookup_choices(project, lookup);
        let mut items = vec!["(none)".to_owned()];
        let mut values: Vec<Option<i64>> = vec![None];
        for entry in entries {
            items.push(entry.label);
            values.push(Some(entry.value));
        }
        let current = match value {
            Some(Value::Int(number)) if *number != 0 => Some(*number),
            _ => None,
        };
        let selected = current
            .and_then(|current| values.iter().position(|value| *value == Some(current)))
            .unwrap_or(0);
        let combo_values = values.clone();
        let combo_items = items.clone();
        let combo = ui.add(
            form,
            ComboBox::new()
                .style(ComboStyle::DropDownList)
                .items(items)
                .selected(selected)
                .hint(help.clone())
                .bounds(x, y, width, 21)
                .on_change({
                    let doc = doc_key.clone();
                    let layer = def.key.clone();
                    let path = path.clone();
                    move |row| {
                        let value = row.and_then(|row| combo_values.get(row).copied().flatten());
                        Msg::Map(MapMsg::Edit {
                            doc: doc.clone(),
                            edit: MapEditMsg::StampLookup {
                                layer: layer.clone(),
                                path: path.clone(),
                                value,
                            },
                        })
                    }
                }),
        );
        palette.stamp_combos.insert(path.clone(), combo);
        palette.stamp_lookup_values.insert(path.clone(), values);
        palette
            .stamp_lookup_labels
            .insert(path.clone(), combo_items);
        return 0;
    }
    match &field.ty {
        FieldType::Int { min, max } => {
            if presentation.widget.as_deref() == Some("choice") && !presentation.labels.is_empty() {
                let number = match value {
                    Some(Value::Int(number)) => *number,
                    _ => 0,
                };
                let labels = presentation.labels.clone();
                let selected = if number >= 0 && (number as usize) < labels.len() {
                    Some(number as usize)
                } else if !labels.is_empty() {
                    Some(labels.len() - 1)
                } else {
                    None
                };
                let mut combo = ComboBox::new()
                    .style(ComboStyle::DropDownList)
                    .items(labels)
                    .hint(help.clone())
                    .bounds(x, y, width, 21)
                    .on_change({
                        let doc = doc_key.clone();
                        let layer = def.key.clone();
                        let path = path.clone();
                        move |row| {
                            Msg::Map(MapMsg::Edit {
                                doc: doc.clone(),
                                edit: MapEditMsg::StampInt {
                                    layer: layer.clone(),
                                    path: path.clone(),
                                    value: row.map_or(0, |row| row as i64),
                                },
                            })
                        }
                    });
                if let Some(selected) = selected {
                    combo = combo.selected(selected);
                }
                let combo = ui.add(form, combo);
                palette.stamp_combos.insert(path.clone(), combo);
                return 0;
            }
            let number = match value {
                Some(Value::Int(number)) => *number,
                _ => 0,
            };
            let (min_bound, max_bound) = presentation.int_bounds().unwrap_or((*min, *max));
            let min_i32 = i32::try_from(min_bound).unwrap_or(i32::MIN / 2);
            let max_i32 = i32::try_from(max_bound).unwrap_or(i32::MAX / 2);
            let number_i32 = i32::try_from(number.clamp(i64::from(min_i32), i64::from(max_i32)))
                .unwrap_or(min_i32);
            let unit = presentation
                .unit
                .clone()
                .filter(|unit| !unit.trim().is_empty());
            let input_width = if unit.is_some() {
                (width - 56).max(64)
            } else {
                width
            };
            let spin = ui.add(
                form,
                SpinEdit::new()
                    .range(min_i32, max_i32)
                    .value(number_i32)
                    .hint(help.clone())
                    .bounds(x, y, input_width, 21)
                    .on_change({
                        let doc = doc_key.clone();
                        let layer = def.key.clone();
                        let path = path.clone();
                        move |value| {
                            Msg::Map(MapMsg::Edit {
                                doc: doc.clone(),
                                edit: MapEditMsg::StampInt {
                                    layer: layer.clone(),
                                    path: path.clone(),
                                    value: i64::from(value),
                                },
                            })
                        }
                    }),
            );
            palette.stamp_ints.insert(path.clone(), spin);
            if let Some(unit) = unit {
                ui.add(
                    form,
                    Label::new(unit.as_str())
                        .show_accel_char(false)
                        .hint(help.clone())
                        .bounds(x + input_width + 4, y + 4, width - input_width - 4, 14),
                );
            }
        }
        FieldType::String { .. } => {
            let text = match value {
                Some(Value::Str(text)) => text.clone(),
                _ => String::new(),
            };
            let edit = ui.add(
                form,
                Edit::new(text)
                    .hint(help.clone())
                    .bounds(x, y, width, 21)
                    .on_change({
                        let doc = doc_key.clone();
                        let layer = def.key.clone();
                        let path = path.clone();
                        move |text| {
                            Msg::Map(MapMsg::Edit {
                                doc: doc.clone(),
                                edit: MapEditMsg::StampText {
                                    layer: layer.clone(),
                                    path: path.clone(),
                                    text,
                                },
                            })
                        }
                    }),
            );
            palette.stamp_texts.insert(path.clone(), edit);
        }
        FieldType::Bool => {
            let checked = matches!(value, Some(Value::Bool(true)));
            let check = ui.add(
                form,
                CheckBox::new("")
                    .checked(checked)
                    .hint(help.clone())
                    .bounds(x, y + 2, width, 17)
                    .on_change({
                        let doc = doc_key.clone();
                        let layer = def.key.clone();
                        let path = path.clone();
                        move |value| {
                            Msg::Map(MapMsg::Edit {
                                doc: doc.clone(),
                                edit: MapEditMsg::StampBool {
                                    layer: layer.clone(),
                                    path: path.clone(),
                                    value,
                                },
                            })
                        }
                    }),
            );
            palette.stamp_checks.insert(path.clone(), check);
        }
        FieldType::Enum { name } => {
            let definition = schema.enum_def(name);
            let variants: Vec<String> = definition
                .map(|definition| definition.values.keys().cloned().collect())
                .unwrap_or_default();
            let labels: Vec<String> = variants
                .iter()
                .map(|variant| {
                    schema
                        .enum_attr_str(name, variant, "label")
                        .map(str::to_owned)
                        .unwrap_or_else(|| humanize(variant))
                })
                .collect();
            let current = match value {
                Some(Value::Enum(label)) => label.clone(),
                Some(Value::Int(number)) => definition
                    .and_then(|definition| definition.variant(*number))
                    .map(str::to_owned)
                    .unwrap_or_default(),
                _ => String::new(),
            };
            let selected = variants.iter().position(|label| *label == current);
            let commit_variants = variants.clone();
            let mut combo = ComboBox::new()
                .style(ComboStyle::DropDownList)
                .items(labels)
                .hint(help.clone())
                .bounds(x, y, width, 21)
                .on_change({
                    let doc = doc_key.clone();
                    let layer = def.key.clone();
                    let path = path.clone();
                    move |row| {
                        let variant = row
                            .and_then(|row| commit_variants.get(row).cloned())
                            .unwrap_or_default();
                        Msg::Map(MapMsg::Edit {
                            doc: doc.clone(),
                            edit: MapEditMsg::StampEnum {
                                layer: layer.clone(),
                                path: path.clone(),
                                variant,
                            },
                        })
                    }
                });
            if let Some(selected) = selected {
                combo = combo.selected(selected);
            }
            let combo = ui.add(form, combo);
            palette.stamp_combos.insert(path.clone(), combo);
        }
        _ => {}
    }
    0
}

#[allow(clippy::unused_self, clippy::too_many_arguments)]
fn refresh_dynamic(
    ui: &mut Ui<Msg>,
    palette: &mut PaletteUi,
    edit: &EditState,
    active: &LayerId,
    _clock: &eostudio_render::Clock,
    schema: &Schema,
    _source: &AppBitmapSource,
) {
    match active {
        LayerId::Graphic(key) => {
            let selected = edit.graphic_selected(key);
            let selection_changed = palette.grid_selected != selected;
            palette.grid_selected = selected;
            let mut frame_changed = false;
            if let Some(def) = schema.graphic_layer(key)
                && let Some(grid) = &palette.grid
            {
                let frame = graphic_frame(def, _clock);
                let frames = if def.animation == eostudio_core::schema::AnimationRule::None {
                    0
                } else {
                    def.animation_frames
                };
                if let Ok(mut state) = grid.lock() {
                    let next_frame = if frames > 1 { frame % frames } else { 0 };
                    frame_changed = state.frame != next_frame || state.animated != (frames > 1);
                    state.animation_frames = frames;
                    state.animated = frames > 1;
                    state.frame = next_frame;
                }
            }
            if selection_changed || frame_changed {
                draw_graphic_canvas(ui, palette);
            }
            if selection_changed {
                ensure_selected_visible(ui, palette);
            }
        }
        LayerId::Grid(key) => {
            let selected = edit.grid_selected(key);
            if palette.grid_selected != selected {
                palette.grid_selected = selected;
                draw_graphic_canvas(ui, palette);
                ensure_selected_visible(ui, palette);
            }
        }
        LayerId::Entity(key) => {
            if let Some(record) = edit.stamp(key).and_then(|stamp| stamp.selected_record()) {
                for (path, handle) in &palette.stamp_ints {
                    let Some(Value::Int(number)) = record_value_path(record, path) else {
                        continue;
                    };
                    let value = i32::try_from(*number).unwrap_or(0);
                    if ui[*handle].get_value() != value {
                        ui[*handle].set_value(value);
                    }
                }
                for (path, handle) in &palette.stamp_texts {
                    let Some(Value::Str(text)) = record_value_path(record, path) else {
                        continue;
                    };
                    if ui[*handle].text() != text.as_str() {
                        ui[*handle].set_text(text.clone());
                    }
                }
            }
        }
    }
}

/// Updates animated tile thumbnails when the map animation clock advances.
pub fn update_animation(
    ui: &mut Ui<Msg>,
    palette: &mut PaletteUi,
    edit: &EditState,
    clock: &eostudio_render::Clock,
    schema: &Schema,
    source: &AppBitmapSource,
) {
    let LayerId::Graphic(key) = &edit.active_layer else {
        return;
    };
    let Some(def) = schema.graphic_layer(key) else {
        return;
    };
    if def.animation == eostudio_core::schema::AnimationRule::None || def.animation_frames <= 1 {
        return;
    }
    let Some(grid) = palette.grid.clone() else {
        return;
    };
    let frame = graphic_frame(def, clock) % def.animation_frames;
    let (visible, frame_changed, columns): (Vec<(i32, u32)>, bool, usize) = {
        let mut state = grid.lock().unwrap_or_else(|error| error.into_inner());
        let columns = grid_columns();
        let frame_index = frame % state.animation_frames.max(1);
        let changed = state.frame != frame_index;
        state.frame = frame_index;
        let by_layer = palette
            .scroll
            .and_then(|scroll| ui.widget_rect(scroll))
            .map(|rect| {
                let position = ui[palette.scroll.expect("scroll handle")].position();
                let top_row = (position.y.max(0) / TILE_CELL) as usize;
                let rows = ((rect.height + TILE_CELL - 1).max(TILE_CELL) / TILE_CELL) as usize + 1;
                state
                    .rows
                    .iter()
                    .skip(top_row * columns)
                    .take(rows * columns)
                    .copied()
                    .collect()
            })
            .unwrap_or_else(|| state.rows.clone());
        (by_layer, changed, columns)
    };
    let _ = columns;
    let mut generated = false;
    for (graphic, resource) in visible {
        let already = {
            let state = grid.lock().unwrap_or_else(|error| error.into_inner());
            state.frames.contains_key(&(graphic, frame))
        };
        if already {
            continue;
        }
        if let Some(image) = graphic_frame_thumbnail(source, def, resource, frame) {
            let mut state = grid.lock().unwrap_or_else(|error| error.into_inner());
            state.frames.insert((graphic, frame), image);
            generated = true;
        }
    }
    if generated || frame_changed {
        draw_graphic_canvas(ui, palette);
    }
}

/// Applies an arrived thumbnail to the map palette waiting for it.
pub fn apply_thumb_ready(app: &mut App, ui: &mut Ui<Msg>, key: &ThumbKey, image: &Image) {
    let Some(palette) = app.palette_dock.as_mut() else {
        return;
    };
    if key.size == ThumbSize::Small16 {
        if palette.stamp_rows.is_empty()
            || palette.thumb_indices.contains_key(key)
            || !palette
                .stamp_rows
                .iter()
                .any(|row| row.icon_key.as_ref() == Some(key))
        {
            return;
        }
        let image_index = palette.images.push(image.clone());
        palette.thumb_indices.insert(key.clone(), image_index);
        let items = stamp_list_items(palette);
        if let Some(list) = palette.list {
            let selected = ui[list].selection();
            ui[list].set_images(palette.images.clone());
            ui[list].set_items(items);
            if let Some(row) = selected {
                ui[list].select(Some(row));
            }
        }
        return;
    }
    if key.size != ThumbSize::Large32 {
        return;
    }
    if palette.gfx_file.as_deref() != Some(key.gfx_file.as_str()) {
        return;
    }
    let Some((graphic, _resource)) = palette
        .graphic_entries
        .iter()
        .copied()
        .find(|(_, resource)| *resource == key.resource_id)
    else {
        return;
    };
    if let Some(grid) = &palette.grid
        && let Ok(mut state) = grid.lock()
    {
        state.thumbs.insert(graphic, image.clone());
    }
    draw_graphic_canvas(ui, palette);
}

/// Opens the shared record picker for a map entity reference field.
pub fn open_stamp_picker(
    app: &mut App,
    ui: &mut Ui<Msg>,
    doc_key: &DocKey,
    layer: &str,
    path: &str,
    table: &str,
    filter: Option<String>,
) {
    let DocKey::Map(map_key) = doc_key else {
        return;
    };
    let Some(open) = app.open.as_ref() else {
        return;
    };
    let Some(schema) = open.project.map_schema() else {
        return;
    };
    let Some(entity) = schema.entity_layer(layer) else {
        return;
    };
    let current = {
        let Some(doc) = app.documents.iter().find(|d| &d.key == doc_key) else {
            return;
        };
        let Some(map_doc) = doc.map.as_ref() else {
            return;
        };
        let Some(stamp) = map_doc.edit.stamp(layer) else {
            return;
        };
        let Some(record) = stamp.selected_record() else {
            return;
        };
        record_value_path(record, path).cloned()
    };
    if !entity
        .fields
        .iter()
        .any(|field| field.name == path.split('.').next().unwrap_or(""))
    {
        return;
    }
    let anchor = {
        let handle = app
            .palette_dock
            .as_ref()
            .and_then(|palette| palette.ref_links.get(&format!("{layer}|{path}")))
            .copied();
        let Some(handle) = handle else {
            return;
        };
        let Some(rect) = ui.widget_rect(handle) else {
            return;
        };
        let Some(origin) = ui.form_client_origin(app.form) else {
            return;
        };
        rect.translate(Point::new(-origin.x, -origin.y))
    };
    let current = current.unwrap_or(Value::Ref(RefValue::None));
    let field_path = FieldPath::new(format!("{layer}.{path}"));
    let picker = &mut app.ref_ui.picker;
    let service = app.ref_ui.service.as_ref();
    picker.open(
        ui,
        &open.project,
        service,
        doc_key.clone(),
        field_path,
        table,
        &current,
        anchor,
        filter,
        PickerValueKind::Reference,
    );
    let _ = map_key;
}
