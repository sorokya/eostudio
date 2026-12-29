//! Map editing core (M7 B1): the schema layer list, the Palette/Properties
//! dock, the painting tools with their shared 5×5 shape, and per-stroke undo
//! commands.

pub mod clipboard;
pub mod context_menu;
pub mod entity_edit;
pub mod entity_list;
pub mod history;
pub mod layers;
pub mod minimap;
pub mod mirror;
pub mod palette;
pub mod preview;
pub mod properties;
pub mod select;
pub mod stroke;
pub mod tools;
pub mod walkability;
pub mod warps;

use std::collections::HashMap;

use bevel::Ui;

use eostudio_core::edit::Command;
use eostudio_core::keys::Key;
use eostudio_core::map_model::entity_record;
use eostudio_core::project::Project;
use eostudio_core::record::{Record, RefValue, Value};
use eostudio_core::schema::{DefaultValue, Field, FieldLookup, FieldType, Role, Schema};

use crate::app::App;
use crate::documents::DocKey;
use crate::msg::Msg;

use layers::LayerId;
use tools::{BrushShape, Tool};

/// Builds a fresh stamp record for an entity layer, applying the schema's
/// amount default (new NPC/item entries start with amount 1, not 0).
pub(crate) fn new_entity_record(schema: &Schema, layer_key: &str) -> Record {
    let mut record = entity_record(schema, layer_key, &[]);
    let Some(layer) = schema.entity_layer(layer_key) else {
        return record;
    };
    for field in &layer.fields {
        if field.role(&Role::Amount)
            && !matches!(record.get(&field.name), Some(Value::Int(value)) if *value != 0)
        {
            let value = match &field.default {
                Some(DefaultValue::Int(value)) => *value,
                _ => 1,
            };
            record.insert(field.name.clone(), Value::Int(value));
        }
    }
    record
}

/// One stamp record list for an entity layer. Non-stack layers always keep a
/// single record; stack layers keep one or more records (D25/D31).
#[derive(Debug, Clone)]
pub struct StampState {
    pub records: Vec<Record>,
    pub selected: usize,
}

impl StampState {
    pub fn selected_record(&self) -> Option<&Record> {
        self.records
            .get(self.selected)
            .or_else(|| self.records.first())
    }

    pub fn selected_record_mut(&mut self) -> Option<&mut Record> {
        let index = if self.selected < self.records.len() {
            self.selected
        } else {
            0
        };
        self.records.get_mut(index)
    }
}

/// The previous single click's paint work, kept briefly so a double-click can
/// take it back before opening the entity instead.
#[derive(Debug, Clone)]
pub struct LastClickPaint {
    pub tile: (i32, i32),
    pub undo_cursor_before: usize,
}

/// Live drag state for one brush/eraser/fill stroke.
#[derive(Debug, Clone)]
pub struct ActiveStroke {
    pub tool: Tool,
    pub last_tile: Option<(i32, i32)>,
    pub commands: Vec<eostudio_core::edit::Command>,
}

/// Editing state owned by one open map document.
#[derive(Debug, Clone)]
pub struct EditState {
    /// Map key of the document this editing state belongs to, when known.
    pub map_key: Option<Key>,
    pub active_layer: LayerId,
    pub tool: Tool,
    pub shape: BrushShape,
    /// Per-graphic-layer hidden flag (mirrors `doc.layers`).
    pub graphic_hidden: HashMap<String, bool>,
    /// Per-grid-layer visibility eye.
    pub grid_visible: HashMap<String, bool>,
    /// Per-entity-layer visibility eye.
    pub entity_visible: HashMap<String, bool>,
    /// Selected stored graphic number per graphic layer.
    pub graphic_selection: HashMap<String, i32>,
    /// Random tile mix per graphic layer (Ctrl+clicked palette tiles).
    pub graphic_mix: HashMap<String, Vec<i32>>,
    /// Selected stored enum value per grid layer.
    pub grid_selection: HashMap<String, i32>,
    /// Random spec mix per grid layer (Ctrl+clicked palette cells).
    pub grid_mix: HashMap<String, Vec<i32>>,
    /// Recently painted stored graphics per graphic layer, most recent first.
    pub graphic_recent: HashMap<String, Vec<i32>>,
    /// Recently painted stored enum values per grid layer, most recent first.
    pub grid_recent: HashMap<String, Vec<i32>>,
    /// Current stamp records per entity layer.
    pub stamps: HashMap<String, StampState>,
    pub active_stroke: Option<ActiveStroke>,
    pub last_click_paint: Option<LastClickPaint>,
    /// Last brush/eraser tile painted on this map (Shift+click line start).
    pub last_painted_tile: Option<(i32, i32)>,
    /// Whether Shift was held on the last viewport pointer event (line preview).
    pub shift_held: bool,
    /// Current iso selection (Select tool, M7 D32).
    pub selection: Option<select::Selection>,
    /// Live selection drag gesture while the mouse is held.
    pub selection_drag: Option<select::SelectionDrag>,
    /// Floating paste preview following the pointer until clicked/Esc.
    pub paste_preview: Option<clipboard::PastePreview>,
    /// The copied layers being previewed/pasted (snapshotted when Ctrl+V
    /// starts the pending paste so the preview matches what will land).
    pub paste_clipboard: Option<clipboard::MapClipboard>,
    /// Clipboard layer scope captured when the paste preview started.
    pub paste_scope: clipboard::ClipboardScope,
    /// Clipboard layer scope shown while Select is active.
    pub clipboard_scope: clipboard::ClipboardScope,
    /// Whether the floating paste replaces empty cells (Exact Replace).
    pub paste_exact_replace: bool,
    /// The map entity loaded for in-place editing, if any.
    pub editing: Option<entity_edit::EditingEntity>,
}

/// Whether a graphic layer's palette carries the blank (graphic 0) cell.
/// Only a layer with a map fill field (`Ground`) gets the blank tile that
/// overrides the fill with an explicit 0 (no ground drawn).
pub fn layer_accepts_blank(layer: &eostudio_core::schema::GraphicLayerDef) -> bool {
    layer.fill_field.is_some()
}

impl EditState {
    pub fn new(schema: Option<&Schema>) -> Self {
        let mut state = Self {
            map_key: None,
            active_layer: LayerId::Graphic(String::new()),
            tool: Tool::Brush,
            shape: BrushShape::default(),
            graphic_hidden: HashMap::new(),
            grid_visible: HashMap::new(),
            entity_visible: HashMap::new(),
            graphic_selection: HashMap::new(),
            graphic_mix: HashMap::new(),
            grid_selection: HashMap::new(),
            grid_mix: HashMap::new(),
            graphic_recent: HashMap::new(),
            grid_recent: HashMap::new(),
            stamps: HashMap::new(),
            active_stroke: None,
            last_click_paint: None,
            last_painted_tile: None,
            shift_held: false,
            selection: None,
            selection_drag: None,
            paste_preview: None,
            paste_clipboard: None,
            paste_scope: clipboard::ClipboardScope::default(),
            clipboard_scope: clipboard::ClipboardScope::default(),
            paste_exact_replace: false,
            editing: None,
        };
        if let Some(schema) = schema {
            state.init_from_schema(schema);
        }
        state
    }

    fn init_from_schema(&mut self, schema: &Schema) {
        let Some(map) = &schema.map else {
            return;
        };
        if let Some(first) = map.graphic_layers.first() {
            self.active_layer = LayerId::Graphic(first.key.clone());
        }
        for layer in &map.graphic_layers {
            self.graphic_selection.entry(layer.key.clone()).or_insert(1);
        }
        for layer in &map.grid_layers {
            let value = schema
                .enum_def(&layer.enum_name)
                .and_then(|definition| definition.values.values().copied().min())
                .and_then(|value| i32::try_from(value).ok())
                .unwrap_or(0);
            self.grid_selection.insert(layer.key.clone(), value);
        }
        for layer in &map.entity_layers {
            let record = new_entity_record(schema, &layer.key);
            self.stamps.insert(
                layer.key.clone(),
                StampState {
                    records: vec![record],
                    selected: 0,
                },
            );
        }
    }

