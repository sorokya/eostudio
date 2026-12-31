//! Right-hand Palette/Properties dock that follows the active schema layer
//! (M7 D25): graphic layer tile palette with a dense thumbnail grid, grid
//! layer enum value tile grid (spec glyphs with hover names), and entity layer form generated
//! from the layer's schema fields (stack layers get a compact entry list with
//! Add/Remove).

use std::collections::{BTreeMap, HashMap};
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
    EntityLayerDef, Field, FieldLookup, FieldPresentation, FieldRef, FieldType, GraphicLayerDef,
    GridLayerDef, Role, Schema,
};
use eostudio_render::map::spec_marker_ref;
use eostudio_render::{BitmapRef, BitmapSource};

use crate::app::App;
use crate::app_colors::AppColors;
use crate::bitmap_source::AppBitmapSource;
use crate::documents::DocKey;
use crate::editor::coord_picker::{self, CoordAxisKind};
use crate::editor::ref_field::PickerValueKind;
use crate::map_edit::layers::LayerId;
use crate::map_edit::properties::{
    door_state, lookup_choices, presentation_help, presentation_label,
};
use crate::map_edit::tools::Tool;
use crate::map_edit::{EditState, MapEditMsg, layer_accepts_blank, record_value_path};
use crate::msg::{MapMsg, Msg};
use eostudio::thumbs::{ThumbKey, ThumbService, ThumbSize};

/// Stable dock panel id for Palette / Properties.
pub const PALETTE_PANEL_ID: &str = "map-palette";
/// Default width of the right-hand Palette/Properties column.
pub const PALETTE_WIDTH: i32 = 280;
/// One tile cell in the dense palette grid.
const TILE_CELL: i32 = 36;
/// Space kept beside the palette grid for the scroll bar.
const GRID_SCROLL_ALLOWANCE: i32 = 22;
/// Padding around palette grid thumbnails.
const GRID_PAD: i32 = 1;
/// Height of the focusable selection strip under the palette grid.
const SELECTION_INFO_HEIGHT: i32 = 56;
/// Height of the recent-tiles strip above the palette grid.
const RECENT_ROW_HEIGHT: i32 = 40;
/// One recent-tile thumbnail cell.
const RECENT_CELL: i32 = 32;
/// Gap between recent-tile cells.
const RECENT_GAP: i32 = 2;
/// Horizontal padding inside the recent-tiles strip.
const RECENT_PAD_X: i32 = 4;
/// Width reserved for the "Recent" caption in the recent-tiles strip.
const RECENT_LABEL_WIDTH: i32 = 46;

/// A build key deciding when the dynamic palette content must be rebuilt.
#[derive(Debug, Clone, PartialEq, Eq)]
struct BuildKey {
    layer: LayerId,
    stamp_len: usize,
    stamp_selected: usize,
    editing: bool,
    schema_revision: u64,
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
    /// The palette's current value (mirror of `PaletteUi::grid_selected` for key handlers).
    selected: i32,
    /// Spec labels by enum value for the grid palette (empty for graphic palettes).
    labels: HashMap<i32, String>,
    /// Grid columns for the current dock width.
    columns: usize,
    /// Current dock width in logical pixels.
    width: i32,
    /// Recently painted values for the layer, most recent first.
    recent: Vec<i32>,
    /// Values in the layer's random mix (empty when one tile is selected).
    mix: Vec<i32>,
    /// Number of cells using each value on the current map.
    uses: HashMap<i32, usize>,
    /// Full-size preview images for the hovered tile, keyed by palette value.
    previews: HashMap<i32, Option<Image>>,
    /// Source and layer geometry used to decode full-size graphic previews.
    preview_source: Option<AppBitmapSource>,
    preview_gfx: Option<(String, i32)>,
    /// Map layer whose render rules decide the backdrop (Ground opaque
    /// near-black, Top see-through on the shared `gfx003` file); `None` for
    /// spec palettes.
    layer: Option<GraphicLayerDef>,
}

impl PaletteUi {
    /// Number of entries in the active tile palette (tests).
    #[cfg(test)]
    pub fn tile_count(&self) -> usize {
        self.graphic_entries.len().max(self.grid_entries.len())
    }

    /// Usage count currently held by the active grid for `value` (tests).
    #[cfg(test)]
    pub fn tile_uses(&self, value: i32) -> usize {
        self.grid
            .as_ref()
            .map(|grid| {
                grid.lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .uses
                    .get(&value)
                    .copied()
                    .unwrap_or(0)
            })
            .unwrap_or(0)
    }

    /// Recently painted values in the active layer's row (tests).
    #[cfg(test)]
    #[allow(dead_code)]
    pub fn recent_values(&self) -> Vec<i32> {
        self.grid
            .as_ref()
            .map(|grid| {
                grid.lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .recent
                    .clone()
            })
            .unwrap_or_default()
    }

    /// Full-size preview dimensions for the current tile selection (tests).
    #[cfg(test)]
    pub fn selected_preview_size(&self) -> Option<(u32, u32)> {
        let grid = self.grid.as_ref()?;
        let mut state = grid.lock().unwrap_or_else(|error| error.into_inner());
        let value = state.selected;
        let image = state
            .preview_image(value)
            .or_else(|| state.image(value).cloned())?;
        Some((image.width(), image.height()))
    }

    /// Full-size hover preview dimensions for the currently hovered value (tests).
    #[cfg(test)]
    pub fn hover_preview_size(&self) -> Option<(u32, u32)> {
        let value = self.hovered?;
        let grid = self.grid.as_ref()?;
        let mut state = grid.lock().unwrap_or_else(|error| error.into_inner());
        let image = state
            .preview_image(value)
            .or_else(|| state.image(value).cloned())?;
        Some((image.width(), image.height()))
    }

    /// Centre of one tile/spec cell in the palette grid, relative to the grid canvas.
    /// `None` when the active palette has no such value.
    #[allow(dead_code)]
    pub fn cell_center(&self, value: i32) -> Option<Point> {
        let grid_arc = self.grid.as_ref()?;
        let grid = grid_arc.lock().unwrap_or_else(|error| error.into_inner());
        let columns = grid.columns.max(1);
        let index = if grid.labels.is_empty() {
            self.graphic_entries
                .iter()
                .position(|(graphic, _)| *graphic == value)?
        } else {
            self.grid_entries
                .iter()
                .position(|(entry_value, _)| *entry_value == value)?
        };
        let col = (index % columns) as i32;
        let row = (index / columns) as i32;
        Some(Point::new(
            GRID_PAD + col * TILE_CELL + TILE_CELL / 2,
            GRID_PAD + row * TILE_CELL + TILE_CELL / 2,
        ))
    }

    /// Grid thumbnail for one palette value (tests).
    #[cfg(test)]
    pub fn thumbnail_image(&self, value: i32) -> Option<Image> {
        let grid = self.grid.as_ref()?;
        let state = grid.lock().unwrap_or_else(|error| error.into_inner());
        state.image(value).cloned()
    }

    /// Full-size preview for one palette value (tests).
    #[cfg(test)]
    pub fn preview_image_for(&self, value: i32) -> Option<Image> {
        let grid = self.grid.as_ref()?;
        let mut state = grid.lock().unwrap_or_else(|error| error.into_inner());
        state
            .preview_image(value)
            .or_else(|| state.image(value).cloned())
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
    fn preview_image(&mut self, value: i32) -> Option<Image> {
        if let Some(cached) = self.previews.get(&value) {
            return cached.clone();
        }
        let computed = (|| {
            let (gfx_file, offset) = self.preview_gfx.as_ref()?;
            let source = self.preview_source.as_ref()?;
            let gfx = gfx_file.strip_prefix("gfx")?.parse::<u16>().ok()?;
            let resource = i64::from(value)
                .checked_add(i64::from(*offset))
                .and_then(|resource| u32::try_from(resource).ok())?;
            crate::gfx_preview::bitmap_thumbnail_with_layer(
                source,
                BitmapRef::new(gfx, resource),
                None,
                None,
                self.layer.as_ref(),
            )
        })();
        self.previews.insert(value, computed.clone());
        computed
    }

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
struct HelpEntry {
    widgets: Vec<bevel::WidgetId>,
    title: String,
    body: String,
}

#[derive(Debug)]
struct NumericBinding {
    record: Option<usize>,
    path: String,
    handle: Handle<SpinEdit<Msg>>,
}

#[derive(Debug)]
struct TextBinding {
    record: Option<usize>,
    path: String,
    handle: Handle<Edit<Msg>>,
}

#[derive(Debug)]
pub struct PaletteUi {
    pub panel: Handle<DockPanel>,
    pub body: Handle<Panel>,
    pub map_key: Option<Key>,
    pub content: Option<Handle<Panel>>,
    pub list: Option<Handle<ListView<Msg>>>,
    pub canvas: Option<Handle<Canvas<Msg>>>,
    /// Focusable bottom strip announcing the current tile/spec selection.
    pub selection_info: Option<Handle<Canvas<Msg>>>,
    pub scroll: Option<Handle<ScrollBox>>,
    pub ref_links: HashMap<String, Handle<LinkLabel<Msg>>>,
    /// Key/lookup picker links by `layer|path` (icons + click to open record).
    pub stamp_lookup_links: HashMap<String, Handle<LinkLabel<Msg>>>,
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
    /// Embedded help strip labels for the active entity form.
    pub help_title: Option<Handle<Label>>,
    pub help_body: Option<Handle<Label>>,
    /// Current Palette/Properties dock width in logical pixels.
    pub width: i32,
    /// Recent-tiles strip above the active layer's tile grid.
    pub recent_canvas: Option<Handle<Canvas<Msg>>>,
    /// Value currently under the pointer in the palette grid, if any.
    pub hovered: Option<i32>,
    /// Hover description including the usage count.
    pub hover_hint: String,
    /// Number of cells on the current map using each palette value.
    pub uses: HashMap<i32, usize>,
    uses_key: Option<(u64, Key, LayerId)>,
    build_key: Option<BuildKey>,
    last_scheme: Option<bevel::Scheme>,
    grid: Option<Arc<Mutex<GraphicGridState>>>,
    grid_selected: i32,
    grid_layer: Option<String>,
    grid_label: String,
    grid_description: String,
    stamp_rows: Vec<StampRow>,
    images: ImageList,
    pub(crate) thumb_indices: HashMap<ThumbKey, usize>,
    pub(crate) icon_links: HashMap<ThumbKey, Vec<Handle<LinkLabel<Msg>>>>,
    help_entries: Vec<HelpEntry>,
    help_default: (String, String),
    int_bindings: Vec<NumericBinding>,
    text_bindings: Vec<TextBinding>,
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
        selection_info: None,
        scroll: None,
        ref_links: HashMap::new(),
        stamp_lookup_links: HashMap::new(),
        stamp_combos: HashMap::new(),
        stamp_checks: HashMap::new(),
        stamp_ints: HashMap::new(),
        stamp_texts: HashMap::new(),
        stamp_lookup_values: HashMap::new(),
        stamp_lookup_labels: HashMap::new(),
        stamp_coord_pick: None,
        help_title: None,
        help_body: None,
        width: PALETTE_WIDTH,
        recent_canvas: None,
        hovered: None,
        hover_hint: String::new(),
        uses: HashMap::new(),
        uses_key: None,
        build_key: None,
        last_scheme: None,
        grid: None,
        grid_selected: 0,
        grid_layer: None,
        grid_label: String::new(),
        grid_description: String::new(),
        stamp_rows: Vec::new(),
        images: ImageList::new(16, 16),
        thumb_indices: HashMap::new(),
        icon_links: HashMap::new(),
        help_entries: Vec::new(),
        help_default: (String::new(), String::new()),
        int_bindings: Vec::new(),
        text_bindings: Vec::new(),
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
        editing: edit.editing.is_some(),
        schema_revision: project.schema_revision(),
    };
    let measured = palette
        .content
        .and_then(|content| ui.widget_rect(content))
        .or_else(|| ui.widget_rect(palette.body))
        .map(|rect| rect.width)
        .filter(|width| *width >= 120)
        .unwrap_or(palette.width);
    let width_changed = measured != palette.width;
    if width_changed {
        palette.width = measured;
    }
    if let DocKey::Map(map_key) = doc_key {
        let uses_key = (project.revision(), map_key.clone(), active.clone());
        if palette.uses_key.as_ref() != Some(&uses_key) {
            palette.uses = layer_uses(project, schema, map_key, &active);
            palette.uses_key = Some(uses_key);
            // `refresh_dynamic` notices the grid's stale copy of `uses` and
            // redraws the selection strip. Do not copy it here first, or the
            // comparison below sees no change and the count on screen stays
            // old.
        }
    }
    let scheme_changed = palette.last_scheme.as_ref() != Some(ui.scheme());
    if scheme_changed {
        palette.last_scheme = Some(ui.scheme().clone());
    }
    let needs_rebuild = force
        || scheme_changed
        || palette.build_key.as_ref() != Some(&key)
        || (width_changed && matches!(active, LayerId::Entity(_)));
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
            ui[scroll].set_scroll_position(Point::new(0, 0));
        }
    } else {
        if width_changed {
            sync_palette_size(ui, palette);
        }
        refresh_dynamic(ui, palette, edit, &active, clock, schema, source);
    }
    if width_changed {
        sync_palette_size(ui, palette);
    }
    if matches!(active, LayerId::Entity(_)) {
        update_help_strip(ui, palette);
    }
}