    /// Makes sure selections and stamps exist and point at existing palette
    /// entries after loading a project/schema.
    pub fn ensure_defaults(&mut self, project: &Project, schema: &Schema) {
        let Some(map) = &schema.map else {
            return;
        };
        let active_exists = match &self.active_layer {
            LayerId::Graphic(key) => map.graphic_layers.iter().any(|layer| &layer.key == key),
            LayerId::Grid(key) => map.grid_layers.iter().any(|layer| &layer.key == key),
            LayerId::Entity(key) => map.entity_layers.iter().any(|layer| &layer.key == key),
        };
        if !active_exists && let Some(first) = map.graphic_layers.first() {
            self.active_layer = LayerId::Graphic(first.key.clone());
        }
        for layer in &map.graphic_layers {
            let entries = palette::graphic_palette_graphics(project, layer);
            let current = self.graphic_selection.get(&layer.key).copied();
            let accepts_blank = layer_accepts_blank(layer);
            // Graphic 0 is only a valid palette entry on the fill-tile layer.
            if !current
                .is_some_and(|value| (value == 0 && accepts_blank) || entries.contains(&value))
            {
                let shared = map
                    .graphic_layers
                    .iter()
                    .filter(|other| other.gfx == layer.gfx)
                    .filter_map(|other| self.graphic_selection.get(&other.key).copied())
                    .find(|value| *value > 0 && entries.contains(value));
                let fallback = shared.or_else(|| entries.first().copied()).unwrap_or(0);
                self.graphic_selection.insert(layer.key.clone(), fallback);
            }
        }
        // Layers that share one graphics file keep the same real graphic
        // selected; the Ground layer's blank (0) only lives in its own slot.
        let mut shared_values: HashMap<String, i32> = HashMap::new();
        for layer in &map.graphic_layers {
            if let Some(value) = self.graphic_selection.get(&layer.key).copied()
                && value > 0
            {
                shared_values.entry(layer.gfx.clone()).or_insert(value);
            }
        }
        for layer in &map.graphic_layers {
            let Some(shared) = shared_values.get(&layer.gfx).copied() else {
                continue;
            };
            let current = self.graphic_selection.get(&layer.key).copied().unwrap_or(0);
            if current > 0 && current != shared {
                self.graphic_selection.insert(layer.key.clone(), shared);
            }
        }
        for layer in &map.grid_layers {
            let values: Vec<i32> = schema
                .enum_def(&layer.enum_name)
                .map(|definition| {
                    definition
                        .values
                        .values()
                        .filter_map(|value| i32::try_from(*value).ok())
                        .collect()
                })
                .unwrap_or_default();
            let current = self.grid_selection.get(&layer.key).copied();
            if !current.is_some_and(|value| values.contains(&value)) {
                let fallback = values.first().copied().unwrap_or(0);
                self.grid_selection.insert(layer.key.clone(), fallback);
            }
        }
        for layer in &map.entity_layers {
            let entry = self
                .stamps
                .entry(layer.key.clone())
                .or_insert_with(|| StampState {
                    records: vec![new_entity_record(schema, &layer.key)],
                    selected: 0,
                });
            if entry.records.is_empty() {
                entry.records.push(new_entity_record(schema, &layer.key));
                entry.selected = 0;
            }
            if !layer.stack && entry.records.len() > 1 {
                entry.records.truncate(1);
                entry.selected = 0;
            }
            if entry.selected >= entry.records.len() {
                entry.selected = entry.records.len().saturating_sub(1);
            }
        }
    }

    pub fn stamp(&self, layer: &str) -> Option<&StampState> {
        if let Some(editing) = self.editing.as_ref()
            && editing.layer == layer
        {
            return Some(&editing.stamp);
        }
        self.stamps.get(layer)
    }

    pub fn stamp_mut(&mut self, layer: &str) -> Option<&mut StampState> {
        if let Some(editing) = self.editing.as_mut()
            && editing.layer == layer
        {
            return Some(&mut editing.stamp);
        }
        self.stamps.get_mut(layer)
    }

    pub fn graphic_selected(&self, layer: &str) -> i32 {
        self.graphic_selection.get(layer).copied().unwrap_or(0)
    }

    /// The graphic painted at `tile`: a random pick from the layer's mix when
    /// one is active, otherwise the selected palette tile. The pick depends
    /// only on the tile and the sorted mix, so it stays the same through a
    /// stroke and between the hover preview and the painted result.
    pub fn graphic_selected_at(&self, layer: &str, tile: (i32, i32)) -> i32 {
        let base = self.graphic_selected(layer);
        let Some(mix) = self.graphic_mix.get(layer).filter(|mix| !mix.is_empty()) else {
            return base;
        };
        mix_pick(mix, tile)
    }

    /// The stored graphic ids in `layer`'s random mix, in canonical sorted order.
    pub fn graphic_mix(&self, layer: &str) -> &[i32] {
        self.graphic_mix.get(layer).map_or(&[], Vec::as_slice)
    }

    /// Toggles one palette graphic in `layer`'s random mix (Ctrl+click).
    /// The first Ctrl+click keeps the already selected tile, and a mix that
    /// shrinks to one tile becomes a plain selection again.
    pub fn toggle_graphic_mix(&mut self, layer: &str, graphic: i32) {
        if self.graphic_mix.contains_key(layer) {
            let mut remaining = None;
            if let Some(mix) = self.graphic_mix.get_mut(layer) {
                if let Some(index) = mix.iter().position(|value| *value == graphic) {
                    mix.remove(index);
                } else {
                    mix.push(graphic);
                    mix.sort_unstable();
                }
                if mix.len() <= 1 {
                    remaining = mix.first().copied();
                }
            }
            if remaining.is_some() || self.graphic_mix.get(layer).is_none_or(Vec::is_empty) {
                self.graphic_mix.remove(layer);
                if let Some(value) = remaining {
                    self.graphic_selection.insert(layer.to_owned(), value);
                }
            }
            return;
        }
        let current = self.graphic_selected(layer);
        if graphic == current {
            return;
        }
        let mut mix = vec![current, graphic];
        mix.sort_unstable();
        self.graphic_mix.insert(layer.to_owned(), mix);
    }

    /// Selects a palette graphic for `layer`. Layers sharing the same graphics
    /// file remember one shared selection; the blank cell (0) belongs only to
    /// the fill-tile layer and is never propagated to its siblings.
    pub fn select_graphic(&mut self, schema: &Schema, layer: &str, graphic: i32) {
        self.graphic_mix.remove(layer);
        let Some(map) = schema.map.as_ref() else {
            self.graphic_selection.insert(layer.to_owned(), graphic);
            return;
        };
        let Some(def) = map.graphic_layers.iter().find(|def| def.key == layer) else {
            self.graphic_selection.insert(layer.to_owned(), graphic);
            return;
        };
        if graphic <= 0 {
            if layer_accepts_blank(def) {
                self.graphic_selection.insert(layer.to_owned(), 0);
            }
            return;
        }
        for sibling in &map.graphic_layers {
            if sibling.gfx == def.gfx {
                self.graphic_selection.insert(sibling.key.clone(), graphic);
                self.graphic_mix.remove(&sibling.key);
            }
        }
    }

    pub fn grid_selected(&self, layer: &str) -> i32 {
        self.grid_selection.get(layer).copied().unwrap_or(0)
    }

    /// The stored grid value painted at `tile`, including the random spec mix.
    pub fn grid_selected_at(&self, layer: &str, tile: (i32, i32)) -> i32 {
        let base = self.grid_selected(layer);
        let Some(mix) = self.grid_mix.get(layer).filter(|mix| !mix.is_empty()) else {
            return base;
        };
        mix_pick(mix, tile)
    }

    pub fn grid_mix(&self, layer: &str) -> &[i32] {
        self.grid_mix.get(layer).map_or(&[], Vec::as_slice)
    }

    /// Toggles one spec value in `layer`'s random mix (Ctrl+click), keeping
    /// the selected spec on the first Ctrl+click and collapsing a one-item mix
    /// back to a plain selection.
    pub fn toggle_grid_mix(&mut self, layer: &str, value: i32) {
        if self.grid_mix.contains_key(layer) {
            let mut remaining = None;
            if let Some(mix) = self.grid_mix.get_mut(layer) {
                if let Some(index) = mix.iter().position(|item| *item == value) {
                    mix.remove(index);
                } else {
                    mix.push(value);
                    mix.sort_unstable();
                }
                if mix.len() <= 1 {
                    remaining = mix.first().copied();
                }
            }
            if remaining.is_some() || self.grid_mix.get(layer).is_none_or(Vec::is_empty) {
                self.grid_mix.remove(layer);
                if let Some(value) = remaining {
                    self.grid_selection.insert(layer.to_owned(), value);
                }
            }
            return;
        }
        let current = self.grid_selected(layer);
        if value == current {
            return;
        }
        let mut mix = vec![current, value];
        mix.sort_unstable();
        self.grid_mix.insert(layer.to_owned(), mix);
    }

    /// Selects one grid palette value and leaves the random mix.
    pub fn select_grid(&mut self, layer: &str, value: i32) {
        self.grid_selection.insert(layer.to_owned(), value);
        self.grid_mix.remove(layer);
    }

    /// Adds painted graphics to the layer's recent row (most recent first).
    pub fn record_recent_graphics(&mut self, layer: &str, values: impl IntoIterator<Item = i32>) {
        let recent = self.graphic_recent.entry(layer.to_owned()).or_default();
        for value in values {
            if let Some(index) = recent.iter().position(|item| *item == value) {
                recent.remove(index);
            }
            recent.insert(0, value);
            recent.truncate(RECENT_TILES_LIMIT);
        }
    }

    /// Adds painted spec values to the layer's recent row (most recent first).
    pub fn record_recent_grid(&mut self, layer: &str, values: impl IntoIterator<Item = i32>) {
        let recent = self.grid_recent.entry(layer.to_owned()).or_default();
        for value in values {
            if let Some(index) = recent.iter().position(|item| *item == value) {
                recent.remove(index);
            }
            recent.insert(0, value);
            recent.truncate(RECENT_TILES_LIMIT);
        }
    }

    /// Captures the editing choices shared between maps.
    pub fn shared_state(&self) -> SharedEditState {
        SharedEditState {
            tool: self.tool,
            shape: self.shape.clone(),
            graphic_selection: self.graphic_selection.clone(),
            graphic_mix: self.graphic_mix.clone(),
            grid_selection: self.grid_selection.clone(),
            grid_mix: self.grid_mix.clone(),
            graphic_recent: self.graphic_recent.clone(),
            grid_recent: self.grid_recent.clone(),
            stamps: self.stamps.clone(),
        }
    }

    /// Applies one shared editing-choice snapshot, leaving map-specific
    /// active layer, visibility and selection alone.
    pub fn apply_shared(&mut self, shared: &SharedEditState) {
        self.tool = shared.tool;
        self.shape = shared.shape.clone();
        self.graphic_selection = shared.graphic_selection.clone();
        self.graphic_mix = shared.graphic_mix.clone();
        self.grid_selection = shared.grid_selection.clone();
        self.grid_mix = shared.grid_mix.clone();
        self.graphic_recent = shared.graphic_recent.clone();
        self.grid_recent = shared.grid_recent.clone();
        self.stamps = shared.stamps.clone();
    }
}

/// Editing choices shared across map documents by the app: tool, brush
/// shape, palette tile/random mix, recent rows and entity stamps.
#[derive(Debug, Clone)]
pub struct SharedEditState {
    pub tool: Tool,
    pub shape: BrushShape,
    pub graphic_selection: HashMap<String, i32>,
    pub graphic_mix: HashMap<String, Vec<i32>>,
    pub grid_selection: HashMap<String, i32>,
    pub grid_mix: HashMap<String, Vec<i32>>,
    pub graphic_recent: HashMap<String, Vec<i32>>,
    pub grid_recent: HashMap<String, Vec<i32>>,
    pub stamps: HashMap<String, StampState>,
}

impl Default for SharedEditState {
    fn default() -> Self {
        Self {
            tool: Tool::Brush,
            shape: BrushShape::default(),
            graphic_selection: HashMap::new(),
            graphic_mix: HashMap::new(),
            grid_selection: HashMap::new(),
            grid_mix: HashMap::new(),
            graphic_recent: HashMap::new(),
            grid_recent: HashMap::new(),
            stamps: HashMap::new(),
        }
    }
}

/// Number of recently painted tiles kept per layer palette row.
pub const RECENT_TILES_LIMIT: usize = 12;