fn new_content(ui: &mut Ui<Msg>, palette: &mut PaletteUi) -> Handle<Panel> {
    if let Some(old) = palette.content.take() {
        ui.remove(old);
    }
    palette.list = None;
    palette.canvas = None;
    palette.selection_info = None;
    palette.scroll = None;
    palette.ref_links.clear();
    palette.stamp_lookup_links.clear();
    palette.stamp_combos.clear();
    palette.stamp_checks.clear();
    palette.stamp_ints.clear();
    palette.stamp_texts.clear();
    palette.stamp_lookup_values.clear();
    palette.stamp_lookup_labels.clear();
    palette.stamp_coord_pick = None;
    palette.help_title = None;
    palette.help_body = None;
    palette.grid = None;
    palette.recent_canvas = None;
    palette.hovered = None;
    palette.hover_hint.clear();
    palette.stamp_rows.clear();
    palette.images = ImageList::new(16, 16);
    palette.thumb_indices.clear();
    palette.icon_links.clear();
    palette.help_entries.clear();
    palette.help_default = (String::new(), String::new());
    palette.int_bindings.clear();
    palette.text_bindings.clear();
    palette.gfx_file = None;
    palette.graphic_entries.clear();
    palette.grid_entries.clear();
    palette.grid_layer = None;
    palette.grid_label.clear();
    palette.grid_description.clear();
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
                return;
            };
            build_graphic_palette(
                ui, palette, content, doc_key, &def, edit, clock, project, source, thumbs,
            );
        }
        LayerId::Grid(key) => {
            let Some(def) = schema.grid_layer(key).cloned() else {
                return;
            };
            build_grid_palette(ui, palette, content, doc_key, &def, edit, schema, source);
        }
        LayerId::Entity(key) => {
            let Some(def) = schema.entity_layer(key).cloned() else {
                return;
            };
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
    crate::gfx_preview::bitmap_thumbnail_with_layer(
        source,
        bitmap,
        Some((frame_width * frame, 0, frame_width, height)),
        Some(32),
        Some(def),
    )
}

fn grid_width_for(width: i32) -> i32 {
    (width - GRID_SCROLL_ALLOWANCE).max(TILE_CELL + 2 * GRID_PAD)
}

fn grid_columns_for(width: i32) -> usize {
    ((grid_width_for(width) - 2 * GRID_PAD) / TILE_CELL).max(1) as usize
}

fn grid_canvas_height_for(width: i32, rows: usize) -> i32 {
    let columns = grid_columns_for(width);
    let bands = rows.div_ceil(columns).max(1);
    bands as i32 * TILE_CELL + 2 * GRID_PAD
}

/// Re-layouts a palette grid after the dock width changed.
fn sync_palette_size(ui: &mut Ui<Msg>, palette: &mut PaletteUi) {
    let width = palette.width;
    let grid_width = grid_width_for(width);
    if let Some(grid) = &palette.grid {
        let mut state = grid.lock().unwrap_or_else(|error| error.into_inner());
        state.columns = grid_columns_for(width);
        state.width = width;
        let rows = state.rows.len();
        let height = grid_canvas_height_for(width, rows);
        drop(state);
        if let Some(canvas) = palette.canvas {
            ui[canvas].set_bounds(0, 0, grid_width, height);
        }
    }
    if let Some(recent) = palette.recent_canvas {
        ui[recent].set_bounds(0, 0, width, RECENT_ROW_HEIGHT);
    }
    if let Some(info) = palette.selection_info {
        ui[info].set_bounds(0, 0, width, SELECTION_INFO_HEIGHT);
    }
    draw_graphic_canvas(ui, palette);
    draw_recent_canvas(ui, palette);
    draw_selection_info(ui, palette);
    ensure_selected_visible(ui, palette);
}

/// Counts how many cells use each palette value on the current map.
fn layer_uses(
    project: &Project,
    schema: &Schema,
    map_key: &Key,
    active: &LayerId,
) -> HashMap<i32, usize> {
    let mut uses = HashMap::new();
    let Some(map) = project.map_documents.get(map_key) else {
        return uses;
    };
    match active {
        LayerId::Graphic(layer) => {
            let Some(def) = schema.graphic_layer(layer) else {
                return uses;
            };
            let width = eostudio_core::map_model::map_width(map, schema);
            let height = eostudio_core::map_model::map_height(map, schema);
            if width < 0 || height < 0 {
                return uses;
            }
            let fill = eostudio_core::map_model::layer_fill_tile(map, def);
            let mut explicit = 0usize;
            if let Some(layer_data) = map.graphic_layers.get(layer) {
                for row in &layer_data.rows {
                    if row.y < 0 || row.y > height {
                        continue;
                    }
                    for tile in &row.tiles {
                        if tile.x < 0 || tile.x > width {
                            continue;
                        }
                        explicit += 1;
                        *uses.entry(tile.graphic).or_insert(0) += 1;
                    }
                }
            }
            let total = ((width + 1) as usize).saturating_mul((height + 1) as usize);
            let fill_cells = total.saturating_sub(explicit);
            if fill_cells > 0 {
                *uses.entry(fill).or_insert(0) += fill_cells;
            }
        }
        LayerId::Grid(layer) => {
            let Some(def) = schema.grid_layer(layer) else {
                return uses;
            };
            let width = eostudio_core::map_model::map_width(map, schema);
            let height = eostudio_core::map_model::map_height(map, schema);
            if let Some(layer_data) = map.grid_layers.get(layer) {
                for row in &layer_data.rows {
                    if row.y < 0 || row.y > height {
                        continue;
                    }
                    for tile in &row.tiles {
                        if tile.x < 0 || tile.x > width {
                            continue;
                        }
                        let value = eostudio_core::map_model::enum_value_i32(
                            schema,
                            &def.enum_name,
                            &tile.value,
                        );
                        *uses.entry(value).or_insert(0) += 1;
                    }
                }
            }
        }
        LayerId::Entity(_) => {}
    }
    uses
}

fn uses_phrase(count: usize) -> String {
    match count {
        0 => "not used on this map yet".to_owned(),
        1 => "used once on this map".to_owned(),
        count => format!("used {count} times on this map"),
    }
}

/// Draws the Ground layer's Blank palette cell: an empty isometric diamond
/// with a subtle diagonal hatch so it reads as a cell with no ground tile.
fn draw_blank_tile(d: &mut Drawing, cell: Rect, colors: &AppColors) {
    let outline = colors.curve_axis;
    let hatch = colors.curve_grid;
    let cx = cell.x + cell.width / 2;
    let cy = cell.y + cell.height / 2;
    let half_width: i32 = 14;
    let half_height: i32 = 7;
    for dy in -half_height..=half_height {
        let half = half_width * (half_height - dy.abs()) / half_height;
        let y = cy + dy;
        for dx in -half..=half {
            if dx.abs() >= half - 1 {
                d.pixel(Point::new(cx + dx, y), outline);
            } else if (dx + dy * 2).rem_euclid(4) == 0 {
                d.pixel(Point::new(cx + dx, y), hatch);
            }
        }
    }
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
    let columns = state.columns.max(1);
    let width = grid_width_for(palette.width);
    let height = grid_canvas_height_for(palette.width, state.rows.len());
    let mix = state.mix.clone();
    let scheme = ui.scheme().clone();
    let colors = AppColors::from_scheme(&scheme);
    let white = colors.surface;
    let gold = colors.chip_border;
    let pale = colors.chosen_background;
    ui[canvas].draw(move |d: &mut Drawing| {
        d.fill_rect(Rect::new(0, 0, width, height), white);
        for (index, (graphic, image)) in rows.iter().enumerate() {
            let col = (index % columns) as i32;
            let row = (index / columns) as i32;
            let x = GRID_PAD + col * TILE_CELL;
            let y = GRID_PAD + row * TILE_CELL;
            let cell = Rect::new(x + 1, y + 1, TILE_CELL - 2, TILE_CELL - 2);
            let is_selected = if mix.is_empty() {
                *graphic == selected
            } else {
                mix.contains(graphic)
            };
            if is_selected {
                d.fill_rect(cell, pale);
            }
            if *graphic == 0 {
                draw_blank_tile(d, cell, &colors);
            } else if let Some(image) = image {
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

fn draw_blank_tile_rect(d: &mut Drawing, cell: Rect, outline: bevel::Color, hatch: bevel::Color) {
    let cx = cell.x + cell.width / 2;
    let cy = cell.y + cell.height / 2;
    let half_width = (cell.width / 2 - 2).max(4);
    let half_height = (cell.height / 2 - 2).max(2).min(half_width / 2);
    for dy in -half_height..=half_height {
        let half = half_width * (half_height - dy.abs()) / half_height.max(1);
        let y = cy + dy;
        for dx in -half..=half {
            if dx.abs() >= half - 1 {
                d.pixel(Point::new(cx + dx, y), outline);
            } else if (dx + dy * 2).rem_euclid(4) == 0 {
                d.pixel(Point::new(cx + dx, y), hatch);
            }
        }
    }
}

fn recent_capacity(width: i32) -> usize {
    let available = width - RECENT_LABEL_WIDTH - RECENT_PAD_X;
    (available.max(0) / (RECENT_CELL + RECENT_GAP)) as usize
}

fn draw_recent_canvas(ui: &mut Ui<Msg>, palette: &PaletteUi) {
    let Some(canvas) = palette.recent_canvas else {
        return;
    };
    let focused = ui.has_focus(canvas);
    let width = palette.width.max(120);
    let (recent, images): (Vec<i32>, Vec<Option<Image>>) = match &palette.grid {
        Some(grid) => {
            let state = grid.lock().unwrap_or_else(|error| error.into_inner());
            let recent: Vec<i32> = state
                .recent
                .iter()
                .copied()
                .take(recent_capacity(width))
                .collect();
            let images = recent
                .iter()
                .map(|value| state.image(*value).cloned())
                .collect();
            (recent, images)
        }
        None => (Vec::new(), Vec::new()),
    };
    let scheme = ui.scheme().clone();
    let colors = AppColors::from_scheme(&scheme);
    let face = scheme.button_face;
    let text_color = scheme.window_text;
    let gray = colors.code_comment;
    let line = scheme.button_shadow;
    let focus_color = scheme.highlight;
    let blank_outline = colors.curve_axis;
    let blank_hatch = colors.curve_grid;
    ui[canvas].draw(move |d| {
        d.fill_rect(Rect::new(0, 0, width, RECENT_ROW_HEIGHT), face);
        d.line(
            Point::new(0, RECENT_ROW_HEIGHT - 1),
            Point::new(width, RECENT_ROW_HEIGHT - 1),
            line,
        );
        if focused {
            d.frame_rect(
                Rect::new(1, 1, width - 2, RECENT_ROW_HEIGHT - 2),
                focus_color,
            );
            d.frame_rect(
                Rect::new(2, 2, width - 4, RECENT_ROW_HEIGHT - 4),
                focus_color,
            );
        }
        d.text(Point::new(RECENT_PAD_X, 13), "Recent", text_color);
        if recent.is_empty() {
            d.text(
                Point::new(RECENT_LABEL_WIDTH, 13),
                "No recent tiles yet",
                gray,
            );
            return;
        }
        for (index, (value, image)) in recent.iter().zip(images.iter()).enumerate() {
            let x = RECENT_LABEL_WIDTH + index as i32 * (RECENT_CELL + RECENT_GAP);
            let y = (RECENT_ROW_HEIGHT - RECENT_CELL) / 2;
            let cell = Rect::new(x, y, RECENT_CELL, RECENT_CELL);
            let inner = Rect::new(x + 1, y + 1, RECENT_CELL - 2, RECENT_CELL - 2);
            if *value == 0 {
                draw_blank_tile_rect(d, inner, blank_outline, blank_hatch);
            } else if let Some(image) = image {
                let w = image.width() as i32;
                let h = image.height() as i32;
                let left = cell.x + (cell.width - w) / 2;
                let top = cell.y + (cell.height - h) / 2;
                d.image(Point::new(left, top), image);
            }
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn build_recent_canvas(
    ui: &mut Ui<Msg>,
    content: Handle<Panel>,
    palette: &mut PaletteUi,
    doc_key: &DocKey,
    layer: &str,
    kind: PaletteKind,
    grid: Arc<Mutex<GraphicGridState>>,
    width: i32,
) {
    let doc = doc_key.clone();
    let layer = layer.to_owned();
    let key_grid = grid.clone();
    let key_doc = doc_key.clone();
    let key_layer = layer.clone();
    let recent = ui.add(
        content,
        Canvas::new()
            .focusable(true)
            .with_accessible_name("Recent tiles")
            .with_accessible_description("Recently painted tiles on this layer; click one or use the arrow keys to select it")
            .align(Align::Top)
            .bounds(0, 0, width, RECENT_ROW_HEIGHT)
            .on_key(move |event| {
                if !event.pressed {
                    return None;
                }
                let state = key_grid.lock().unwrap_or_else(|error| error.into_inner());
                if state.recent.is_empty() {
                    return None;
                }
                let len = state.recent.len();
                let current = state
                    .recent
                    .iter()
                    .position(|value| *value == state.selected);
                let index = match event.key {
                    bevel::Key::Left => current.map_or(len - 1, |index| (index + len - 1) % len),
                    bevel::Key::Right => current.map_or(0, |index| (index + 1) % len),
                    bevel::Key::Home => 0,
                    bevel::Key::End => len - 1,
                    bevel::Key::Enter | bevel::Key::Space => current.unwrap_or(0),
                    _ => return None,
                };
                let value = *state.recent.get(index)?;
                Some(Msg::Map(MapMsg::Edit {
                    doc: key_doc.clone(),
                    edit: match kind {
                        PaletteKind::Graphic => MapEditMsg::SelectGraphicTile {
                            layer: key_layer.clone(),
                            graphic: value,
                        },
                        PaletteKind::Grid => MapEditMsg::SelectGridValue {
                            layer: key_layer.clone(),
                            value,
                        },
                    },
                }))
            })
            .on_mouse(move |event| {
                let mut state = grid.lock().unwrap_or_else(|error| error.into_inner());
                match event.kind {
                    bevel::MouseKind::Down(bevel::MouseButton::Left) => {
                        let capacity = recent_capacity(state.width);
                        if event.position.x < RECENT_LABEL_WIDTH
                            || event.position.y >= RECENT_ROW_HEIGHT
                        {
                            return None;
                        }
                        let local = event.position.x - RECENT_LABEL_WIDTH;
                        let index = (local / (RECENT_CELL + RECENT_GAP)) as usize;
                        if index >= capacity {
                            return None;
                        }
                        let value = *state.recent.get(index)?;
                        Some(Msg::Map(MapMsg::Edit {
                            doc: doc.clone(),
                            edit: match kind {
                                PaletteKind::Graphic => MapEditMsg::SelectGraphicTile {
                                    layer: layer.clone(),
                                    graphic: value,
                                },
                                PaletteKind::Grid => MapEditMsg::SelectGridValue {
                                    layer: layer.clone(),
                                    value,
                                },
                            },
                        }))
                    }
                    bevel::MouseKind::Leave => {
                        if state.hover_hint.is_empty() {
                            return None;
                        }
                        state.hover_hint.clear();
                        Some(Msg::Map(MapMsg::PaletteHint {
                            hint: String::new(),
                            value: None,
                        }))
                    }
                    _ => None,
                }
            }),
    );
    palette.recent_canvas = Some(recent);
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
    source: &AppBitmapSource,
    thumbs: Option<&ThumbService>,
) {
    let graphics = graphic_palette_graphics(project, def);
    // Only the fill-tile Ground layer gets the blank cell: painting it stores
    // an explicit 0 that overrides the map's fill tile and draws no ground.
    // Other layers keep their own remembered graphic selection.
    let real_entries = graphics.iter().map(|graphic| {
        let resource = i64::from(*graphic) + i64::from(def.resource_offset);
        let resource = u32::try_from(resource).unwrap_or(0);
        (*graphic, resource)
    });
    palette.graphic_entries = if layer_accepts_blank(def) {
        std::iter::once((0, 0)).chain(real_entries).collect()
    } else {
        real_entries.collect()
    };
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
    let width = palette.width;
    let grid = Arc::new(Mutex::new(GraphicGridState {
        rows: rows.clone(),
        thumbs: HashMap::new(),
        frames: HashMap::new(),
        frame: graphic_frame(def, clock),
        animation_frames,
        animated: animation_frames > 1,
        hover_hint: String::new(),
        selected,
        labels: HashMap::new(),
        columns: grid_columns_for(width),
        width,
        recent: edit
            .graphic_recent
            .get(&def.key)
            .cloned()
            .unwrap_or_default(),
        mix: edit.graphic_mix(&def.key).to_vec(),
        uses: palette.uses.clone(),
        previews: HashMap::new(),
        preview_source: Some(source.clone()),
        preview_gfx: Some((def.gfx.clone(), def.resource_offset)),
        layer: Some(def.clone()),
    }));

    palette.grid_label = def.label.clone();
    build_recent_canvas(
        ui,
        content,
        palette,
        doc_key,
        &def.key,
        PaletteKind::Graphic,
        grid.clone(),
        width,
    );
    let scroll = ui.add(
        content,
        ScrollBox::new().align(Align::Client).bounds(0, 0, 0, 0),
    );
    let grid_for_mouse = grid.clone();
    let grid_for_key = grid.clone();
    let key_doc = doc_key.clone();
    let key_layer = def.key.clone();
    let canvas = ui.add(
        scroll,
        Canvas::new()
            .focusable(true)
            .with_accessible_name(def.label.clone())
            .with_accessible_description("Arrow keys choose a tile; Enter or Space selects it.")
            .bounds(
                0,
                0,
                grid_width_for(width),
                grid_canvas_height_for(width, rows.len()),
            )
            .on_key(move |event| {
                palette_key(
                    &grid_for_key,
                    &key_doc,
                    &key_layer,
                    PaletteKind::Graphic,
                    event,
                )
            })
            .on_mouse({
                let doc = doc_key.clone();
                let layer = def.key.clone();
                move |event| {
                    let mut state = grid_for_mouse
                        .lock()
                        .unwrap_or_else(|error| error.into_inner());
                    let columns = state.columns.max(1);
                    match event.kind {
                        bevel::MouseKind::Move | bevel::MouseKind::Enter => {
                            let index = palette_cell_index(event.position, columns);
                            let graphic = index
                                .and_then(|index| state.rows.get(index))
                                .map(|(graphic, _)| *graphic);
                            let hint = match graphic {
                                Some(value) => {
                                    let base = if value == 0 {
                                        "Blank — no ground; overrides the fill tile"
                                    } else {
                                        // Tile labels are the stored palette entry.
                                        // Existing palette text names it as a tile.
                                        ""
                                    };
                                    if value == 0 {
                                        let uses = state.uses.get(&value).copied().unwrap_or(0);
                                        format!("{base} — {}", uses_phrase(uses))
                                    } else {
                                        let uses = state.uses.get(&value).copied().unwrap_or(0);
                                        format!("Tile {value} — {}", uses_phrase(uses))
                                    }
                                }
                                None => String::new(),
                            };
                            if state.hover_hint == hint {
                                return None;
                            }
                            state.hover_hint = hint.clone();
                            Some(Msg::Map(MapMsg::PaletteHint {
                                hint,
                                value: graphic,
                            }))
                        }
                        bevel::MouseKind::Leave => {
                            if state.hover_hint.is_empty() {
                                return None;
                            }
                            state.hover_hint.clear();
                            Some(Msg::Map(MapMsg::PaletteHint {
                                hint: String::new(),
                                value: None,
                            }))
                        }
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
                            let edit = if event.modifiers.command() {
                                MapEditMsg::ToggleGraphicMix {
                                    layer: layer.clone(),
                                    graphic,
                                }
                            } else {
                                MapEditMsg::SelectGraphicTile {
                                    layer: layer.clone(),
                                    graphic,
                                }
                            };
                            Some(Msg::Map(MapMsg::Edit {
                                doc: doc.clone(),
                                edit,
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
    let info_grid = grid.clone();
    let info_doc = doc_key.clone();
    let info_layer = def.key.clone();
    let selection_info = ui.add(
        content,
        Canvas::new()
            .focusable(true)
            .with_accessible_name("Palette selection")
            .with_accessible_description("Current palette selection")
            .align(Align::Bottom)
            .bounds(0, 0, width, SELECTION_INFO_HEIGHT)
            .on_key(move |event| {
                palette_key(
                    &info_grid,
                    &info_doc,
                    &info_layer,
                    PaletteKind::Graphic,
                    event,
                )
            }),
    );
    palette.grid = Some(grid.clone());
    palette.canvas = Some(canvas);
    palette.selection_info = Some(selection_info);
    palette.scroll = Some(scroll);

    // Seed images from the thumbnail cache and request missing ones.
    if let Some(thumbs) = thumbs {
        let mut state = grid.lock().unwrap_or_else(|error| error.into_inner());
        for &(graphic, resource) in &palette.graphic_entries {
            if graphic == 0 {
                continue;
            }
            let key =
                ThumbKey::new(def.gfx.clone(), resource, ThumbSize::Large32).with_layer(Some(def));
            let image = thumbs.get(&key).or_else(|| thumbs.request(key.clone()));
            if let Some(image) = image {
                state.thumbs.insert(graphic, image);
            }
        }
    }
    draw_graphic_canvas(ui, palette);
    draw_recent_canvas(ui, palette);
    ensure_selected_visible(ui, palette);
    let description = palette_description(palette, selected);
    update_palette_description(ui, palette, &description);
}

fn ensure_selected_visible(ui: &mut Ui<Msg>, palette: &PaletteUi) {
    let (Some(scroll), Some(grid)) = (palette.scroll, palette.grid.as_ref()) else {
        return;
    };
    let (rows, selected_index, columns) = {
        let state = grid.lock().unwrap_or_else(|error| error.into_inner());
        let index = state
            .rows
            .iter()
            .position(|(value, _)| *value == palette.grid_selected);
        (state.rows.len(), index, state.columns.max(1))
    };
    if let Some(index) = selected_index
        && index < rows
    {
        let band = (index / columns) as i32;
        let y = band * TILE_CELL;
        let height = ui.widget_rect(scroll).map_or(200, |rect| rect.height);
        let position = ui[scroll].scroll_position();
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
            ui[scroll].set_scroll_position(Point::new(0, target.max(0)));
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
    let position = ui[scroll].scroll_position();
    ui[scroll].set_scroll_position(Point::new(0, (position.y - delta).max(0)));
}

fn palette_cell_index(point: bevel::Point, columns: usize) -> Option<usize> {
    let x = point.x - GRID_PAD;
    let y = point.y - GRID_PAD;
    if x < 0 || y < 0 {
        return None;
    }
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
        let label = crate::display::enum_label(schema, &def.enum_name, variant);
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
    let width = palette.width;
    let grid = Arc::new(Mutex::new(GraphicGridState {
        rows: rows_values,
        thumbs,
        frames: HashMap::new(),
        frame: 0,
        animation_frames: 0,
        animated: false,
        hover_hint: String::new(),
        selected,
        labels: labels.clone(),
        columns: grid_columns_for(width),
        width,
        recent: edit.grid_recent.get(&def.key).cloned().unwrap_or_default(),
        mix: edit.grid_mix(&def.key).to_vec(),
        uses: palette.uses.clone(),
        previews: HashMap::new(),
        preview_source: None,
        preview_gfx: None,
        layer: None,
    }));
    palette.grid_label = def.label.clone();
    build_recent_canvas(
        ui,
        content,
        palette,
        doc_key,
        &def.key,
        PaletteKind::Grid,
        grid.clone(),
        width,
    );
    let scroll = ui.add(
        content,
        ScrollBox::new().align(Align::Client).bounds(0, 0, 0, 0),
    );
    let grid_for_mouse = grid.clone();
    let grid_for_key = grid.clone();
    let key_doc = doc_key.clone();
    let key_layer = def.key.clone();
    let canvas = ui.add(
        scroll,
        Canvas::new()
            .focusable(true)
            .with_accessible_name(def.label.clone())
            .with_accessible_description("Arrow keys choose a spec; Enter or Space selects it.")
            .bounds(
                0,
                0,
                grid_width_for(width),
                grid_canvas_height_for(width, rows.len()),
            )
            .on_key(move |event| {
                palette_key(
                    &grid_for_key,
                    &key_doc,
                    &key_layer,
                    PaletteKind::Grid,
                    event,
                )
            })
            .on_mouse({
                let doc = doc_key.clone();
                let layer = def.key.clone();
                move |event| {
                    let mut state = grid_for_mouse
                        .lock()
                        .unwrap_or_else(|error| error.into_inner());
                    let columns = state.columns.max(1);
                    match event.kind {
                        bevel::MouseKind::Down(bevel::MouseButton::Left) => {
                            let index = palette_cell_index(event.position, columns)?;
                            let value = state.rows.get(index).map(|(value, _)| *value)?;
                            let edit = if event.modifiers.command() {
                                MapEditMsg::ToggleGridMix {
                                    layer: layer.clone(),
                                    value,
                                }
                            } else {
                                MapEditMsg::SelectGridValue {
                                    layer: layer.clone(),
                                    value,
                                }
                            };
                            Some(Msg::Map(MapMsg::Edit {
                                doc: doc.clone(),
                                edit,
                            }))
                        }
                        bevel::MouseKind::Move | bevel::MouseKind::Enter => {
                            let value = palette_cell_index(event.position, columns)
                                .and_then(|index| state.rows.get(index))
                                .map(|(value, _)| *value);
                            let hint = match value {
                                Some(value) => {
                                    let label = state
                                        .labels
                                        .get(&value)
                                        .cloned()
                                        .unwrap_or_else(|| format!("Spec {value}"));
                                    let uses = state.uses.get(&value).copied().unwrap_or(0);
                                    format!("{label} — {}", uses_phrase(uses))
                                }
                                None => String::new(),
                            };
                            if state.hover_hint == hint {
                                return None;
                            }
                            state.hover_hint = hint.clone();
                            Some(Msg::Map(MapMsg::PaletteHint { hint, value }))
                        }
                        bevel::MouseKind::Leave => {
                            if state.hover_hint.is_empty() {
                                return None;
                            }
                            state.hover_hint.clear();
                            Some(Msg::Map(MapMsg::PaletteHint {
                                hint: String::new(),
                                value: None,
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
    let info_grid = grid.clone();
    let info_doc = doc_key.clone();
    let info_layer = def.key.clone();
    let selection_info = ui.add(
        content,
        Canvas::new()
            .focusable(true)
            .with_accessible_name("Palette selection")
            .with_accessible_description("Current palette selection")
            .align(Align::Bottom)
            .bounds(0, 0, width, SELECTION_INFO_HEIGHT)
            .on_key(move |event| {
                palette_key(&info_grid, &info_doc, &info_layer, PaletteKind::Grid, event)
            }),
    );
    palette.grid = Some(grid.clone());
    palette.canvas = Some(canvas);
    palette.selection_info = Some(selection_info);
    palette.scroll = Some(scroll);
    draw_graphic_canvas(ui, palette);
    draw_recent_canvas(ui, palette);
    ensure_selected_visible(ui, palette);
    let description = palette_description(palette, selected);
    update_palette_description(ui, palette, &description);
}

#[derive(Clone, Copy)]
enum PaletteKind {
    Graphic,
    Grid,
}

/// Handles palette grid keys: arrows/Home/End/Page keys select the next tile or
/// spec, Enter/Space select the current one, and plain tool letters switch tools.
fn palette_key(
    grid: &Arc<Mutex<GraphicGridState>>,
    doc: &DocKey,
    layer: &str,
    kind: PaletteKind,
    event: &bevel::KeyEvent,
) -> Option<Msg> {
    if !event.pressed {
        return None;
    }
    let plain = !event.modifiers.ctrl && !event.modifiers.alt && !event.modifiers.logo;
    if !plain {
        return None;
    }
    if let bevel::Key::Char(ch) = event.key
        && let Some(tool) = Tool::from_shortcut(ch)
    {
        return Some(Msg::Map(MapMsg::Edit {
            doc: doc.clone(),
            edit: MapEditMsg::SetTool(tool),
        }));
    }
    let selected = {
        let state = grid.lock().unwrap_or_else(|error| error.into_inner());
        if state.rows.is_empty() {
            return None;
        }
        let columns = state.columns.max(1);
        let last = state.rows.len() - 1;
        let current = state
            .rows
            .iter()
            .position(|(value, _)| *value == state.selected)
            .unwrap_or(0);
        let row = current / columns;
        let page_rows = 4usize;
        let target = match event.key {
            bevel::Key::Left => current.saturating_sub(1),
            bevel::Key::Right => (current + 1).min(last),
            bevel::Key::Up if row > 0 => current - columns,
            bevel::Key::Up => current,
            bevel::Key::Down => (current + columns).min(last),
            bevel::Key::Home => 0,
            bevel::Key::End => last,
            bevel::Key::PageUp => current.saturating_sub(columns * page_rows),
            bevel::Key::PageDown => (current + columns * page_rows).min(last),
            bevel::Key::Enter | bevel::Key::Space => current,
            _ => return None,
        };
        if target == current && !matches!(event.key, bevel::Key::Enter | bevel::Key::Space) {
            return None;
        }
        state.rows.get(target).map(|(value, _)| *value)?
    };
    let edit = match kind {
        PaletteKind::Graphic => MapEditMsg::SelectGraphicTile {
            layer: layer.to_owned(),
            graphic: selected,
        },
        PaletteKind::Grid => MapEditMsg::SelectGridValue {
            layer: layer.to_owned(),
            value: selected,
        },
    };
    Some(Msg::Map(MapMsg::Edit {
        doc: doc.clone(),
        edit,
    }))
}

fn palette_description(palette: &PaletteUi, value: i32) -> String {
    if let Some(grid) = &palette.grid {
        let state = grid.lock().unwrap_or_else(|error| error.into_inner());
        if !state.mix.is_empty() {
            let noun = if palette.grid_entries.is_empty() {
                "tiles"
            } else {
                "specs"
            };
            return format!("Mix of {} {noun}", state.mix.len());
        }
    }
    if palette.grid_entries.is_empty() {
        if value == 0 {
            "Blank — no ground; overrides the fill tile".to_owned()
        } else {
            format!("Tile {value}")
        }
    } else {
        palette
            .grid
            .as_ref()
            .and_then(|grid| {
                grid.lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .labels
                    .get(&value)
                    .cloned()
            })
            .unwrap_or_else(|| format!("Spec {value}"))
    }
}

fn update_palette_description(ui: &mut Ui<Msg>, palette: &mut PaletteUi, description: &str) {
    let label = palette.grid_label.clone();
    palette.grid_description = description.to_owned();
    if let Some(canvas) = palette.canvas {
        let name = if description.is_empty() {
            label.clone()
        } else {
            format!("{label}: {description}")
        };
        ui[canvas].set_accessible_name(name.clone());
        ui[canvas].set_accessible_description(name);
    }
    if let Some(info) = palette.selection_info {
        let name = if description.is_empty() {
            format!("{label} selection")
        } else {
            format!("{label} selection: {description}")
        };
        ui[info].set_accessible_name(name.clone());
        ui[info].set_accessible_description(name);
        draw_selection_info(ui, palette);
    }
    if let Some(grid) = &palette.grid {
        let mut state = grid.lock().unwrap_or_else(|error| error.into_inner());
        state.hover_hint = description.to_owned();
    }
}

/// Applies one hovered palette cell to the dock's preview strip.
pub fn set_hover(ui: &mut Ui<Msg>, palette: &mut PaletteUi, value: Option<i32>, hint: &str) {
    palette.hovered = value;
    palette.hover_hint = hint.to_owned();
    if let Some(info) = palette.selection_info {
        let description = if hint.is_empty() {
            "Current palette selection".to_owned()
        } else {
            hint.to_owned()
        };
        ui[info].set_accessible_description(description);
    }
    draw_selection_info(ui, palette);
}

fn describe_value(palette: &PaletteUi, value: i32) -> String {
    if palette.grid_entries.is_empty() {
        if value == 0 {
            "Blank — no ground; overrides the fill tile".to_owned()
        } else {
            format!("Tile {value}")
        }
    } else {
        palette
            .grid
            .as_ref()
            .and_then(|grid| {
                grid.lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .labels
                    .get(&value)
                    .cloned()
            })
            .unwrap_or_else(|| format!("Spec {value}"))
    }
}

fn ellipsize_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_owned();
    }
    let mut out: String = text.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('\u{2026}');
    out
}

fn draw_selection_info(ui: &mut Ui<Msg>, palette: &PaletteUi) {
    let Some(info) = palette.selection_info else {
        return;
    };
    let width = palette.width.max(160);
    let hovered = palette.hovered;
    let target = hovered.or(Some(palette.grid_selected));
    let (image, blank, uses) = match (&palette.grid, target) {
        (Some(grid), Some(value)) => {
            let mut state = grid.lock().unwrap_or_else(|error| error.into_inner());
            let preview = if value == 0 {
                None
            } else {
                state
                    .preview_image(value)
                    .or_else(|| state.image(value).cloned())
            };
            (
                preview,
                value == 0,
                state.uses.get(&value).copied().unwrap_or(0),
            )
        }
        _ => (None, false, 0),
    };
    let title = match (hovered, target) {
        (Some(value), _) => describe_value(palette, value),
        (None, Some(value)) if !palette.grid_description.is_empty() => {
            format!("Selected: {}", describe_value(palette, value))
        }
        (None, _) if !palette.grid_description.is_empty() => {
            format!("Selected: {}", palette.grid_description)
        }
        _ => "Selected: —".to_owned(),
    };
    let detail = if target.is_some() {
        let phrase = uses_phrase(uses);
        let mut chars = phrase.chars();
        match chars.next() {
            Some(first) => format!("{}{}", first.to_ascii_uppercase(), chars.as_str()),
            None => String::new(),
        }
    } else {
        String::new()
    };
    let max_chars = (((width - 84).max(48)) / 6) as usize;
    let title = ellipsize_chars(&title, max_chars);
    let detail = ellipsize_chars(&detail, max_chars);
    let scheme = ui.scheme().clone();
    let colors = AppColors::from_scheme(&scheme);
    let face = scheme.button_face;
    let text_color = scheme.window_text;
    let detail_color = colors.code_comment;
    let line = scheme.button_shadow;
    let blank_outline = colors.curve_axis;
    let blank_hatch = colors.curve_grid;
    ui[info].draw(move |d| {
        d.fill_rect(Rect::new(0, 0, width, SELECTION_INFO_HEIGHT), face);
        d.line(Point::new(0, 0), Point::new(width, 0), line);
        let preview = Rect::new(6, (SELECTION_INFO_HEIGHT - 48) / 2, 56, 48);
        if blank {
            draw_blank_tile_rect(d, preview, blank_outline, blank_hatch);
        } else if let Some(image) = &image {
            let iw = f64::from(image.width().max(1));
            let ih = f64::from(image.height().max(1));
            let scale = (f64::from(preview.width) / iw).min(f64::from(preview.height) / ih);
            let w = ((iw * scale).round() as i32).clamp(1, preview.width);
            let h = ((ih * scale).round() as i32).clamp(1, preview.height);
            let dest = Rect::new(
                preview.x + (preview.width - w) / 2,
                preview.y + (preview.height - h) / 2,
                w,
                h,
            );
            d.image_stretched(dest, image);
        }
        d.text(Point::new(70, 10), title, text_color);
        if !detail.is_empty() {
            d.text(Point::new(70, 28), detail, detail_color);
        }
    });
}

const FORM_LABEL_X: i32 = 6;
const FORM_LABEL_WIDTH: i32 = 94;
const FORM_CONTROL_X: i32 = 102;
const HELP_STRIP_HEIGHT: i32 = 76;

#[derive(Debug)]
struct ChestFields<'a> {
    key: Option<&'a Field>,
    slot: &'a Field,
    item: &'a Field,
    amount: &'a Field,
    time: &'a Field,
}

fn chest_fields<'a>(def: &'a EntityLayerDef, record: &Record) -> Option<ChestFields<'a>> {
    let mut key = None;
    let mut slot = None;
    let mut item = None;
    let mut amount = None;
    let mut time = None;
    for field in &def.fields {
        if field.reserved || !field.applies_to(record) {
            continue;
        }
        let presentation = field.presentation_for(record);
        if presentation
            .roles
            .iter()
            .any(|role| matches!(role, Role::CoordX(_) | Role::CoordY(_) | Role::CoordMap(_)))
        {
            continue;
        }
        if presentation.lookup.is_some() && presentation.reference.is_none() {
            if key.is_none() {
                key = Some(field);
            }
            continue;
        }
        if matches!(field.ty, FieldType::Int { .. }) && field.reference.is_some() {
            if item.is_none() {
                item = Some(field);
            }
            continue;
        }
        if field.role(&Role::Amount) {
            if amount.is_none() {
                amount = Some(field);
            }
            continue;
        }
        if presentation
            .widget
            .as_deref()
            .is_some_and(|widget| widget == "slot" || widget.starts_with("slot:"))
        {
            if slot.is_none() {
                slot = Some(field);
            }
            continue;
        }
        if presentation
            .unit
            .as_deref()
            .is_some_and(|unit| !unit.trim().is_empty())
            && time.is_none()
        {
            time = Some(field);
        }
    }
    Some(ChestFields {
        key,
        slot: slot?,
        item: item?,
        amount: amount?,
        time: time?,
    })
}

fn layer_help_default(def: &EntityLayerDef) -> (String, String) {
    match def.role.as_deref() {
        Some("npc_spawn") => (
            def.label.clone(),
            "Spawns copies of the chosen NPC here. Behavior controls movement; static NPCs use Direction."
                .to_owned(),
        ),
        Some("item_spawn") => (
            def.label.clone(),
            "One key unlocks the whole chest. Each slot refills with a random pick."
                .to_owned(),
        ),
        Some("warp") => (
            def.label.clone(),
            "Walking onto this tile warps to the destination. Pick a map and tile, then set the level or door."
                .to_owned(),
        ),
        Some("sign") => (
            def.label.clone(),
            "Title and message appear in the sign window when a player clicks the sign."
                .to_owned(),
        ),
        Some("door_key") => (
            crate::display::entity_layer_label(def),
            "Old-format door keys kept for compatibility; pick the key item needed on this tile."
                .to_owned(),
        ),
        _ => (def.label.clone(), String::new()),
    }
}

fn install_help_strip(
    ui: &mut Ui<Msg>,
    content: Handle<Panel>,
    palette: &mut PaletteUi,
    title: &str,
    body: &str,
) {
    let width = palette.width.max(120);
    let pane = ui.add(
        content,
        Panel::new()
            .bevel_outer(Bevel::None)
            .align(Align::Bottom)
            .bounds(0, 0, width, HELP_STRIP_HEIGHT),
    );
    let window = ui.scheme().window;
    let shadow = ui.scheme().button_shadow;
    let background = ui.add(
        pane,
        Canvas::new()
            .align(Align::Client)
            .color(window)
            .bounds(0, 0, width, HELP_STRIP_HEIGHT),
    );
    ui[background].draw(move |drawing| {
        drawing.line(Point::new(4, 0), Point::new(width - 4, 0), shadow);
    });
    let title_label = ui.add(
        pane,
        Label::new(title)
            .bold(true)
            .auto_size(false)
            .show_accel_char(false)
            .bounds(8, 4, (width - 16).max(40), 14),
    );
    let body_label = ui.add(
        pane,
        Label::new(body)
            .auto_size(false)
            .word_wrap(true)
            .show_accel_char(false)
            .bounds(
                8,
                20,
                (width - 16).max(40),
                (HELP_STRIP_HEIGHT - 24).max(10),
            ),
    );
    palette.help_title = Some(title_label);
    palette.help_body = Some(body_label);
    palette.help_default = (title.to_owned(), body.to_owned());
}

fn add_help_entry(
    palette: &mut PaletteUi,
    title: impl Into<String>,
    body: impl Into<String>,
    widgets: &[bevel::WidgetId],
) {
    if widgets.is_empty() {
        return;
    }
    palette.help_entries.push(HelpEntry {
        widgets: widgets.to_vec(),
        title: title.into(),
        body: body.into(),
    });
}

fn update_help_strip(ui: &mut Ui<Msg>, palette: &PaletteUi) {
    let (Some(title_label), Some(body_label)) = (palette.help_title, palette.help_body) else {
        return;
    };
    let find = |id: bevel::WidgetId| {
        palette
            .help_entries
            .iter()
            .find(|entry| entry.widgets.contains(&id))
    };
    let entry = ui
        .focused()
        .and_then(find)
        .or_else(|| ui.hovered().and_then(find));
    let (title, body) = match entry {
        Some(entry) => (entry.title.clone(), entry.body.clone()),
        None => palette.help_default.clone(),
    };
    if ui[title_label].caption() != title {
        ui[title_label].set_caption(&title);
    }
    ui[title_label].set_visible(!title.is_empty());
    if ui[body_label].caption() != body {
        ui[body_label].set_caption(&body);
    }
    ui[body_label].set_visible(!body.is_empty());
}

fn lookup_icon(
    project: &Project,
    thumbs: Option<&ThumbService>,
    table: &str,
    key: Option<&Key>,
) -> (Image, Option<ThumbKey>) {
    let fallback = eostudio::table_icons::table_icon_in(Some(project), table);
    let icon_key = key.and_then(|key| {
        let record = project.tables.get(table)?.get(key)?;
        eostudio::thumbs::record_icon(project, table, record)
    });
    let image = match (&icon_key, thumbs) {
        (Some(key), Some(service)) => service
            .get(key)
            .or_else(|| service.request(key.clone()))
            .unwrap_or_else(|| fallback.clone()),
        _ => fallback,
    };
    (image, icon_key)
}

fn bind_link_icon(
    palette: &mut PaletteUi,
    link: Handle<LinkLabel<Msg>>,
    icon_key: Option<ThumbKey>,
) {
    if let Some(key) = icon_key {
        palette.icon_links.entry(key).or_default().push(link);
    }
}

fn ref_target(
    project: &Project,
    table: &str,
    value: Option<&Value>,
) -> (String, Option<Key>, bool) {
    match value {
        Some(Value::Ref(RefValue::Key(key))) => (
            crate::map_doc::record_display_name(project, table, key),
            Some(key.clone()),
            false,
        ),
        Some(Value::Ref(RefValue::Dangling(id))) => (format!("#{id}"), None, true),
        Some(Value::Int(number)) if *number > 0 => {
            let key = project
                .lock
                .table(table)
                .and_then(|lock| lock.key_of(*number as u32));
            match key {
                Some(key) => (
                    crate::map_doc::record_display_name(project, table, key),
                    Some(key.clone()),
                    false,
                ),
                None => (format!("#{number}"), None, true),
            }
        }
        _ => ("(none)".to_owned(), None, false),
    }
}

fn lookup_display(
    project: &Project,
    lookup: &FieldLookup,
    current: Option<i64>,
) -> (String, Option<Key>, bool, Vec<Option<i64>>, Vec<String>) {
    let entries = lookup_choices(project, lookup);
    let mut labels = vec!["(none)".to_owned()];
    let mut values = vec![None];
    for entry in &entries {
        labels.push(entry.label.clone());
        values.push(Some(entry.value));
    }
    let raw = current.unwrap_or(0);
    if raw == 0 {
        return ("(none)".to_owned(), None, false, values, labels);
    }
    match entries.iter().find(|entry| entry.value == raw) {
        Some(entry) => (
            entry.label.clone(),
            Some(entry.key.clone()),
            false,
            values,
            labels,
        ),
        None => (format!("#{raw}"), None, true, values, labels),
    }
}

fn int_bounds_for(field: &Field, presentation: &FieldPresentation) -> (i64, i64) {
    presentation
        .int_bounds()
        .unwrap_or_else(|| int_field_bounds(field))
}

#[allow(clippy::too_many_arguments)]
fn add_numeric_control(
    ui: &mut Ui<Msg>,
    palette: &mut PaletteUi,
    parent: Handle<Panel>,
    doc_key: &DocKey,
    layer_key: &str,
    path: &str,
    map_key: &str,
    field: &Field,
    presentation: &FieldPresentation,
    value: Option<&Value>,
    record_index: Option<usize>,
    help: &str,
    coord_bounds: Option<(i64, i64)>,
    x: i32,
    y: i32,
    width: i32,
) -> Vec<bevel::WidgetId> {
    let number = match value {
        Some(Value::Int(number)) => *number,
        _ => 0,
    };
    let (range_min, range_max) =
        coord_bounds.unwrap_or_else(|| int_bounds_for(field, presentation));
    let min_bound = range_min.min(number);
    let max_bound = range_max.max(number);
    let min_i32 = i32::try_from(min_bound).unwrap_or(i32::MIN / 2);
    let max_i32 = i32::try_from(max_bound).unwrap_or(i32::MAX / 2);
    let number_i32 =
        i32::try_from(number.clamp(i64::from(min_i32), i64::from(max_i32))).unwrap_or(min_i32);
    let unit = presentation
        .unit
        .clone()
        .filter(|unit| !unit.trim().is_empty());
    let range_text = crate::editor::record::field_range_label(field, Some((range_min, range_max)));
    let range_hint = crate::editor::record::field_range_hint(field, Some((range_min, range_max)));

    let mut remaining = width;
    let mut unit_width = 0;
    if let Some(unit) = &unit {
        unit_width = (ui.text_size(unit, false).width + 2).max(1);
        remaining -= unit_width + 4;
    }
    let mut range_width = 0;
    if let Some(range) = &range_text {
        range_width = (ui.text_size(range, false).width + 2).max(1);
        remaining -= range_width + 4;
    }
    let spin_width = remaining.max(54);
    let spin = ui.add(
        parent,
        SpinEdit::new()
            .range(min_i32, max_i32)
            .with_value(number_i32)
            .with_accessible_name(crate::editor::record::field_label(field))
            .with_hint(crate::editor::record::compact_field_hint(help))
            .with_accessible_description(help.to_owned())
            .bounds(x, y, spin_width, 21)
            .on_change({
                let doc = doc_key.clone();
                let layer = layer_key.to_owned();
                let path = path.to_owned();
                move |value| {
                    let value = i64::from(value);
                    let edit = match record_index {
                        Some(index) => MapEditMsg::StampIntAt {
                            layer: layer.clone(),
                            path: path.clone(),
                            value,
                            index,
                        },
                        None => MapEditMsg::StampInt {
                            layer: layer.clone(),
                            path: path.clone(),
                            value,
                        },
                    };
                    Msg::Map(MapMsg::Edit {
                        doc: doc.clone(),
                        edit,
                    })
                }
            }),
    );
    palette.int_bindings.push(NumericBinding {
        record: record_index,
        path: path.to_owned(),
        handle: spin,
    });
    palette.stamp_ints.insert(map_key.to_owned(), spin);
    let mut widgets = vec![spin.id()];
    let mut cursor_x = x + spin_width + 4;
    if let Some(unit) = unit {
        let label = ui.add(
            parent,
            Label::new(unit)
                .show_accel_char(false)
                .with_hint(crate::editor::record::compact_field_hint(help))
                .with_accessible_description(help.to_owned())
                .bounds(cursor_x, y + 4, unit_width, 14),
        );
        widgets.push(label.id());
        cursor_x += unit_width + 4;
    }
    if let Some(range) = range_text {
        let label = ui.add(
            parent,
            Label::new(range)
                .show_accel_char(false)
                .text_color(ColorRole::GrayText)
                .with_hint(range_hint)
                .bounds(cursor_x, y + 4, range_width, 14),
        );
        widgets.push(label.id());
    }
    widgets
}

#[allow(clippy::too_many_arguments)]
fn add_lookup_control(
    ui: &mut Ui<Msg>,
    palette: &mut PaletteUi,
    parent: Handle<Panel>,
    doc_key: &DocKey,
    layer_key: &str,
    field_path: &str,
    lookup: &FieldLookup,
    current: Option<&Value>,
    x: i32,
    y: i32,
    width: i32,
    help: &str,
    project: &Project,
    thumbs: Option<&ThumbService>,
) -> (Handle<LinkLabel<Msg>>, Handle<Button<Msg>>) {
    let raw = match current {
        Some(Value::Int(number)) => Some(*number),
        _ => None,
    };
    let (caption, item_key, broken, values, labels) = lookup_display(project, lookup, raw);
    let (image, icon_key) = lookup_icon(project, thumbs, &lookup.table, item_key.as_ref());
    let pick_msg = MapEditMsg::StampLookupPick {
        layer: layer_key.to_owned(),
        path: field_path.to_owned(),
        lookup: lookup.clone(),
    };
    let click_msg = match &item_key {
        Some(key) => Msg::Map(MapMsg::Edit {
            doc: doc_key.clone(),
            edit: MapEditMsg::OpenRecord {
                table: lookup.table.clone(),
                key: key.clone(),
            },
        }),
        None => Msg::Map(MapMsg::Edit {
            doc: doc_key.clone(),
            edit: pick_msg.clone(),
        }),
    };
    ui.add(
        parent,
        Panel::new()
            .bevel_outer(Bevel::None)
            .field(true)
            .bounds(x, y, width, 21),
    );
    let plain = caption == "(none)";
    let mut link = LinkLabel::new(caption)
        .with_hint(crate::editor::record::compact_field_hint(help))
        .with_accessible_description(help.to_owned())
        .bounds(x + 5, y + 1, (width - 28).max(40), 18)
        .on_click(click_msg);
    if plain {
        link = link.text_color(ColorRole::WindowText);
    } else {
        link = link.image(image);
    }
    if broken {
        link = link.text_color(ColorRole::ErrorText);
    }
    let link = ui.add(parent, link);
    let drop = ui.add(
        parent,
        Button::new("")
            .frameless(true)
            .image(crate::art::drop_arrow())
            .with_hint("Choose a key item")
            .bounds(x + width - 22, y, 22, 21)
            .on_click(Msg::Map(MapMsg::Edit {
                doc: doc_key.clone(),
                edit: pick_msg,
            })),
    );
    palette
        .stamp_lookup_links
        .insert(format!("{layer_key}|{field_path}"), link);
    palette
        .stamp_lookup_values
        .insert(field_path.to_owned(), values);
    palette
        .stamp_lookup_labels
        .insert(field_path.to_owned(), labels);
    bind_link_icon(palette, link, icon_key);
    (link, drop)
}

/// Chest slot limit from the schema's `widget = "slot:<n>"` presentation
/// hint. The original server, EOSERV and REOSERV all default to five slots
/// (0-based 0-4 in EMF); the hint lets a project schema override it.
fn chest_slot_limit(presentation: &FieldPresentation) -> usize {
    presentation
        .widget
        .as_deref()
        .and_then(|widget| {
            widget
                .strip_prefix("slot")
                .and_then(|rest| rest.strip_prefix(':'))
        })
        .and_then(|limit| limit.trim().parse::<usize>().ok())
        .unwrap_or(5)
        .clamp(1, 252)
}

fn stamp_map_key(path: &str, record_index: usize, multi: bool) -> String {
    if multi && record_index > 0 {
        format!("{path}#{record_index}")
    } else {
        path.to_owned()
    }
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
    let chest_spec = if def.role.as_deref() == Some("item_spawn") {
        stamp
            .records
            .first()
            .and_then(|record| chest_fields(def, record))
    } else {
        None
    };
    if def.stack && chest_spec.is_none() {
        build_stack_list(
            ui,
            palette,
            content,
            doc_key,
            def,
            stamp,
            selected_index,
            project,
            thumbs,
            schema,
        );
    }
    let mode_title = crate::map_edit::entity_edit::mode_title(edit, schema);
    if def.role.as_deref() == Some("sign") {
        let Some(record) = stamp.selected_record() else {
            return;
        };
        build_sign_form(
            ui,
            palette,
            content,
            doc_key,
            def,
            record,
            schema,
            mode_title.as_deref(),
        );
        return;
    }
    if let Some(spec) = &chest_spec {
        build_chest_form(
            ui,
            palette,
            content,
            doc_key,
            def,
            spec,
            stamp,
            project,
            thumbs,
            mode_title.as_deref(),
        );
        return;
    }
    let Some(record) = stamp.selected_record() else {
        return;
    };
    let (default_title, default_body) = layer_help_default(def);
    let default_title = mode_title.unwrap_or(default_title);
    let width = palette.width.max(120);
    let form_width = (width - 24).max(160);
    let control_width = (form_width - FORM_CONTROL_X - 4).max(40);
    install_help_strip(ui, content, palette, &default_title, &default_body);
    let scroll = ui.add(
        content,
        ScrollBox::new().align(Align::Client).bounds(0, 0, width, 0),
    );
    palette.scroll = Some(scroll);
    let mut fields = Vec::new();
    collect_stamp_fields(&def.fields, "", "", record, project, &mut fields, true);
    let form = ui.add(
        scroll,
        Panel::new()
            .bevel_outer(Bevel::None)
            .bounds(0, 0, form_width, 48),
    );
    let coord_axis = |field: &StampField| -> Option<(CoordAxisKind, Option<String>)> {
        field
            .field
            .presentation_for(record)
            .roles
            .iter()
            .find_map(|role| match role {
                Role::CoordX(group) => Some((CoordAxisKind::X, group.clone())),
                Role::CoordY(group) => Some((CoordAxisKind::Y, group.clone())),
                _ => None,
            })
    };
    let mut y = 4;
    let mut index = 0;
    while index < fields.len() {
        let stamp_field = &fields[index];
        let presentation = stamp_field.field.presentation_for(record);
        let pair_next = index + 1 < fields.len()
            && match (coord_axis(stamp_field), coord_axis(&fields[index + 1])) {
                (Some((CoordAxisKind::X, x_group)), Some((CoordAxisKind::Y, y_group))) => {
                    x_group == y_group
                }
                _ => false,
            };
        if pair_next {
            // Coordinate X/Y pairs stay side by side even in the narrow palette:
            // full labels share the top line and both spin boxes sit on the
            // next line in equal halves.
            let gap = 6;
            let usable = form_width - 2 * FORM_LABEL_X;
            let cell_w = ((usable - gap) / 2).max(1);
            for offset in 0..2 {
                let field = &fields[index + offset];
                let presentation = field.field.presentation_for(record);
                let cell_x = FORM_LABEL_X + offset as i32 * (cell_w + gap);
                let help = presentation_help(&presentation);
                let label = ui.add(
                    form,
                    Label::new(format!("{}:", field.label))
                        .show_accel_char(false)
                        .with_hint(crate::editor::record::compact_field_hint(&help))
                        .with_accessible_description(help.clone())
                        .bounds(cell_x, y + 2, cell_w, 14),
                );
                let value = record_value_path(record, &field.path).cloned();
                build_stamp_field(
                    ui,
                    palette,
                    form,
                    doc_key,
                    def,
                    field,
                    &presentation,
                    value.as_ref(),
                    y + 17,
                    schema,
                    project,
                    thumbs,
                    label,
                    &help,
                    cell_x,
                    cell_w,
                );
            }
            y += 42;
            index += 2;
            continue;
        }
        let label_text = format!("{}:", stamp_field.label);
        let help = presentation_help(&presentation);
        let label = ui.add(
            form,
            Label::new(label_text.as_str())
                .show_accel_char(false)
                .with_hint(crate::editor::record::compact_field_hint(&help))
                .with_accessible_description(help.clone())
                .bounds(FORM_LABEL_X, y + 3, FORM_LABEL_WIDTH, 14),
        );
        let value = record_value_path(record, &stamp_field.path).cloned();
        let extra = build_stamp_field(
            ui,
            palette,
            form,
            doc_key,
            def,
            stamp_field,
            &presentation,
            value.as_ref(),
            y,
            schema,
            project,
            thumbs,
            label,
            &help,
            FORM_CONTROL_X,
            control_width,
        );
        y += 24 * (1 + extra);
        index += 1;
    }
    ui[form].set_bounds(0, 0, form_width, (y + 4).max(48));
}

#[allow(clippy::too_many_arguments)]
fn build_stack_list(
    ui: &mut Ui<Msg>,
    palette: &mut PaletteUi,
    content: Handle<Panel>,
    doc_key: &DocKey,
    def: &EntityLayerDef,
    stamp: &crate::map_edit::StampState,
    selected_index: usize,
    project: &Project,
    thumbs: Option<&ThumbService>,
    _schema: &Schema,
) {
    let width = palette.width.max(120);
    let stamp_panel = ui.add(
        content,
        Panel::new()
            .bevel_outer(Bevel::None)
            .align(Align::Top)
            .bounds(0, 0, width, 78),
    );
    let rows_records = stamp.records.clone();
    let mut images = ImageList::new(16, 16);
    let mut table_fallbacks: HashMap<String, usize> = HashMap::new();
    let mut stamp_rows = Vec::with_capacity(rows_records.len());
    for (index, record) in rows_records.iter().enumerate() {
        let (caption, icon_key, table) = stamp_entry(def, record, project, index);
        let fallback_image = *table_fallbacks.entry(table.clone()).or_insert_with(|| {
            images.push(eostudio::table_icons::table_icon_in(Some(project), &table))
        });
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
        stamp_panel,
        ListView::new()
            .with_style(ListViewStyle::List)
            .show_header(false)
            .row_select(true)
            .hide_selection(false)
            .with_images(palette.images.clone())
            .bounds(8, 2, (width - 16).max(40), 48)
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
    ui[list].set_selected(Some(selected_index));
    palette.list = Some(list);
    let add_caption = add_caption(def);
    ui.add(
        stamp_panel,
        Button::new(add_caption.as_str())
            .with_hint("Add another entry to this stack")
            .bounds(8, 54, 92, 20)
            .on_click(Msg::Map(MapMsg::Edit {
                doc: doc_key.clone(),
                edit: MapEditMsg::AddStampRecord {
                    layer: def.key.clone(),
                },
            })),
    );
    ui.add(
        stamp_panel,
        Button::new("Remove")
            .with_hint("Remove the selected entry")
            .bounds(104, 54, 76, 20)
            .on_click(Msg::Map(MapMsg::Edit {
                doc: doc_key.clone(),
                edit: MapEditMsg::RemoveStampRecord {
                    layer: def.key.clone(),
                    index: selected_index,
                },
            })),
    );
}

#[allow(clippy::too_many_arguments)]
fn build_chest_form(
    ui: &mut Ui<Msg>,
    palette: &mut PaletteUi,
    content: Handle<Panel>,
    doc_key: &DocKey,
    def: &EntityLayerDef,
    spec: &ChestFields<'_>,
    stamp: &crate::map_edit::StampState,
    project: &Project,
    thumbs: Option<&ThumbService>,
    mode_title: Option<&str>,
) {
    let (default_title, default_body) = layer_help_default(def);
    let default_title = mode_title.map(str::to_owned).unwrap_or(default_title);
    let width = palette.width.max(120);
    let form_width = (width - 24).max(160);
    let control_width = (form_width - FORM_CONTROL_X - 4).max(40);
    install_help_strip(ui, content, palette, &default_title, &default_body);
    let scroll = ui.add(
        content,
        ScrollBox::new().align(Align::Client).bounds(0, 0, width, 0),
    );
    palette.scroll = Some(scroll);
    let form = ui.add(
        scroll,
        Panel::new()
            .bevel_outer(Bevel::None)
            .bounds(0, 0, form_width, 48),
    );
    let first = stamp.records.first().cloned().unwrap_or_default();
    let mut y = 4;

    // One Key picker for the whole chest; it writes every record.
    if let Some(key_field) = spec.key {
        let key_pres = key_field.presentation_for(&first);
        let key_help = presentation_help(&key_pres);
        let key_label_text = presentation_label(key_field, &key_pres);
        let label = ui.add(
            form,
            Label::new(format!("{key_label_text}:"))
                .show_accel_char(false)
                .with_hint(crate::editor::record::compact_field_hint(&key_help))
                .with_accessible_description(key_help.clone())
                .bounds(FORM_LABEL_X, y + 3, FORM_LABEL_WIDTH, 14),
        );
        if let Some(lookup) = &key_pres.lookup {
            let current = first.get(&key_field.name);
            let (link, drop) = add_lookup_control(
                ui,
                palette,
                form,
                doc_key,
                &def.key,
                &key_field.name,
                lookup,
                current,
                FORM_CONTROL_X,
                y,
                control_width,
                &key_help,
                project,
                thumbs,
            );
            add_help_entry(
                palette,
                key_label_text,
                key_help,
                &[label.id(), link.id(), drop.id()],
            );
        }
        y += 26;
    }

    let slot_pres = spec.slot.presentation_for(&first);
    let slot_min = match &spec.slot.ty {
        FieldType::Int { min, .. } => *min,
        _ => 0,
    };
    let slot_limit = chest_slot_limit(&slot_pres);
    let slot_max = slot_min + slot_limit as i64 - 1;
    let slot_title = presentation_label(spec.slot, &slot_pres);
    let slot_help = presentation_help(&slot_pres);
    let slots_label = ui.add(
        form,
        Label::new("Slots")
            .bold(true)
            .show_accel_char(false)
            .with_hint(crate::editor::record::compact_field_hint(&slot_help))
            .with_accessible_description(slot_help.clone())
            .bounds(FORM_LABEL_X, y + 2, 60, 14),
    );
    let max_label = ui.add(
        form,
        Label::new(format!("max {slot_limit} slots"))
            .show_accel_char(false)
            .text_color(ColorRole::GrayText)
            .with_hint("Server slot limit (default 5)")
            .with_accessible_description(
                "Server slot limit (default 5; EOSERV and REOSERV can configure it); slots are stored 0-based and shown 1-based",
            )
            .bounds(form_width - 6 - 84, y + 3, 84, 14),
    );
    add_help_entry(
        palette,
        format!("{slot_title}s"),
        slot_help.clone(),
        &[slots_label.id(), max_label.id()],
    );
    y += 18;
    let rng_label = ui.add(
        form,
        Label::new("When a slot refills, the server picks one of its items at random.")
            .show_accel_char(false)
            .word_wrap(true)
            .auto_size(false)
            .text_color(ColorRole::GrayText)
            .bounds(FORM_LABEL_X, y, form_width - 12, 28),
    );
    add_help_entry(
        palette,
        format!("{slot_title}s"),
        "When an empty slot's refill time is up, the server picks one of its items at random. The original server rolls among up to 4 items per slot; EOSERV and REOSERV roll among every item in the slot.",
        &[rng_label.id()],
    );
    y += 32;

    let mut slots: BTreeMap<i64, Vec<usize>> = BTreeMap::new();
    for (index, record) in stamp.records.iter().enumerate() {
        let slot_value = crate::map_edit::record_value_path(record, &spec.slot.name)
            .and_then(eostudio_core::map_model::value_i32)
            .map(i64::from)
            .unwrap_or(slot_min);
        slots.entry(slot_value).or_default().push(index);
    }
    if slots.is_empty() {
        slots.insert(slot_min, Vec::new());
    }
    let card_x = 10;
    let card_w = form_width - card_x - 4;
    let item_label_width = 34;
    for (slot_value, records) in &slots {
        let slot_heading = format!("{} {}", slot_title, slot_value + 1);
        let slot_label = ui.add(
            form,
            Label::new(slot_heading)
                .bold(true)
                .show_accel_char(false)
                .with_hint(crate::editor::record::compact_field_hint(&slot_help))
                .with_accessible_description(slot_help.clone())
                .bounds(card_x, y + 2, 110, 14),
        );
        let add_item = ui.add(
            form,
            Button::new("Add Item")
                .with_hint("Add another alternative item to this slot")
                .bounds(form_width - 8 - 72, y, 72, 19)
                .on_click(Msg::Map(MapMsg::Edit {
                    doc: doc_key.clone(),
                    edit: MapEditMsg::AddStampCandidate {
                        layer: def.key.clone(),
                        path: spec.slot.name.clone(),
                        value: *slot_value,
                    },
                })),
        );
        add_help_entry(
            palette,
            slot_title.clone(),
            slot_help.clone(),
            &[slot_label.id(), add_item.id()],
        );
        y += 20;
        for record_index in records {
            let record = &stamp.records[*record_index];
            let item_pres = spec.item.presentation_for(record);
            let item_help = presentation_help(&item_pres);
            let item_title = presentation_label(spec.item, &item_pres);
            let table = match &item_pres.reference {
                Some(FieldRef::Table(table)) => table.clone(),
                _ => String::new(),
            };
            let (caption, item_key, broken) =
                ref_target(project, &table, record.get(&spec.item.name));
            let empty_item = item_key.is_none() && !broken;
            let caption = if empty_item {
                "Choose item\u{2026}".to_owned()
            } else {
                caption
            };
            let (image, icon_key) = lookup_icon(project, thumbs, &table, item_key.as_ref());
            let pick_msg = MapEditMsg::StampRefPickAt {
                layer: def.key.clone(),
                path: spec.item.name.clone(),
                table: table.clone(),
                filter: None,
                index: *record_index,
            };
            let click_msg = match &item_key {
                Some(key) => Msg::Map(MapMsg::Edit {
                    doc: doc_key.clone(),
                    edit: MapEditMsg::OpenRecord {
                        table: table.clone(),
                        key: key.clone(),
                    },
                }),
                None => Msg::Map(MapMsg::Edit {
                    doc: doc_key.clone(),
                    edit: pick_msg.clone(),
                }),
            };
            let item_label = ui.add(
                form,
                Label::new(format!("{item_title}:"))
                    .show_accel_char(false)
                    .with_hint(crate::editor::record::compact_field_hint(&item_help))
                    .with_accessible_description(item_help.clone())
                    .bounds(card_x, y + 3, item_label_width, 14),
            );
            let link_x = card_x + item_label_width + 2;
            let remove_x = card_x + card_w - 18;
            let drop_width = 22;
            let frame_x = (link_x - 4).max(card_x);
            let frame_right = (remove_x - 3).max(link_x + 40);
            let drop_x = (frame_right - 2 - drop_width).max(link_x + 20);
            let link_width = (drop_x - 2 - link_x).max(20);
            ui.add(
                form,
                Panel::new().bevel_outer(Bevel::None).field(true).bounds(
                    frame_x,
                    y,
                    frame_right - frame_x,
                    21,
                ),
            );
            let plain = caption == "(none)";
            let mut link = LinkLabel::new(caption)
                .with_hint(crate::editor::record::compact_field_hint(&item_help))
                .with_accessible_description(item_help.clone())
                .bounds(link_x, y + 1, link_width, 18)
                .on_click(click_msg);
            if plain {
                link = link.text_color(ColorRole::WindowText);
            } else {
                link = link.image(image);
            }
            if broken {
                link = link.text_color(ColorRole::ErrorText);
            }
            let link = ui.add(form, link);
            let drop = ui.add(
                form,
                Button::new("")
                    .frameless(true)
                    .image(crate::art::drop_arrow())
                    .with_accessible_name(format!("Choose {}", item_title))
                    .with_hint("Choose an item")
                    .bounds(drop_x, y, drop_width, 21)
                    .on_click(Msg::Map(MapMsg::Edit {
                        doc: doc_key.clone(),
                        edit: pick_msg,
                    })),
            );
            let remove = ui.add(
                form,
                Button::new("x")
                    .with_accessible_name(format!("Remove {}", item_title))
                    .with_hint("Remove this item from the slot")
                    .enabled(stamp.records.len() > 1)
                    .bounds(remove_x, y + 1, 18, 19)
                    .on_click(Msg::Map(MapMsg::Edit {
                        doc: doc_key.clone(),
                        edit: MapEditMsg::RemoveStampRecord {
                            layer: def.key.clone(),
                            index: *record_index,
                        },
                    })),
            );
            let link_handle_key = if *record_index == 0 {
                format!("{}|{}", def.key, spec.item.name)
            } else {
                format!("{}|{}#{}", def.key, spec.item.name, record_index)
            };
            palette.ref_links.insert(link_handle_key, link);
            bind_link_icon(palette, link, icon_key);
            add_help_entry(
                palette,
                item_title.clone(),
                item_help.clone(),
                &[item_label.id(), link.id(), drop.id(), remove.id()],
            );
            y += 22;
            if empty_item {
                continue;
            }

            let amount_pres = spec.amount.presentation_for(record);
            let amount_help = presentation_help(&amount_pres);
            let amount_title = presentation_label(spec.amount, &amount_pres);
            let amount_label_text = format!("{amount_title}:");
            let amount_lw = (ui.text_size(&amount_label_text, false).width + 4).clamp(40, 84);
            let amount_label = ui.add(
                form,
                Label::new(amount_label_text)
                    .show_accel_char(false)
                    .with_hint(crate::editor::record::compact_field_hint(&amount_help))
                    .with_accessible_description(amount_help.clone())
                    .bounds(card_x, y + 3, amount_lw, 14),
            );
            let amount_map_key =
                stamp_map_key(&spec.amount.name, *record_index, stamp.records.len() > 1);
            let mut ids = vec![amount_label.id()];
            ids.extend(add_numeric_control(
                ui,
                palette,
                form,
                doc_key,
                &def.key,
                &spec.amount.name,
                &amount_map_key,
                spec.amount,
                &amount_pres,
                record.get(&spec.amount.name),
                Some(*record_index),
                &amount_help,
                None,
                card_x + amount_lw + 2,
                y,
                card_w - amount_lw - 2,
            ));
            add_help_entry(palette, amount_title, amount_help, &ids);
            y += 23;

            let time_pres = spec.time.presentation_for(record);
            let time_help = presentation_help(&time_pres);
            let time_title = presentation_label(spec.time, &time_pres);
            let time_label_text = format!("{time_title}:");
            let time_lw = (ui.text_size(&time_label_text, false).width + 4).clamp(40, 84);
            let time_label = ui.add(
                form,
                Label::new(time_label_text)
                    .show_accel_char(false)
                    .with_hint(crate::editor::record::compact_field_hint(&time_help))
                    .with_accessible_description(time_help.clone())
                    .bounds(card_x, y + 3, time_lw, 14),
            );
            let time_map_key =
                stamp_map_key(&spec.time.name, *record_index, stamp.records.len() > 1);
            let mut ids = vec![time_label.id()];
            ids.extend(add_numeric_control(
                ui,
                palette,
                form,
                doc_key,
                &def.key,
                &spec.time.name,
                &time_map_key,
                spec.time,
                &time_pres,
                record.get(&spec.time.name),
                Some(*record_index),
                &time_help,
                None,
                card_x + time_lw + 2,
                y,
                card_w - time_lw - 2,
            ));
            add_help_entry(palette, time_title, time_help, &ids);
            y += 26;
        }
        y += 2;
    }

    if let Some(next_slot) = (slot_min..=slot_max).find(|value| !slots.contains_key(value)) {
        ui.add(
            form,
            Button::new("Add Slot")
                .with_hint("Add another slot to this chest")
                .bounds(FORM_LABEL_X, y, 88, 21)
                .on_click(Msg::Map(MapMsg::Edit {
                    doc: doc_key.clone(),
                    edit: MapEditMsg::AddStampCandidate {
                        layer: def.key.clone(),
                        path: spec.slot.name.clone(),
                        value: next_slot,
                    },
                })),
        );
        y += 26;
    }
    ui[form].set_bounds(0, 0, form_width, (y + 4).max(48));
}

fn add_caption(def: &EntityLayerDef) -> String {
    let label = def.label.trim();
    if label.to_ascii_lowercase().starts_with("npc") {
        "Add NPC".to_owned()
    } else if label.to_ascii_lowercase().contains("item") {
        "Add Item".to_owned()
    } else {
        "Add".to_owned()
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
    /// Target-map tile bounds for a coordinate axis field when its sibling
    /// map resolves to an existing map.
    coord_bounds: Option<(i64, i64)>,
}

fn int_field_bounds(field: &Field) -> (i64, i64) {
    match &field.ty {
        FieldType::Int { min, max } => (*min, *max),
        _ => (0, 64008),
    }
}

#[allow(clippy::too_many_arguments)]
fn collect_stamp_fields(
    fields: &[Field],
    label_prefix: &str,
    path_prefix: &str,
    record: &Record,
    project: &Project,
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
                project,
                out,
                false,
            );
            continue;
        }
        if matches!(field.ty, FieldType::List { .. }) {
            continue;
        }
        let coord_bounds = {
            let mut axis: Option<(bool, Option<String>)> = None;
            for role in &presentation.roles {
                match role {
                    Role::CoordX(group) => {
                        axis = Some((true, group.clone()));
                        break;
                    }
                    Role::CoordY(group) => {
                        axis = Some((false, group.clone()));
                        break;
                    }
                    _ => {}
                }
            }
            axis.and_then(|(x_axis, group)| {
                let map_field = fields.iter().find(|candidate| {
                    candidate.roles_for(record).iter().any(|role| {
                        matches!(role, Role::CoordMap(candidate_group) if *candidate_group == group)
                    })
                })?;
                let map_path = if path_prefix.is_empty() {
                    map_field.name.clone()
                } else {
                    format!("{path_prefix}.{}", map_field.name)
                };
                let map_value = record_value_path(record, &map_path)?;
                let (low, high) =
                    coord_picker::map_bounds_for_value(project, Some(map_value), x_axis)?;
                let (field_low, field_high) = int_field_bounds(field);
                let low = low.max(field_low);
                let high = high.min(field_high);
                (low <= high).then_some((low, high))
            })
        };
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
            coord_bounds,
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
    _schema: &Schema,
    mode_title: Option<&str>,
) {
    let text = sign_text(record);
    let title = mode_title
        .map(str::to_owned)
        .unwrap_or_else(|| crate::display::entity_layer_label(def));
    let width = palette.width.max(120);
    let form_width = (width - 24).max(160);
    let field_width = (form_width - 12).max(80);
    install_help_strip(
        ui,
        content,
        palette,
        &title,
        "Title and message appear in the sign window when a player clicks the sign.",
    );
    let scroll = ui.add(
        content,
        ScrollBox::new().align(Align::Client).bounds(0, 0, width, 0),
    );
    palette.scroll = Some(scroll);
    let form = ui.add(
        scroll,
        Panel::new()
            .bevel_outer(Bevel::None)
            .bounds(0, 0, form_width, 210),
    );
    let title_help = "Heading shown at the top of the sign window.";
    let message_help = "Text shown in the sign window; long lines wrap.";
    let title_label = ui.add(
        form,
        Label::new("Title:")
            .show_accel_char(false)
            .with_hint(title_help)
            .bounds(FORM_LABEL_X, 4, field_width, 14),
    );
    let title_edit = ui.add(
        form,
        Edit::new(text.title)
            .with_accessible_name("Title")
            .with_hint(title_help)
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
            .bounds(FORM_LABEL_X, 20, field_width, 21),
    );
    let message_label = ui.add(
        form,
        Label::new("Message:")
            .show_accel_char(false)
            .with_hint(message_help)
            .bounds(FORM_LABEL_X, 48, field_width, 14),
    );
    let message_memo = ui.add(
        form,
        bevel::Memo::new(text.message)
            .with_accessible_name("Message")
            .word_wrap(true)
            .with_scroll_bars(bevel::ScrollBars::Vertical)
            .with_hint(message_help)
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
            .bounds(FORM_LABEL_X, 64, field_width, 142),
    );
    add_help_entry(
        palette,
        "Title",
        title_help,
        &[title_label.id(), title_edit.id()],
    );
    add_help_entry(
        palette,
        "Message",
        message_help,
        &[message_label.id(), message_memo.id()],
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
    thumbs: Option<&ThumbService>,
    label: Handle<Label>,
    help: &str,
    x: i32,
    width: i32,
) -> i32 {
    let path = stamp_field.path.clone();
    let field = &stamp_field.field;
    let title = stamp_field.label.clone();
    let table_ref = match &presentation.reference {
        Some(FieldRef::Table(table)) => Some(table.clone()),
        _ => None,
    };
    if let Some(table) = table_ref {
        let (caption, key, broken) = ref_target(project, &table, value);
        let (image, icon_key) = lookup_icon(project, thumbs, &table, key.as_ref());
        let pick_msg = MapEditMsg::StampRefPick {
            layer: def.key.clone(),
            path: path.clone(),
            table: table.clone(),
            filter: None,
        };
        let click_msg = match &key {
            Some(key) => Msg::Map(MapMsg::Edit {
                doc: doc_key.clone(),
                edit: MapEditMsg::OpenRecord {
                    table: table.clone(),
                    key: key.clone(),
                },
            }),
            None => Msg::Map(MapMsg::Edit {
                doc: doc_key.clone(),
                edit: pick_msg.clone(),
            }),
        };
        ui.add(
            form,
            Panel::new()
                .bevel_outer(Bevel::None)
                .field(true)
                .bounds(x, y, width, 21),
        );
        let plain = caption == "(none)";
        let mut link = LinkLabel::new(caption)
            .with_hint(crate::editor::record::compact_field_hint(help))
            .with_accessible_description(help.to_owned())
            .bounds(x + 5, y + 1, (width - 28).max(40), 18)
            .on_click(click_msg);
        if plain {
            link = link.text_color(ColorRole::WindowText);
        } else {
            link = link.image(image);
        }
        if broken {
            link = link.text_color(ColorRole::ErrorText);
        }
        let link = ui.add(form, link);
        let drop = ui.add(
            form,
            Button::new("")
                .frameless(true)
                .image(crate::art::drop_arrow())
                .with_hint("Choose a record")
                .bounds(x + width - 22, y, 22, 21)
                .on_click(Msg::Map(MapMsg::Edit {
                    doc: doc_key.clone(),
                    edit: pick_msg,
                })),
        );
        palette
            .ref_links
            .insert(format!("{}|{}", def.key, path), link);
        bind_link_icon(palette, link, icon_key);
        if let Some(coord) = &stamp_field.coord {
            let pick = ui.add(
                form,
                Button::new("Pick Landing Tile\u{2026}")
                    .with_hint("Choose the destination map and landing tile")
                    .bounds(x, y + 24, width, 21)
                    .on_click(Msg::Map(MapMsg::Edit {
                        doc: doc_key.clone(),
                        edit: MapEditMsg::StampPickCoord {
                            layer: def.key.clone(),
                            map_path: coord.map_path.clone(),
                            x_path: coord.x_path.clone(),
                            y_path: coord.y_path.clone(),
                            x_bounds: coord.x_bounds,
                            y_bounds: coord.y_bounds,
                        },
                    })),
            );
            palette.stamp_coord_pick = Some(pick);
            add_help_entry(
                palette,
                title,
                help,
                &[label.id(), link.id(), drop.id(), pick.id()],
            );
            return 1;
        }
        add_help_entry(palette, title, help, &[label.id(), link.id(), drop.id()]);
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
                .with_accessible_name(title.clone())
                .with_hint(crate::editor::record::compact_field_hint(help))
                .with_accessible_description(help.to_owned())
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
        let key_label = ui.add(
            form,
            Label::new("Key:")
                .show_accel_char(false)
                .with_hint(crate::editor::record::compact_field_hint(help))
                .with_accessible_description(help.to_owned())
                .bounds(FORM_LABEL_X, y + 24 + 3, FORM_LABEL_WIDTH, 14),
        );
        let mut ids = vec![label.id(), check.id(), key_label.id()];
        if let Some(lookup) = &presentation.lookup {
            let lookup_value = current_key.map(Value::Int);
            let (link, drop) = add_lookup_control(
                ui,
                palette,
                form,
                doc_key,
                &def.key,
                &path,
                lookup,
                lookup_value.as_ref(),
                x,
                y + 24,
                width,
                help,
                project,
                thumbs,
            );
            ids.push(link.id());
            ids.push(drop.id());
        }
        add_help_entry(palette, title, help, &ids);
        return 1;
    }
    if let Some(lookup) = &presentation.lookup {
        let (link, drop) = add_lookup_control(
            ui, palette, form, doc_key, &def.key, &path, lookup, value, x, y, width, help, project,
            thumbs,
        );
        add_help_entry(palette, title, help, &[label.id(), link.id(), drop.id()]);
        return 0;
    }
    let mut ids = vec![label.id()];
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
                    .with_accessible_name(title.clone())
                    .style(ComboStyle::DropDownList)
                    .items(labels)
                    .with_hint(crate::editor::record::compact_field_hint(help))
                    .with_accessible_description(help.to_owned())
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
                    combo = combo.with_selected(selected);
                }
                let combo = ui.add(form, combo);
                palette.stamp_combos.insert(path.clone(), combo);
                ids.push(combo.id());
                add_help_entry(palette, title, help, &ids);
                return 0;
            }
            let _ = (min, max);
            let map_key = stamp_map_key(&path, 0, false);
            ids.extend(add_numeric_control(
                ui,
                palette,
                form,
                doc_key,
                &def.key,
                &path,
                &map_key,
                field,
                presentation,
                value,
                None,
                help,
                stamp_field.coord_bounds,
                x,
                y,
                width,
            ));
        }
        FieldType::String { .. } => {
            let text = match value {
                Some(Value::Str(text)) => text.clone(),
                _ => String::new(),
            };
            let edit = ui.add(
                form,
                Edit::new(text)
                    .with_accessible_name(title.clone())
                    .with_hint(crate::editor::record::compact_field_hint(help))
                    .with_accessible_description(help.to_owned())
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
            palette.text_bindings.push(TextBinding {
                record: None,
                path: path.clone(),
                handle: edit,
            });
            ids.push(edit.id());
        }
        FieldType::Bool => {
            let checked = matches!(value, Some(Value::Bool(true)));
            let check = ui.add(
                form,
                CheckBox::new("")
                    .checked(checked)
                    .with_accessible_name(title.clone())
                    .with_hint(crate::editor::record::compact_field_hint(help))
                    .with_accessible_description(help.to_owned())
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
            ids.push(check.id());
        }
        FieldType::Enum { name } => {
            let definition = schema.enum_def(name);
            let variants: Vec<String> = definition
                .map(|definition| definition.values.keys().cloned().collect())
                .unwrap_or_default();
            let labels: Vec<String> = crate::display::enum_display_labels(schema, name, &variants);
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
                .with_accessible_name(title.clone())
                .style(ComboStyle::DropDownList)
                .items(labels)
                .with_hint(crate::editor::record::compact_field_hint(help))
                .with_accessible_description(help.to_owned())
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
                combo = combo.with_selected(selected);
            }
            let combo = ui.add(form, combo);
            palette.stamp_combos.insert(path.clone(), combo);
            ids.push(combo.id());
        }
        _ => {}
    }
    add_help_entry(palette, title, help, &ids);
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
            let mix = edit.graphic_mix(key).to_vec();
            let recent = edit.graphic_recent.get(key).cloned().unwrap_or_default();
            let mut frame_changed = false;
            let mut mix_changed = false;
            let mut recent_changed = false;
            let mut uses_changed = false;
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
                    if state.mix != mix {
                        state.mix = mix.clone();
                        mix_changed = true;
                    }
                    if state.recent != recent {
                        state.recent = recent.clone();
                        recent_changed = true;
                    }
                    if state.uses != palette.uses {
                        state.uses = palette.uses.clone();
                        uses_changed = true;
                    }
                    state.selected = selected;
                }
            }
            if selection_changed || frame_changed || mix_changed {
                draw_graphic_canvas(ui, palette);
            }
            if recent_changed {
                draw_recent_canvas(ui, palette);
            }
            if selection_changed || mix_changed || uses_changed {
                let description = palette_description(palette, selected);
                update_palette_description(ui, palette, &description);
                ensure_selected_visible(ui, palette);
            }
        }
        LayerId::Grid(key) => {
            let selected = edit.grid_selected(key);
            let selection_changed = palette.grid_selected != selected;
            palette.grid_selected = selected;
            let mix = edit.grid_mix(key).to_vec();
            let recent = edit.grid_recent.get(key).cloned().unwrap_or_default();
            let mut mix_changed = false;
            let mut recent_changed = false;
            let mut uses_changed = false;
            if let Some(grid) = &palette.grid {
                let mut state = grid.lock().unwrap_or_else(|error| error.into_inner());
                if state.mix != mix {
                    state.mix = mix.clone();
                    mix_changed = true;
                }
                if state.recent != recent {
                    state.recent = recent.clone();
                    recent_changed = true;
                }
                if state.uses != palette.uses {
                    state.uses = palette.uses.clone();
                    uses_changed = true;
                }
                state.selected = selected;
            }
            if selection_changed || mix_changed {
                draw_graphic_canvas(ui, palette);
            }
            if recent_changed {
                draw_recent_canvas(ui, palette);
            }
            if selection_changed || mix_changed || uses_changed {
                let description = palette_description(palette, selected);
                update_palette_description(ui, palette, &description);
                ensure_selected_visible(ui, palette);
            }
        }
        LayerId::Entity(key) => {
            if let Some(stamp) = edit.stamp(key) {
                for binding in &palette.int_bindings {
                    let record = match binding.record {
                        Some(index) => stamp.records.get(index),
                        None => stamp.selected_record(),
                    };
                    let Some(record) = record else {
                        continue;
                    };
                    let Some(Value::Int(number)) = record_value_path(record, &binding.path) else {
                        continue;
                    };
                    let value = i32::try_from(*number).unwrap_or(0);
                    if ui[binding.handle].value() != value {
                        ui[binding.handle].set_value(value);
                    }
                }
                for binding in &palette.text_bindings {
                    let record = match binding.record {
                        Some(index) => stamp.records.get(index),
                        None => stamp.selected_record(),
                    };
                    let Some(record) = record else {
                        continue;
                    };
                    let Some(Value::Str(text)) = record_value_path(record, &binding.path) else {
                        continue;
                    };
                    if ui[binding.handle].text() != text.as_str() {
                        ui[binding.handle].set_text(text.clone());
                    }
                }
            }
            update_help_strip(ui, palette);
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
        let columns = state.columns.max(1);
        let frame_index = frame % state.animation_frames.max(1);
        let changed = state.frame != frame_index;
        state.frame = frame_index;
        let by_layer = palette
            .scroll
            .and_then(|scroll| ui.widget_rect(scroll))
            .map(|rect| {
                let position = ui[palette.scroll.expect("scroll handle")].scroll_position();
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

/// Applies an arrived thumbnail to the map palette and Entity List waiting
/// for it.
pub fn apply_thumb_ready(app: &mut App, ui: &mut Ui<Msg>, key: &ThumbKey, image: &Image) {
    if let Some(palette) = app.palette_dock.as_mut() {
        apply_palette_thumb_ready(ui, palette, key, image);
    }
    crate::map_edit::entity_list::apply_thumb_ready(app, ui, key, image);
}

fn apply_palette_thumb_ready(
    ui: &mut Ui<Msg>,
    palette: &mut PaletteUi,
    key: &ThumbKey,
    image: &Image,
) {
    if key.size == ThumbSize::Small16 {
        if let Some(links) = palette.icon_links.get(key) {
            for link in links {
                ui[*link].set_image(Some(image.clone()));
            }
        }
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
            let selected = ui[list].selected();
            ui[list].set_images(palette.images.clone());
            ui[list].set_items(items);
            if let Some(row) = selected {
                ui[list].set_selected(Some(row));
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
        let expected = crate::gfx_preview::bitmap_backdrop(
            &key.gfx_file,
            key.resource_id,
            state.layer.as_ref(),
        );
        if key.backdrop != expected {
            return;
        }
        state.thumbs.insert(graphic, image.clone());
    }
    draw_graphic_canvas(ui, palette);
}

/// Opens the shared picker for a filtered lookup (chest/warp/legacy door
/// key), showing item icons. A chest key edits every candidate record.
pub fn open_stamp_lookup_picker(
    app: &mut App,
    ui: &mut Ui<Msg>,
    doc_key: &DocKey,
    layer: &str,
    path: &str,
    lookup: &FieldLookup,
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
        match record_value_path(record, path) {
            Some(Value::Int(number)) => Some(*number),
            _ => None,
        }
    };
    if !entity
        .fields
        .iter()
        .any(|field| field.name == path.split('.').next().unwrap_or(""))
    {
        return;
    }
    let anchor = {
        let key = format!("{layer}|{path}");
        let handle = app
            .palette_dock
            .as_ref()
            .and_then(|palette| palette.stamp_lookup_links.get(&key))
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
    let apply_all = entity.role.as_deref() == Some("item_spawn");
    let field_path = FieldPath::new(format!("{layer}.{path}"));
    let picker = &mut app.ref_ui.picker;
    let service = app.ref_ui.service.as_ref();
    picker.open_lookup(
        ui,
        &open.project,
        service,
        doc_key.clone(),
        field_path,
        lookup,
        current,
        anchor,
        None,
        apply_all,
    );
    let _ = map_key;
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
        let selected_index = app
            .documents
            .iter()
            .find(|document| &document.key == doc_key)
            .and_then(|document| document.map.as_ref())
            .and_then(|map| map.edit.stamp(layer))
            .map(|stamp| stamp.selected)
            .unwrap_or(0);
        let indexed = format!("{layer}|{path}#{selected_index}");
        let plain = format!("{layer}|{path}");
        let handle = app
            .palette_dock
            .as_ref()
            .and_then(|palette| {
                palette
                    .ref_links
                    .get(&indexed)
                    .or_else(|| palette.ref_links.get(&plain))
            })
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

#[cfg(test)]
mod tests {
    use super::*;

    fn layer(label: &str) -> EntityLayerDef {
        EntityLayerDef {
            key: "x".to_owned(),
            label: label.to_owned(),
            role: None,
            stack: false,
            row_grouped: false,
            requires: None,
            marker_color: None,
            marker_glyph: None,
            fields: Vec::new(),
            span: None,
        }
    }

    #[test]
    fn add_captions_are_title_case_without_a_plus_prefix() {
        assert_eq!(add_caption(&layer("NPC Spawn")), "Add NPC");
        assert_eq!(add_caption(&layer("Item Spawn")), "Add Item");
        assert_eq!(add_caption(&layer("Sign")), "Add");
    }
}