/// Deterministic per-tile choice from a sorted mix. Uses a splitmix64 hash so
/// adjacent tiles pick different entries while the result never changes for
/// the same tile and mix.
pub(crate) fn mix_pick(mix: &[i32], tile: (i32, i32)) -> i32 {
    if mix.len() == 1 {
        return mix[0];
    }
    let mut hash =
        0x9e37_79b9_7f4a_7c15u64 ^ (u64::from(tile.0 as u32) << 32) ^ u64::from(tile.1 as u32);
    hash = (hash ^ (hash >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    hash = (hash ^ (hash >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    hash ^= hash >> 31;
    let index = (hash as usize) % mix.len();
    mix[index]
}

/// Messages from the layer list, palette dock, shape editor and tool widgets.
#[derive(Debug, Clone)]
pub enum MapEditMsg {
    SetTool(Tool),
    SetActiveLayer(LayerId),
    ToggleLayerVisibility {
        layer: LayerId,
        visible: bool,
    },
    SelectGraphicTile {
        layer: String,
        graphic: i32,
    },
    SelectGridValue {
        layer: String,
        value: i32,
    },
    /// Ctrl+click a palette tile to toggle it in the layer's random mix.
    ToggleGraphicMix {
        layer: String,
        graphic: i32,
    },
    /// Ctrl+click a spec palette cell to toggle it in the layer's random mix.
    ToggleGridMix {
        layer: String,
        value: i32,
    },
    SelectStamp {
        layer: String,
        index: usize,
    },
    AddStampRecord {
        layer: String,
    },
    RemoveStampRecord {
        layer: String,
        index: usize,
    },
    StampInt {
        layer: String,
        path: String,
        value: i64,
    },
    StampText {
        layer: String,
        path: String,
        text: String,
    },
    StampBool {
        layer: String,
        path: String,
        value: bool,
    },
    StampEnum {
        layer: String,
        path: String,
        variant: String,
    },
    StampSignTitle {
        layer: String,
        text: String,
    },
    StampSignMessage {
        layer: String,
        text: String,
    },
    StampRefPick {
        layer: String,
        path: String,
        table: String,
        filter: Option<String>,
    },
    StampRefSet {
        layer: String,
        path: String,
        value: RefValue,
    },
    /// A filtered lookup choice picked (`None` selects `(none)` = 0).
    StampLookup {
        layer: String,
        path: String,
        value: Option<i64>,
    },
    /// Open the shared picker for a filtered lookup field (for example a chest
    /// or warp key), showing item icons.
    StampLookupPick {
        layer: String,
        path: String,
        lookup: FieldLookup,
    },
    /// Set a filtered lookup value on every record of the stamp stack (a
    /// chest key applies to every slot).
    StampLookupAll {
        layer: String,
        path: String,
        value: Option<i64>,
    },
    /// Set one record in the stamp stack at `index` without changing which
    /// entry is selected (chest slot forms show every candidate at once).
    StampIntAt {
        layer: String,
        path: String,
        value: i64,
        index: usize,
    },
    /// Open the record picker for a reference field on the record at `index`.
    StampRefPickAt {
        layer: String,
        path: String,
        table: String,
        filter: Option<String>,
        index: usize,
    },
    /// Add a stack record with one path preset (a new chest slot/item).
    AddStampCandidate {
        layer: String,
        path: String,
        value: i64,
    },
    /// Open another record's editor (key/reference link click).
    OpenRecord {
        table: String,
        key: Key,
    },
    /// Door checkbox toggled on a warp's door field.
    StampDoorState {
        layer: String,
        path: String,
        checked: bool,
    },
    /// Key choice changed on a warp's door field.
    StampDoorKey {
        layer: String,
        path: String,
        key: Option<i64>,
    },
    /// Open the map coordinate picker for a stamp coordinate triple.
    StampPickCoord {
        layer: String,
        map_path: String,
        x_path: String,
        y_path: String,
        x_bounds: (i64, i64),
        y_bounds: (i64, i64),
    },
    /// Apply a picked destination map/tile to a stamp coordinate triple.
    StampCoordSet {
        layer: String,
        map_path: String,
        x_path: String,
        y_path: String,
        map: RefValue,
        x: i32,
        y: i32,
    },
    ToggleShapeCell {
        dx: i32,
        dy: i32,
    },
    /// Reset the brush shape to the default 1×1 centre cell.
    ResetShape,
    /// Scroll the tile palette by `delta` logical pixels.
    ScrollPalette {
        layer: String,
        delta: i32,
    },
    /// Load the content of one layer at `tile` into the palette/spec/stamp and
    /// make that layer active (D34).
    CopyLayer {
        tile: (i32, i32),
        layer: LayerId,
    },
    /// Copy the current selection to the app clipboard.
    CopySelection,
    /// Copy the selection and clear the copied cells (one undo step).
    CutSelection,
    /// Start a floating paste preview at the hovered tile.
    PasteClipboard,
    /// Cancel the floating paste preview (and clear the selection).
    #[allow(dead_code)]
    CancelPaste,
    /// Clear the selection rectangle.
    #[allow(dead_code)]
    ClearSelection,
    /// Delete the selected cells on the copied layers.
    #[allow(dead_code)]
    DeleteSelection,
    /// Choose which layers copy/cut/paste act on.
    SetClipboardScope {
        scope: clipboard::ClipboardScope,
    },
    /// Toggle Exact Replace for pasting empty cells.
    SetPasteExactReplace {
        exact: bool,
    },
    /// Select every tile of the map.
    SelectAll,
    /// Mirror the selection or the floating paste preview horizontally.
    MirrorLeftRight,
    /// Mirror the selection or the floating paste preview vertically.
    MirrorTopBottom,
    /// Warp history navigation (toolbar buttons).
    NavigateBack,
    NavigateForward,
}

/// Reads a nested field path (`to.map`) from a record.
pub fn record_value_path<'a>(record: &'a Record, path: &str) -> Option<&'a Value> {
    let mut current = record;
    let mut segments = path.split('.').peekable();
    while let Some(segment) = segments.next() {
        let value = current.get(segment)?;
        if segments.peek().is_none() {
            return Some(value);
        }
        let Value::Struct(inner) = value else {
            return None;
        };
        current = inner;
    }
    None
}

/// Writes a nested field path (`to.map`) in a record using the schema fields.
pub fn set_record_value_path(
    record: &mut Record,
    fields: &[Field],
    path: &str,
    value: Value,
) -> bool {
    let mut segments = path.split('.').peekable();
    let Some(segment) = segments.next() else {
        return false;
    };
    let Some(field) = fields.iter().find(|field| field.name == segment) else {
        return false;
    };
    if segments.peek().is_none() {
        record.insert(field.name.clone(), value);
        return true;
    }
    let FieldType::Struct(subfields) = &field.ty else {
        return false;
    };
    let rest: Vec<&str> = segments.collect();
    let rest_path = rest.join(".");
    let inner = record
        .entry(field.name.clone())
        .or_insert_with(|| Value::Struct(Record::new()));
    let Value::Struct(inner_record) = inner else {
        return false;
    };
    set_record_value_path(inner_record, subfields, &rest_path, value)
}

/// Updates a stamp record field for one entity layer/path.
pub fn set_stamp_value(
    edit: &mut EditState,
    schema: &Schema,
    layer_key: &str,
    path: &str,
    value: Value,
) -> bool {
    let Some(layer) = schema.entity_layer(layer_key) else {
        return false;
    };
    let Some(stamp) = edit.stamp_mut(layer_key) else {
        return false;
    };
    let Some(record) = stamp.selected_record_mut() else {
        return false;
    };
    set_record_value_path(record, &layer.fields, path, value)
}

pub fn sign_update_title(record: &mut Record, title: &str) {
    let text = eostudio_core::map_model::sign_text(record);
    record.insert(
        "string_data".to_owned(),
        Value::Str(format!("{title}{}", text.message)),
    );
    record.insert(
        "title_length".to_owned(),
        Value::Int(i64::try_from(title.chars().count()).unwrap_or(0)),
    );
}

pub fn sign_update_message(record: &mut Record, message: &str) {
    let text = eostudio_core::map_model::sign_text(record);
    record.insert(
        "string_data".to_owned(),
        Value::Str(format!("{}{message}", text.title)),
    );
    record.insert(
        "title_length".to_owned(),
        Value::Int(i64::try_from(text.title.chars().count()).unwrap_or(0)),
    );
}

fn reference_is_empty(value: Option<&Value>) -> bool {
    matches!(
        value,
        None | Some(Value::Ref(RefValue::None)) | Some(Value::Int(0))
    )
}

fn missing_reference_label(fields: &[Field], record: &Record) -> Option<String> {
    for field in fields {
        if field.reserved || !field.applies_to(record) {
            continue;
        }
        let presentation = field.presentation_for(record);
        let is_reference = presentation.reference.is_some()
            || presentation
                .roles
                .iter()
                .any(|role| matches!(role, Role::Ref));
        if let FieldType::Struct(subfields) = &field.ty {
            let empty = Record::new();
            let inner = match record.get(&field.name) {
                Some(Value::Struct(inner)) => inner,
                _ => &empty,
            };
            if let Some(label) = missing_reference_label(subfields, inner) {
                return Some(label);
            }
            continue;
        }
        if is_reference && reference_is_empty(record.get(&field.name)) {
            let label = presentation
                .label
                .clone()
                .filter(|label| !label.trim().is_empty())
                .unwrap_or_else(|| crate::display::field_label(field));
            return Some(label);
        }
    }
    None
}

/// Why the active paint tool cannot paint the current entity stamp, if its
/// required reference (for example the NPC on an NPC spawn) is empty. The
/// message names the field from the schema ("Choose an NPC first").
pub(crate) fn paint_block_reason(schema: &Schema, edit: &EditState) -> Option<String> {
    if !matches!(edit.tool, Tool::Brush | Tool::Fill) {
        return None;
    }
    let LayerId::Entity(key) = &edit.active_layer else {
        return None;
    };
    let def = schema.entity_layer(key)?;
    let stamp = edit.stamp(key)?;
    let empty = Record::new();
    let mut records: Vec<&Record> = stamp.records.iter().collect();
    if records.is_empty() {
        records.push(&empty);
    }
    for record in records {
        if let Some(label) = missing_reference_label(&def.fields, record) {
            return Some(format!(
                "Choose {} first",
                crate::display::with_article(&label)
            ));
        }
    }
    if edit.tool == Tool::Fill && edit.selection.is_none() {
        return Some("Select an area first to fill entity layers".to_owned());
    }
    None
}

/// Handles one palette/layer/tool message.
pub fn handle_edit(
    app: &mut crate::app::App,
    ui: &mut bevel::Ui<crate::msg::Msg>,
    doc_key: &crate::documents::DocKey,
    edit_msg: MapEditMsg,
) {
    let Some(index) = app
        .documents
        .iter()
        .position(|document| &document.key == doc_key)
    else {
        return;
    };
    if app.documents[index].map.is_none() {
        return;
    }
    match &edit_msg {
        MapEditMsg::ScrollPalette { layer, delta } => {
            if let Some(palette) = app.palette_dock.as_mut() {
                palette::scroll_palette(ui, palette, layer, *delta);
            }
            return;
        }
        MapEditMsg::CopySelection => {
            if clipboard::copy_or_cut_selection(app, ui, doc_key, false) {
                app.refresh_commands(ui);
            }
            return;
        }
        MapEditMsg::CutSelection => {
            if clipboard::copy_or_cut_selection(app, ui, doc_key, true) {
                app.refresh_commands(ui);
            }
            return;
        }
        MapEditMsg::PasteClipboard => {
            clipboard::start_paste(app, ui, doc_key);
            return;
        }
        MapEditMsg::CancelPaste => {
            clipboard::cancel_paste(app, ui, doc_key);
            return;
        }
        MapEditMsg::SetClipboardScope { scope } => {
            app.clipboard_scope = *scope;
            if let Some(doc) = app.documents[index].map.as_mut() {
                doc.edit.clipboard_scope = *scope;
                if doc.edit.paste_preview.is_some() {
                    doc.edit.paste_scope = *scope;
                }
            }
            crate::shell::status::set_message(
                ui,
                app.status,
                format!("Copy scope: {}", scope.label()),
            );
            refresh_overlay_at(app, ui, index);
            return;
        }
        MapEditMsg::SetPasteExactReplace { exact } => {
            app.paste_exact_replace = *exact;
            if let Some(doc) = app.documents[index].map.as_mut() {
                doc.edit.paste_exact_replace = *exact;
            }
            crate::shell::status::set_message(
                ui,
                app.status,
                if *exact {
                    "Paste: Exact Replace (empty cells clear)".to_owned()
                } else {
                    "Paste: skip empty cells".to_owned()
                },
            );
            refresh_overlay_at(app, ui, index);
            return;
        }
        MapEditMsg::SelectAll => {
            let dimensions = app.open.as_ref().and_then(|open| {
                let schema = open.project.map_schema()?;
                let DocKey::Map(key) = doc_key else {
                    return None;
                };
                let map = open.project.map_documents.get(key)?;
                Some((
                    eostudio_core::map_model::map_width(map, schema),
                    eostudio_core::map_model::map_height(map, schema),
                ))
            });
            if let Some((width, height)) = dimensions
                && let Some(doc) = app.documents[index].map.as_mut()
            {
                doc.edit.selection = Some(select::Selection {
                    x0: 0,
                    y0: 0,
                    x1: width,
                    y1: height,
                });
                doc.edit.selection_drag = None;
            }
            refresh_overlay_at(app, ui, index);
            return;
        }
        MapEditMsg::MirrorLeftRight => {
            mirror_current(app, ui, index, true);
            return;
        }
        MapEditMsg::MirrorTopBottom => {
            mirror_current(app, ui, index, false);
            return;
        }
        MapEditMsg::ClearSelection => {
            let cleared_editing = if let Some(doc) = app.documents[index].map.as_mut() {
                doc.edit.selection = None;
                doc.edit.selection_drag = None;
                doc.edit.paste_preview = None;
                doc.edit.paste_clipboard = None;
                doc.edit.editing.take().is_some()
            } else {
                false
            };
            if cleared_editing {
                crate::map_edit::refresh_document_editor(app, ui, index, true);
            } else {
                refresh_overlay_at(app, ui, index);
            }
            return;
        }
        MapEditMsg::DeleteSelection => {
            clipboard::delete_selection(app, ui, doc_key);
            return;
        }
        MapEditMsg::NavigateBack => {
            history::navigate_back(app, ui);
            return;
        }
        MapEditMsg::NavigateForward => {
            history::navigate_forward(app, ui);
            return;
        }
        _ => {}
    }
    if matches!(
        &edit_msg,
        MapEditMsg::SetTool(_) | MapEditMsg::SetActiveLayer(_) | MapEditMsg::CopyLayer { .. }
    ) {
        stroke::finalize_stroke(app, ui, index);
        if let Some(doc) = app.documents[index].map.as_mut() {
            doc.edit.last_click_paint = None;
        }
    }
    let editing_layer = app.documents[index].map.as_ref().and_then(|doc| {
        doc.edit
            .editing
            .as_ref()
            .map(|editing| editing.layer.clone())
    });
    let stamp_edit_layer =
        editing_layer.filter(|layer| entity_edit::is_stamp_mutation(&edit_msg, layer));
    let stamp_coalesce = if let Some(layer) = stamp_edit_layer.as_deref() {
        let field = entity_edit::stamp_edit_field(&edit_msg, layer);
        entity_edit::prepare_stamp_step(app, index, field)
    } else {
        false
    };
    // A form value change on an entity being edited in place writes to the map.
    let toggled_layer = matches!(&edit_msg, MapEditMsg::ToggleLayerVisibility { .. });
    let force = matches!(
        edit_msg,
        MapEditMsg::SetActiveLayer(_)
            | MapEditMsg::SelectStamp { .. }
            | MapEditMsg::AddStampRecord { .. }
            | MapEditMsg::RemoveStampRecord { .. }
            | MapEditMsg::StampRefSet { .. }
            | MapEditMsg::StampEnum { .. }
            | MapEditMsg::StampLookup { .. }
            | MapEditMsg::StampLookupAll { .. }
            | MapEditMsg::AddStampCandidate { .. }
            | MapEditMsg::StampDoorState { .. }
            | MapEditMsg::StampDoorKey { .. }
            | MapEditMsg::StampCoordSet { .. }
            | MapEditMsg::ToggleLayerVisibility { .. }
            | MapEditMsg::CopyLayer { .. }
    );
    match edit_msg {
        MapEditMsg::SetTool(tool) => {
            if let Some(doc) = app.documents[index].map.as_mut() {
                doc.edit.tool = tool;
                if tool != tools::Tool::Select {
                    doc.edit.editing = None;
                }
            }
        }
        MapEditMsg::SetActiveLayer(layer) => {
            if let Some(doc) = app.documents[index].map.as_mut() {
                doc.edit.active_layer = layer;
                doc.edit.editing = None;
            }
        }
        MapEditMsg::ToggleLayerVisibility { layer, visible } => {
            let schema = app
                .open
                .as_ref()
                .and_then(|open| open.project.map_schema().cloned());
            if let Some(doc) = app.documents[index].map.as_mut() {
                layers::set_visible(doc, schema.as_ref(), &layer, visible);
            }
        }
        MapEditMsg::SelectGraphicTile { layer, graphic } => {
            let schema = app
                .open
                .as_ref()
                .and_then(|open| open.project.map_schema().cloned());
            if let Some(doc) = app.documents[index].map.as_mut() {
                match schema.as_ref() {
                    Some(schema) => doc.edit.select_graphic(schema, &layer, graphic),
                    None => {
                        doc.edit.graphic_selection.insert(layer, graphic);
                    }
                }
            }
        }
        MapEditMsg::SelectGridValue { layer, value } => {
            if let Some(doc) = app.documents[index].map.as_mut() {
                doc.edit.select_grid(&layer, value);
            }
        }
        MapEditMsg::ToggleGraphicMix { layer, graphic } => {
            if let Some(doc) = app.documents[index].map.as_mut() {
                doc.edit.toggle_graphic_mix(&layer, graphic);
            }
        }
        MapEditMsg::ToggleGridMix { layer, value } => {
            if let Some(doc) = app.documents[index].map.as_mut() {
                doc.edit.toggle_grid_mix(&layer, value);
            }
        }
        MapEditMsg::SelectStamp {
            layer,
            index: stamp_index,
        } => {
            if let Some(doc) = app.documents[index].map.as_mut()
                && let Some(stamp) = doc.edit.stamp_mut(&layer)
                && stamp_index < stamp.records.len()
            {
                stamp.selected = stamp_index;
            }
        }
        MapEditMsg::AddStampRecord { layer } => {
            let schema = app
                .open
                .as_ref()
                .and_then(|open| open.project.map_schema().cloned());
            if let (Some(schema), Some(doc)) = (schema, app.documents[index].map.as_mut())
                && let Some(layer_def) = schema.entity_layer(&layer)
                && layer_def.stack
            {
                let record = new_entity_record(&schema, &layer);
                if let Some(stamp) = doc.edit.stamp_mut(&layer) {
                    stamp.records.push(record);
                    stamp.selected = stamp.records.len().saturating_sub(1);
                }
            }
        }
        MapEditMsg::RemoveStampRecord {
            layer,
            index: stamp_index,
        } => {
            if let Some(doc) = app.documents[index].map.as_mut()
                && let Some(stamp) = doc.edit.stamp_mut(&layer)
                && stamp.records.len() > 1
                && stamp_index < stamp.records.len()
            {
                stamp.records.remove(stamp_index);
                stamp.selected = stamp.selected.min(stamp.records.len().saturating_sub(1));
            }
        }
        MapEditMsg::StampInt { layer, path, value } => {
            let schema = app
                .open
                .as_ref()
                .and_then(|open| open.project.map_schema().cloned());
            if let (Some(schema), Some(doc)) = (schema, app.documents[index].map.as_mut()) {
                set_stamp_value(&mut doc.edit, &schema, &layer, &path, Value::Int(value));
            }
        }
        MapEditMsg::StampText { layer, path, text } => {
            let schema = app
                .open
                .as_ref()
                .and_then(|open| open.project.map_schema().cloned());
            if let (Some(schema), Some(doc)) = (schema, app.documents[index].map.as_mut()) {
                set_stamp_value(&mut doc.edit, &schema, &layer, &path, Value::Str(text));
            }
        }
        MapEditMsg::StampBool { layer, path, value } => {
            let schema = app
                .open
                .as_ref()
                .and_then(|open| open.project.map_schema().cloned());
            if let (Some(schema), Some(doc)) = (schema, app.documents[index].map.as_mut()) {
                set_stamp_value(&mut doc.edit, &schema, &layer, &path, Value::Bool(value));
            }
        }
        MapEditMsg::StampEnum {
            layer,
            path,
            variant,
        } => {
            let schema = app
                .open
                .as_ref()
                .and_then(|open| open.project.map_schema().cloned());
            if let (Some(schema), Some(doc)) = (schema, app.documents[index].map.as_mut()) {
                set_stamp_value(&mut doc.edit, &schema, &layer, &path, Value::Enum(variant));
            }
        }
        MapEditMsg::StampSignTitle { layer, text } => {
            if let Some(doc) = app.documents[index].map.as_mut()
                && let Some(stamp) = doc.edit.stamp_mut(&layer)
                && let Some(record) = stamp.selected_record_mut()
            {
                sign_update_title(record, &text);
            }
        }
        MapEditMsg::StampSignMessage { layer, text } => {
            if let Some(doc) = app.documents[index].map.as_mut()
                && let Some(stamp) = doc.edit.stamp_mut(&layer)
                && let Some(record) = stamp.selected_record_mut()
            {
                sign_update_message(record, &text);
            }
        }
        MapEditMsg::StampRefPick {
            layer,
            path,
            table,
            filter,
        } => {
            palette::open_stamp_picker(app, ui, doc_key, &layer, &path, &table, filter);
            return;
        }
        MapEditMsg::StampRefSet { layer, path, value } => {
            let schema = app
                .open
                .as_ref()
                .and_then(|open| open.project.map_schema().cloned());
            if let (Some(schema), Some(doc)) = (schema, app.documents[index].map.as_mut()) {
                set_stamp_value(&mut doc.edit, &schema, &layer, &path, Value::Ref(value));
            }
        }
        MapEditMsg::StampLookup { layer, path, value } => {
            let schema = app
                .open
                .as_ref()
                .and_then(|open| open.project.map_schema().cloned());
            if let (Some(schema), Some(doc)) = (schema, app.documents[index].map.as_mut()) {
                set_stamp_value(
                    &mut doc.edit,
                    &schema,
                    &layer,
                    &path,
                    Value::Int(value.unwrap_or(0)),
                );
            }
        }
        MapEditMsg::StampLookupPick {
            layer,
            path,
            lookup,
        } => {
            palette::open_stamp_lookup_picker(app, ui, doc_key, &layer, &path, &lookup);
            return;
        }
        MapEditMsg::StampLookupAll { layer, path, value } => {
            let schema = app
                .open
                .as_ref()
                .and_then(|open| open.project.map_schema().cloned());
            if let (Some(schema), Some(doc)) = (schema, app.documents[index].map.as_mut())
                && let Some(layer_def) = schema.entity_layer(&layer)
                && let Some(stamp) = doc.edit.stamp_mut(&layer)
            {
                for record in &mut stamp.records {
                    set_record_value_path(
                        record,
                        &layer_def.fields,
                        &path,
                        Value::Int(value.unwrap_or(0)),
                    );
                }
            }
        }
        MapEditMsg::StampIntAt {
            layer,
            path,
            value,
            index: record_index,
        } => {
            let schema = app
                .open
                .as_ref()
                .and_then(|open| open.project.map_schema().cloned());
            if let (Some(schema), Some(doc)) = (schema, app.documents[index].map.as_mut())
                && let Some(layer_def) = schema.entity_layer(&layer)
                && let Some(stamp) = doc.edit.stamp_mut(&layer)
                && let Some(record) = stamp.records.get_mut(record_index)
            {
                set_record_value_path(record, &layer_def.fields, &path, Value::Int(value));
            }
        }
        MapEditMsg::StampRefPickAt {
            layer,
            path,
            table,
            filter,
            index: record_index,
        } => {
            if let Some(doc) = app.documents[index].map.as_mut()
                && let Some(stamp) = doc.edit.stamp_mut(&layer)
                && record_index < stamp.records.len()
            {
                stamp.selected = record_index;
            }
            palette::open_stamp_picker(app, ui, doc_key, &layer, &path, &table, filter.clone());
            return;
        }
        MapEditMsg::AddStampCandidate { layer, path, value } => {
            let schema = app
                .open
                .as_ref()
                .and_then(|open| open.project.map_schema().cloned());
            if let (Some(schema), Some(doc)) = (schema, app.documents[index].map.as_mut())
                && let Some(layer_def) = schema.entity_layer(&layer)
                && layer_def.stack
            {
                let mut record = new_entity_record(&schema, &layer);
                set_record_value_path(&mut record, &layer_def.fields, &path, Value::Int(value));
                if let Some(stamp) = doc.edit.stamp_mut(&layer) {
                    stamp.records.push(record);
                    stamp.selected = stamp.records.len().saturating_sub(1);
                }
            }
        }
        MapEditMsg::OpenRecord { table, key } => {
            app.open_record_ref(ui, &table, &key);
            return;
        }
        MapEditMsg::StampDoorState {
            layer,
            path,
            checked,
        } => {
            let schema = app
                .open
                .as_ref()
                .and_then(|open| open.project.map_schema().cloned());
            if let (Some(schema), Some(doc)) = (schema, app.documents[index].map.as_mut()) {
                let current = doc
                    .edit
                    .stamp(&layer)
                    .and_then(|stamp| stamp.selected_record())
                    .and_then(|record| record_value_path(record, &path))
                    .and_then(|value| match value {
                        Value::Int(number) => i32::try_from(*number).ok(),
                        _ => None,
                    })
                    .unwrap_or(0);
                let (_, key) = crate::map_edit::properties::door_state(current);
                let encoded = crate::map_edit::properties::door_value(checked, key);
                set_stamp_value(&mut doc.edit, &schema, &layer, &path, Value::Int(encoded));
            }
        }
        MapEditMsg::StampDoorKey { layer, path, key } => {
            let schema = app
                .open
                .as_ref()
                .and_then(|open| open.project.map_schema().cloned());
            if let (Some(schema), Some(doc)) = (schema, app.documents[index].map.as_mut()) {
                let current = doc
                    .edit
                    .stamp(&layer)
                    .and_then(|stamp| stamp.selected_record())
                    .and_then(|record| record_value_path(record, &path))
                    .and_then(|value| match value {
                        Value::Int(number) => i32::try_from(*number).ok(),
                        _ => None,
                    })
                    .unwrap_or(0);
                let encoded = match key {
                    Some(key) => crate::map_edit::properties::door_value(true, Some(key)),
                    None if current == 0 => 0,
                    None => 1,
                };
                set_stamp_value(&mut doc.edit, &schema, &layer, &path, Value::Int(encoded));
            }
        }
        MapEditMsg::StampPickCoord {
            layer,
            map_path,
            x_path,
            y_path,
            x_bounds,
            y_bounds,
        } => {
            app.open_map_stamp_picker(
                ui, doc_key, &layer, &map_path, &x_path, &y_path, x_bounds, y_bounds,
            );
            return;
        }
        MapEditMsg::StampCoordSet {
            layer,
            map_path,
            x_path,
            y_path,
            map,
            x,
            y,
        } => {
            let schema = app
                .open
                .as_ref()
                .and_then(|open| open.project.map_schema().cloned());
            if let (Some(schema), Some(doc)) = (schema, app.documents[index].map.as_mut()) {
                set_stamp_value(&mut doc.edit, &schema, &layer, &map_path, Value::Ref(map));
                set_stamp_value(
                    &mut doc.edit,
                    &schema,
                    &layer,
                    &x_path,
                    Value::Int(i64::from(x)),
                );
                set_stamp_value(
                    &mut doc.edit,
                    &schema,
                    &layer,
                    &y_path,
                    Value::Int(i64::from(y)),
                );
            }
        }
        MapEditMsg::ToggleShapeCell { dx, dy } => {
            if let Some(doc) = app.documents[index].map.as_mut() {
                doc.edit.shape.toggle(dx, dy);
            }
            if let Some(dialog) = app.brush_shape_dialog.as_ref()
                && &dialog.doc == doc_key
                && let Some(shape) = app.documents[index]
                    .map
                    .as_ref()
                    .map(|doc| doc.edit.shape.clone())
            {
                crate::map_doc::sync_brush_shape_dialog(ui, dialog, &shape);
            }
        }
        MapEditMsg::ResetShape => {
            if let Some(doc) = app.documents[index].map.as_mut() {
                doc.edit.shape = BrushShape::default();
            }
            if let Some(dialog) = app.brush_shape_dialog.as_ref()
                && &dialog.doc == doc_key
                && let Some(shape) = app.documents[index]
                    .map
                    .as_ref()
                    .map(|doc| doc.edit.shape.clone())
            {
                crate::map_doc::sync_brush_shape_dialog(ui, dialog, &shape);
            }
        }
        MapEditMsg::CopyLayer { tile, layer } => {
            if let Some(doc) = app.documents[index].map.as_mut() {
                doc.edit.editing = None;
            }
            context_menu::copy_layer(app, doc_key, tile, &layer);
        }
        MapEditMsg::CopySelection
        | MapEditMsg::CutSelection
        | MapEditMsg::PasteClipboard
        | MapEditMsg::CancelPaste
        | MapEditMsg::SetClipboardScope { .. }
        | MapEditMsg::SetPasteExactReplace { .. }
        | MapEditMsg::SelectAll
        | MapEditMsg::MirrorLeftRight
        | MapEditMsg::MirrorTopBottom
        | MapEditMsg::ClearSelection
        | MapEditMsg::DeleteSelection
        | MapEditMsg::NavigateBack
        | MapEditMsg::NavigateForward
        | MapEditMsg::ScrollPalette { .. } => return,
    }
    if let Some(layer) = stamp_edit_layer {
        entity_edit::commit_stamp_to_map(app, ui, index, &layer, stamp_coalesce);
    }
    if toggled_layer
        && let Some(view) = app
            .documents
            .get(index)
            .and_then(|document| document.map.as_ref())
            .map(crate::map_doc::view_state)
    {
        app.apply_map_view_change(ui, view);
    }
    refresh_document_editor(app, ui, index, force);
}

fn mirror_current(
    app: &mut crate::app::App,
    ui: &mut bevel::Ui<crate::msg::Msg>,
    index: usize,
    left_right: bool,
) {
    let Some(doc_key) = app.documents.get(index).map(|doc| doc.key.clone()) else {
        return;
    };
    let has_preview = app.documents[index]
        .map
        .as_ref()
        .is_some_and(|doc| doc.edit.paste_preview.is_some());
    if has_preview {
        if clipboard::mirror_paste_preview(app, ui, &doc_key, left_right) {
            crate::shell::status::set_message(
                ui,
                app.status,
                if left_right {
                    "Mirrored paste preview left-right"
                } else {
                    "Mirrored paste preview top-bottom"
                },
            );
        }
        return;
    }
    let Some(selection) = app.documents[index]
        .map
        .as_ref()
        .and_then(|doc| doc.edit.selection)
    else {
        crate::shell::status::set_message(ui, app.status, "Nothing selected");
        return;
    };
    let prepared = {
        let Some(open) = app.open.as_ref() else {
            return;
        };
        let Some(schema) = open.project.map_schema() else {
            return;
        };
        let DocKey::Map(map_key) = &doc_key else {
            return;
        };
        let Some(map) = open.project.map_documents.get(map_key) else {
            return;
        };
        let Some(view) = app.documents[index].map.as_ref() else {
            return;
        };
        mirror::mirror_selection_command(
            &open.project,
            schema,
            map_key,
            map,
            view,
            selection,
            app.clipboard_scope,
            app.paste_exact_replace,
            left_right,
        )
    };
    let (command, new_selection) = match prepared {
        Ok(prepared) => prepared,
        Err(message) => {
            crate::shell::status::set_message(ui, app.status, message);
            return;
        }
    };
    if let Some(doc) = app.documents[index].map.as_mut() {
        doc.edit.selection = Some(new_selection);
        doc.edit.selection_drag = None;
    }
    if let Some(command) = command {
        let command = Command::WithLabel {
            label: "Mirror selection".to_owned(),
            command: Box::new(command),
        };
        if let Err(error) = app.execute_command(ui, &doc_key, command, false) {
            crate::shell::status::set_message(ui, app.status, format!("Edit failed: {error}"));
            return;
        }
    }
    crate::map_edit::refresh_overlay_at(app, ui, index);
    crate::shell::status::set_message(
        ui,
        app.status,
        if left_right {
            "Mirrored selection left-right"
        } else {
            "Mirrored selection top-bottom"
        },
    );
}

/// Rebuilds one map view's scene after a selection/paste overlay change.
pub(crate) fn refresh_overlay_at(app: &mut App, ui: &mut Ui<Msg>, index: usize) {
    let Some(open) = app.open.as_ref() else {
        return;
    };
    let Some(source) = app.bitmaps.as_ref() else {
        return;
    };
    let Some(doc_key) = app.documents.get(index).map(|doc| doc.key.clone()) else {
        return;
    };
    let crate::documents::DocKey::Map(map_key) = doc_key else {
        return;
    };
    let Some(map) = open.project.map_documents.get(&map_key) else {
        return;
    };
    let Some(doc) = app.documents[index].map.as_mut() else {
        return;
    };
    crate::map_doc::refresh_overlay(ui, doc, map, &open.project, source);
}

/// Routes a viewport mouse event through the paste preview, Select tool and
/// painting tools. History side buttons are handled first.
pub fn handle_mouse(
    app: &mut App,
    ui: &mut Ui<Msg>,
    doc_key: &crate::documents::DocKey,
    event: bevel::MouseEvent,
) {
    match event.kind {
        bevel::MouseKind::Down(bevel::MouseButton::Back) => {
            history::navigate_back(app, ui);
            return;
        }
        bevel::MouseKind::Down(bevel::MouseButton::Forward) => {
            history::navigate_forward(app, ui);
            return;
        }
        _ => {}
    }
    if clipboard::handle_mouse(app, ui, doc_key, event) {
        return;
    }
    if matches!(
        event.kind,
        bevel::MouseKind::Down(bevel::MouseButton::Left) if event.clicks >= 2
    ) && let Some(index) = app
        .documents
        .iter()
        .position(|document| &document.key == doc_key)
    {
        let tile = app.documents[index]
            .map
            .as_ref()
            .map(|doc| doc.tile_at_point((event.position.x, event.position.y)));
        if let Some(tile) = tile
            && stroke::has_activation_target(app, doc_key, tile)
        {
            let tool = app.documents[index].map.as_ref().map(|doc| doc.edit.tool);
            match tool {
                Some(tools::Tool::Select) => return,
                Some(tools::Tool::Brush | tools::Tool::Eraser | tools::Tool::Fill) => {
                    stroke::rollback_click_stroke(app, ui, index, tile);
                    return;
                }
                _ => {}
            }
        }
    }
    if let Some(index) = app
        .documents
        .iter()
        .position(|document| &document.key == doc_key)
        && app.documents[index]
            .map
            .as_ref()
            .is_some_and(|doc| doc.edit.tool == tools::Tool::Select)
    {
        select::handle_mouse(app, ui, doc_key, event);
        return;
    }
    stroke::handle_mouse(app, ui, doc_key, event);
}

/// Routes map editor keys (clipboard, Esc/Delete, Alt+Left/Right).
pub fn handle_key(
    app: &mut App,
    ui: &mut Ui<Msg>,
    doc_key: &crate::documents::DocKey,
    event: &bevel::KeyEvent,
) -> bool {
    if event.pressed
        && event.key == bevel::Key::Escape
        && !event.modifiers.ctrl
        && !event.modifiers.alt
        && !event.modifiers.logo
    {
        if select::cancel_landing_drag(app, ui, doc_key) {
            return true;
        }
        if select::cancel_drag(app, ui, doc_key) {
            return true;
        }
        if let Some(index) = app
            .documents
            .iter()
            .position(|document| &document.key == doc_key)
            && app.documents[index]
                .map
                .as_mut()
                .is_some_and(|doc| doc.picked_warp_tile.take().is_some())
        {
            crate::map_edit::refresh_overlay_at(app, ui, index);
            return true;
        }
    }
    clipboard::handle_key(app, ui, doc_key, event)
}

pub(crate) fn refresh_document_editor(
    app: &mut crate::app::App,
    ui: &mut bevel::Ui<crate::msg::Msg>,
    index: usize,
    force: bool,
) {
    app.refresh_map_after_change(ui, index, force);
}

/// Applies picked reference from the shared record picker to the map stamp.
pub fn apply_stamp_pick(
    app: &mut crate::app::App,
    ui: &mut bevel::Ui<crate::msg::Msg>,
    doc_key: &crate::documents::DocKey,
    path: &eostudio_core::edit::FieldPath,
    value: RefValue,
) {
    let source = path.as_str();
    let Some((layer, field_path)) = source.split_once('.') else {
        return;
    };
    let edit = MapEditMsg::StampRefSet {
        layer: layer.to_owned(),
        path: field_path.to_owned(),
        value,
    };
    handle_edit(app, ui, doc_key, edit);
}

/// Applies a picked filtered-lookup value to the map stamp. Door widgets
/// encode the key through `StampDoorKey`; item-spawn layer key fields apply to
/// every record of the chest stack; other lookup fields edit the selected
/// record.
pub fn apply_stamp_lookup(
    app: &mut crate::app::App,
    ui: &mut bevel::Ui<crate::msg::Msg>,
    doc_key: &crate::documents::DocKey,
    path: &eostudio_core::edit::FieldPath,
    value: Option<i64>,
    apply_all: bool,
) {
    let source = path.as_str();
    let Some((layer, field_path)) = source.split_once('.') else {
        return;
    };
    let Some(schema) = app
        .open
        .as_ref()
        .and_then(|open| open.project.map_schema().cloned())
    else {
        return;
    };
    let Some(layer_def) = schema.entity_layer(layer) else {
        return;
    };
    let field_name = field_path.split('.').next().unwrap_or("");
    let selected_record = app
        .documents
        .iter()
        .find(|document| &document.key == doc_key)
        .and_then(|document| document.map.as_ref())
        .and_then(|map| map.edit.stamp(layer))
        .and_then(|stamp| stamp.selected_record())
        .cloned();
    let empty = Record::new();
    let condition_record = selected_record.as_ref().unwrap_or(&empty);
    let widget = layer_def
        .fields
        .iter()
        .find(|candidate| candidate.name == field_name)
        .and_then(|candidate| candidate.presentation_for(condition_record).widget);
    let edit = if widget.as_deref() == Some("door") {
        MapEditMsg::StampDoorKey {
            layer: layer.to_owned(),
            path: field_path.to_owned(),
            key: value,
        }
    } else if layer_def.role.as_deref() == Some("item_spawn") || apply_all {
        MapEditMsg::StampLookupAll {
            layer: layer.to_owned(),
            path: field_path.to_owned(),
            value,
        }
    } else {
        MapEditMsg::StampLookup {
            layer: layer.to_owned(),
            path: field_path.to_owned(),
            value,
        }
    };
    handle_edit(app, ui, doc_key, edit);
}

/// Clears a stamp reference field.
pub fn clear_stamp_pick(
    app: &mut crate::app::App,
    ui: &mut bevel::Ui<crate::msg::Msg>,
    doc_key: &crate::documents::DocKey,
    path: &eostudio_core::edit::FieldPath,
) {
    apply_stamp_pick(app, ui, doc_key, path, RefValue::None);
}

/// Unused placeholder kept for modules that expect map display helpers.
#[allow(dead_code)]
pub fn default_layer(schema: &Schema) -> Option<LayerId> {
    schema
        .map
        .as_ref()?
        .graphic_layers
        .first()
        .map(|layer| LayerId::Graphic(layer.key.clone()))
}
