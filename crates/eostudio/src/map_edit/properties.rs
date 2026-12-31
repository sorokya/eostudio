//! Map Properties dock and `music.toml` display names (M7 C, D28/D30).
//!
//! The dock is generated from the maps schema header fields: strings, ints,
//! booleans and enums get matching editors; fields with the `map_width` /
//! `map_height` roles form the size group with a Resize button; the
//! `map_music` struct gets a named track picker plus its enum control; and the
//! entity layer with role `door_key` becomes the legacy door-key grid. Every
//! edit is an `edit::Command` on the map document's undo stack.

use std::collections::BTreeMap;
use std::path::Path;

use bevel::{
    Align, Anchors, Bevel, BorderStyle, Button, Canvas, CheckBox, ColorRole, Column, ComboBox,
    ComboStyle, DockHost, DockPanel, DockSide, Edit, FormId, Handle, Label, ListItem, ListView,
    ModalResult, Panel, Rect, ScrollBox, SpinEdit, Ui,
};
use eostudio::table_icons::table_icon;
use eostudio::thumbs::fit_image_height;
use eostudio_core::edit::{FieldPath, MapResizeAnchor, MapResizeSummary};
use eostudio_core::gfx_lib;
use eostudio_core::index::{RefIndex, Source};
use eostudio_core::keys::Key;
use eostudio_core::map_model::{
    LookupEntry, MapDocument, entity_coord, entity_layer_records, lookup_entries, map_height,
    map_tile_size, map_width, record_i32,
};
use eostudio_core::project::Project;
use eostudio_core::record::{RefValue, Value};
use eostudio_core::schema::{Field, FieldLookup, FieldType, Role, Schema};

use crate::bitmap_source::AppBitmapSource;
use crate::documents::DocKey;
use crate::gfx_preview;
use crate::msg::{EditorMsg, MapMsg, Msg};

/// Stable dock panel id for Map Properties.
pub const PROPERTIES_PANEL_ID: &str = "map-properties";
/// Optional project file holding display names for map music tracks.
pub const MUSIC_FILE: &str = "music.toml";

/// Optional display names for map music tracks (`music.toml`, D28).
///
/// The map stores only the numeric track id; names are purely for display.
/// `[tracks]` with track-number keys is the canonical file:
///
/// ```toml
/// [tracks]
/// 4 = "Aeven Theme"
/// ```
///
/// `[names]`, a top-level mapping, or an array of `{ id = 4, name = "..." }`
/// / `[[tracks]]` entries are accepted too so hand-written files load.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MusicNames {
    names: BTreeMap<i32, String>,
}

impl MusicNames {
    /// Parses `music.toml` text.
    pub fn parse(source: &str) -> Result<Self, String> {
        let value: toml::Value = toml::from_str(source).map_err(|error| error.to_string())?;
        let mut names = BTreeMap::new();
        let Some(table) = value.as_table() else {
            return Err("music.toml must be a table".to_owned());
        };
        let mut found_container = false;
        for key in ["tracks", "names", "music"] {
            if let Some(container) = table.get(key) {
                found_container = true;
                parse_container(container, &mut names)?;
            }
        }
        if !found_container {
            parse_track_table(table, &mut names);
        }
        Ok(Self { names })
    }

    /// Loads `music.toml` from a project root. A missing file is empty; a
    /// malformed file returns an error so the caller can log it and keep the
    /// default `Track N` names.
    pub fn load(project_root: &Path) -> Result<Self, String> {
        let path = project_root.join(MUSIC_FILE);
        let root_text = project_root.to_string_lossy();
        let path_text = path.to_string_lossy();
        if eostudio_core::project::path_is_outside(
            &eostudio_core::project::NativeFs,
            &root_text,
            &path_text,
        ) {
            return Err(format!(
                "{MUSIC_FILE}: {}",
                eostudio_core::project::OUTSIDE_LINK_MESSAGE
            ));
        }
        match std::fs::read_to_string(&path) {
            Ok(text) => Self::parse(&text).map_err(|error| format!("{MUSIC_FILE}: {error}")),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(format!("{MUSIC_FILE}: {error}")),
        }
    }

    /// Builds display names from `(track id, name)` pairs (tests and callers).
    #[allow(dead_code)]
    pub fn from_pairs(pairs: impl IntoIterator<Item = (i32, String)>) -> Self {
        Self {
            names: pairs.into_iter().collect(),
        }
    }

    /// Display label for track `id`: its configured name or `Track N`.
    pub fn label(&self, id: i32) -> String {
        self.names
            .get(&id)
            .filter(|name| !name.trim().is_empty())
            .cloned()
            .unwrap_or_else(|| format!("Track {id}"))
    }

    /// The configured name for track `id`, if any.
    #[allow(dead_code)]
    pub fn name(&self, id: i32) -> Option<&str> {
        self.names.get(&id).map(String::as_str)
    }
}

fn parse_container(value: &toml::Value, names: &mut BTreeMap<i32, String>) -> Result<(), String> {
    match value {
        toml::Value::Table(table) => {
            parse_track_table(table, names);
            Ok(())
        }
        toml::Value::Array(items) => {
            for item in items {
                let Some(table) = item.as_table() else {
                    continue;
                };
                let id = table
                    .get("id")
                    .or_else(|| table.get("track"))
                    .or_else(|| table.get("number"))
                    .and_then(toml::Value::as_integer)
                    .and_then(|value| i32::try_from(value).ok());
                let Some(id) = id else {
                    continue;
                };
                let name = table
                    .get("name")
                    .or_else(|| table.get("title"))
                    .or_else(|| table.get("label"))
                    .and_then(toml::Value::as_str)
                    .unwrap_or("")
                    .trim()
                    .to_owned();
                if !name.is_empty() {
                    names.insert(id, name);
                }
            }
            Ok(())
        }
        _ => Err("music track names must be a table or array".to_owned()),
    }
}

fn parse_track_table(table: &toml::Table, names: &mut BTreeMap<i32, String>) {
    for (key, value) in table {
        let Some(id) = parse_track_id(key) else {
            continue;
        };
        let name = match value {
            toml::Value::String(text) => text.clone(),
            toml::Value::Table(table) => table
                .get("name")
                .or_else(|| table.get("title"))
                .and_then(toml::Value::as_str)
                .unwrap_or("")
                .to_owned(),
            _ => continue,
        };
        let name = name.trim().to_owned();
        if !name.is_empty() {
            names.insert(id, name);
        }
    }
}

fn parse_track_id(key: &str) -> Option<i32> {
    let trimmed = key.trim();
    if let Ok(id) = trimmed.parse::<i32>() {
        return Some(id);
    }
    let lower = trimmed.to_ascii_lowercase();
    let rest = lower
        .strip_prefix("track")
        .or_else(|| lower.strip_prefix('t'))?
        .trim_start_matches(['_', '-', ' ']);
    rest.parse::<i32>().ok()
}

/// One generated header-field editor.
#[derive(Debug)]
pub enum HeaderWidget {
    Text {
        field: String,
        edit: Handle<Edit<Msg>>,
    },
    Int {
        field: String,
        spin: Handle<SpinEdit<Msg>>,
    },
    /// An integer header field that names a graphic (a layer's fill tile, or
    /// a future schema `graphic:<file>` header field). It uses the same
    /// thumbnail button, browse button and picker as record graphic fields.
    Graphic {
        field: String,
        spin: Handle<SpinEdit<Msg>>,
        button: Handle<Button<Msg>>,
        #[allow(dead_code)] // read by tests and future wide layouts
        browse: Handle<Button<Msg>>,
        info: GraphicHeaderField,
    },
    Bool {
        field: String,
        check: Handle<CheckBox<Msg>>,
    },
    Enum {
        field: String,
        enum_name: String,
        variants: Vec<String>,
        combo: Handle<ComboBox<Msg>>,
    },
}

/// Size width/height spins, Resize button and clipped-entity notice.
#[derive(Debug)]
pub struct SizeWidgets {
    pub width: Handle<SpinEdit<Msg>>,
    pub height: Handle<SpinEdit<Msg>>,
    /// 3×3 anchor grid choosing which side stays fixed when resizing.
    pub anchor: Handle<Canvas<Msg>>,
    #[allow(dead_code)]
    pub resize: Handle<Button<Msg>>,
    pub clipped: Handle<Label>,
}

/// Music track picker and control combo generated from the `map_music` struct.
#[derive(Debug)]
pub struct MusicWidgets {
    pub field: String,
    pub id_field: String,
    pub picker: Handle<ComboBox<Msg>>,
    pub track_ids: Vec<i32>,
    pub control_field: Option<String>,
    pub control: Option<Handle<ComboBox<Msg>>>,
    pub control_variants: Vec<String>,
}

/// A map header integer field that stores a graphic number rather than a raw
/// id in the editor: a graphic layer's `fill_field` (stored as
/// `resource = graphic + resource_offset`, docs/rendering/map.md §1.1) or a
/// schema header field with a `graphic:<file>` role (resource id directly).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphicHeaderField {
    pub file: String,
    pub resource_offset: i32,
    pub layer_label: String,
    pub layer_key: Option<String>,
}

/// Returns the graphic interpretation of a map header integer field, if any.
pub fn graphic_header_field(schema: &Schema, field_name: &str) -> Option<GraphicHeaderField> {
    let field = schema.field(field_name)?;
    if !matches!(field.ty, FieldType::Int { .. }) {
        return None;
    }
    if let Some(file) = field.roles.iter().find_map(|role| match role {
        Role::Graphic(Some(file)) => Some(file.clone()),
        _ => None,
    }) {
        return Some(GraphicHeaderField {
            layer_label: gfx_lib::library_name_or_file(&file).to_owned(),
            file,
            resource_offset: 0,
            layer_key: None,
        });
    }
    let map_schema = schema.map.as_ref()?;
    let layer = map_schema
        .graphic_layers
        .iter()
        .find(|layer| layer.fill_field.as_deref() == Some(field_name))?;
    Some(GraphicHeaderField {
        file: layer.gfx.clone(),
        resource_offset: layer.resource_offset,
        layer_label: layer.label.clone(),
        layer_key: Some(layer.key.clone()),
    })
}

/// One warp, quest or item that leads to this map.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeadEntry {
    pub kind: String,
    pub name: String,
    pub tile: Option<(i32, i32)>,
    pub target: LeadTarget,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LeadTarget {
    Map { key: Key, tile: (i32, i32) },
    Record { table: String, key: Key },
    Quest { key: Key, state: String },
}

/// Collects every warp, quest and coordinate-bearing record that leads to
/// `map_key`. Warps and quests come from the incremental project reference
/// index; tables use their schema's coordinate roles and the lock when a map
/// is stored as a numeric id. This runs only when the project revision
/// changes, never per redraw.
pub fn collect_leads(
    project: &Project,
    refs: &RefIndex,
    schema: &Schema,
    map_key: &Key,
) -> Vec<LeadEntry> {
    let mut warps = Vec::new();
    let mut quest_states: std::collections::BTreeMap<Key, String> =
        std::collections::BTreeMap::new();
    for site in refs.refs_to("maps", map_key) {
        match &site.source {
            Source::Map {
                key: source_map_key,
                site: map_site,
            } => {
                let Some(def) = schema.entity_layer(&map_site.layer) else {
                    continue;
                };
                if def.role.as_deref() != Some("warp") {
                    continue;
                }
                let Some(map) = project.map_documents.get(source_map_key) else {
                    continue;
                };
                let Some(record) = entity_layer_records(map, &map_site.layer).get(map_site.index)
                else {
                    continue;
                };
                let Some(tile) = entity_coord(&def.fields, record) else {
                    continue;
                };
                warps.push(LeadEntry {
                    kind: "Warp".to_owned(),
                    name: crate::display::map_name(project, source_map_key),
                    tile: Some(tile),
                    target: LeadTarget::Map {
                        key: source_map_key.clone(),
                        tile,
                    },
                });
            }
            Source::Quest { key } => {
                let state = site.path.as_str().to_owned();
                quest_states
                    .entry(key.clone())
                    .and_modify(|existing| {
                        if existing.trim().is_empty() && !state.trim().is_empty() {
                            *existing = state.clone();
                        }
                    })
                    .or_insert(state);
            }
            _ => {}
        }
    }
    let mut quests: Vec<LeadEntry> = quest_states
        .into_iter()
        .map(|(key, state)| {
            let mut name = crate::display::quest_name(project, &key);
            if !state.trim().is_empty() {
                name.push_str(&format!(" ({state})"));
            }
            LeadEntry {
                kind: "Quest".to_owned(),
                name,
                tile: None,
                target: LeadTarget::Quest { key, state },
            }
        })
        .collect();
    let mut records = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for (table, entries) in &project.tables {
        if table == "maps" {
            continue;
        }
        let Some(table_schema) = project.schema(table) else {
            continue;
        };
        for (key, record) in entries {
            let mut found = Vec::new();
            for triple in table_schema.coord_triples(record) {
                let Some(map_value) = record.get(&triple.map.name) else {
                    continue;
                };
                if resolve_map_ref(project, map_value).as_ref() != Some(map_key) {
                    continue;
                }
                let tile =
                    record_i32(record, &triple.x.name).zip(record_i32(record, &triple.y.name));
                found.push(tile);
            }
            for tile in found {
                if !seen.insert((table.clone(), key.clone(), tile)) {
                    continue;
                }
                records.push(LeadEntry {
                    kind: crate::display::table_title_in(Some(project), table),
                    name: crate::display::record_name_opt(Some(project), table, key),
                    tile,
                    target: LeadTarget::Record {
                        table: table.clone(),
                        key: key.clone(),
                    },
                });
            }
        }
    }
    warps.sort_by(|a, b| a.name.cmp(&b.name).then(a.tile.cmp(&b.tile)));
    quests.sort_by(|a, b| a.name.cmp(&b.name));
    records.sort_by(|a, b| {
        a.kind
            .cmp(&b.kind)
            .then(a.name.cmp(&b.name))
            .then(a.tile.cmp(&b.tile))
    });
    warps.extend(quests);
    warps.extend(records);
    warps
}

fn resolve_map_ref(project: &Project, value: &Value) -> Option<Key> {
    match value {
        Value::Ref(RefValue::Key(key)) if project.map_documents.contains_key(key) => {
            Some(key.clone())
        }
        Value::Int(id) if *id > 0 => u32::try_from(*id)
            .ok()
            .and_then(|id| project.lock.table("maps").and_then(|lock| lock.key_of(id)))
            .filter(|key| project.map_documents.contains_key(key.as_str()))
            .cloned(),
        Value::Ref(RefValue::Dangling(id)) => project
            .lock
            .table("maps")
            .and_then(|lock| lock.key_of(*id))
            .filter(|key| project.map_documents.contains_key(key.as_str()))
            .cloned(),
        _ => None,
    }
}

/// State and widgets of the Map Properties dock.
#[derive(Debug)]
pub struct PropertiesDock {
    pub panel: Handle<DockPanel>,
    pub scroll: Handle<ScrollBox>,
    #[cfg(test)]
    pub body: Handle<Panel>,
    pub map_key: Key,
    pub content: Handle<Panel>,
    pub widgets: Vec<HeaderWidget>,
    pub size: Option<SizeWidgets>,
    pub music: Option<MusicWidgets>,
    pub leads: Vec<LeadEntry>,
    pub leads_list: Handle<ListView<Msg>>,
    pub leads_empty: Handle<Label>,
    leads_y: i32,
    leads_revision: u64,
    leads_map_key: Option<Key>,
    pub revision: u64,
    /// Whether the layout was built with the clipped-entities notice row.
    clipped_shown: bool,
    /// Selected anchor cell of the resize grid.
    pub anchor: MapResizeAnchor,
}

const DOCK_WIDTH: i32 = crate::map_edit::palette::PALETTE_WIDTH - 28;
const MARGIN: i32 = 8;
const LABEL_WIDTH: i32 = 82;
const CONTROL_X: i32 = 88;
const CONTROL_WIDTH: i32 = 144;
const ROW_HEIGHT: i32 = 26;
const ANCHOR_CELL: i32 = 12;
const ANCHOR_INSET: i32 = 1;
const ANCHOR_WIDTH: i32 = ANCHOR_CELL * 3 + ANCHOR_INSET * 2;
const ANCHOR_HEIGHT: i32 = ANCHOR_WIDTH;
/// Row height for a graphic-number field: the thumbnail button matches the
/// record editors' 40 px graphic button.
const GRAPHIC_ROW_HEIGHT: i32 = 46;
const GRAPHIC_SPIN_WIDTH: i32 = 66;
const GRAPHIC_BUTTON_LEFT: i32 = CONTROL_X + GRAPHIC_SPIN_WIDTH + 4;
const GRAPHIC_BUTTON_WIDTH: i32 = 44;
const GRAPHIC_BUTTON_HEIGHT: i32 = 40;
const GRAPHIC_BROWSE_LEFT: i32 = GRAPHIC_BUTTON_LEFT + GRAPHIC_BUTTON_WIDTH + 4;
const GRAPHIC_BROWSE_WIDTH: i32 = 22;

/// Builds the Map Properties dock on the right side of `dock` and fills it
/// for `map`.
#[allow(clippy::too_many_arguments)]
pub fn build_dock(
    ui: &mut Ui<Msg>,
    dock: Handle<DockHost<Msg>>,
    map_key: &Key,
    doc: &DocKey,
    project: &Project,
    refs: &RefIndex,
    map: &MapDocument,
    schema: &Schema,
    music_names: &MusicNames,
    source: Option<&AppBitmapSource>,
) -> PropertiesDock {
    let (panel, scroll) = ui.dock_tool(
        dock,
        DockPanel::new("Map Properties")
            .id(PROPERTIES_PANEL_ID)
            .closable(false),
        DockSide::Right,
        ScrollBox::new(),
    );
    populate_dock(
        ui,
        panel,
        scroll,
        map_key,
        doc,
        project,
        refs,
        map,
        schema,
        music_names,
        source,
        MapResizeAnchor::default(),
    )
}

/// Replaces the fields inside the existing Map Properties panel. Keeping the
/// `DockPanel` preserves closed/hidden/auto-hidden/floating state, dock side,
/// group and tab order while the clipped-entities notice row is shown or hidden.
#[allow(clippy::too_many_arguments)]
pub fn rebuild_contents(
    ui: &mut Ui<Msg>,
    dock: &mut PropertiesDock,
    doc: &DocKey,
    project: &Project,
    refs: &RefIndex,
    map: &MapDocument,
    schema: &Schema,
    music_names: &MusicNames,
    source: Option<&AppBitmapSource>,
) {
    let panel = dock.panel;
    let map_key = dock.map_key.clone();
    let anchor = dock.anchor;
    ui.remove(dock.scroll);
    let scroll = ui.add(panel, ScrollBox::new().align(Align::Client));
    let mut rebuilt = populate_dock(
        ui,
        panel,
        scroll,
        &map_key,
        doc,
        project,
        refs,
        map,
        schema,
        music_names,
        source,
        anchor,
    );
    rebuilt.revision = project.revision();
    *dock = rebuilt;
}

#[allow(clippy::too_many_arguments)]
fn populate_dock(
    ui: &mut Ui<Msg>,
    panel: Handle<DockPanel>,
    scroll: Handle<ScrollBox>,
    map_key: &Key,
    doc: &DocKey,
    project: &Project,
    refs: &RefIndex,
    map: &MapDocument,
    schema: &Schema,
    music_names: &MusicNames,
    source: Option<&AppBitmapSource>,
    anchor: MapResizeAnchor,
) -> PropertiesDock {
    let content_height = 520;
    let body = ui.add(
        scroll,
        Panel::new()
            .bevel_outer(Bevel::None)
            .bounds(0, 0, DOCK_WIDTH, content_height),
    );
    let mut y = 8;
    let mut widgets = Vec::new();
    let mut size: Option<SizeWidgets> = None;
    let mut music: Option<MusicWidgets> = None;
    let clipped_now =
        clipped_entities(map, schema, map_width(map, schema), map_height(map, schema)) > 0;

    let size_fields = size_fields(schema);
    let mut built_size = false;

    for field in &schema.fields {
        if field.reserved {
            continue;
        }
        if let Some((width_field, height_field)) = size_fields
            && (field.name == width_field.name || field.name == height_field.name)
        {
            if !built_size {
                built_size = true;
                let width_bounds = tile_bounds(&width_field.ty);
                let height_bounds = tile_bounds(&height_field.ty);
                let width_name = format!(
                    "Map {} in tiles",
                    eostudio_core::link::sentence_case_label(&field_label(width_field))
                );
                let height_name = format!(
                    "Map {} in tiles",
                    eostudio_core::link::sentence_case_label(&field_label(height_field))
                );
                add_label(ui, body, "Size".to_owned(), MARGIN, y + 3, LABEL_WIDTH);
                let width_spin = ui.add(
                    body,
                    SpinEdit::new()
                        .range(width_bounds.0, width_bounds.1)
                        .with_accessible_name(width_name)
                        .bounds(CONTROL_X, y, 46, 21)
                        .anchors(Anchors::LEFT | Anchors::TOP)
                        .with_hint(format!("{} in tiles", field_label(width_field))),
                );
                ui.add(
                    body,
                    Label::new("×")
                        .show_accel_char(false)
                        .bounds(CONTROL_X + 49, y + 4, 12, 14)
                        .anchors(Anchors::LEFT | Anchors::TOP),
                );
                let height_spin = ui.add(
                    body,
                    SpinEdit::new()
                        .range(height_bounds.0, height_bounds.1)
                        .with_accessible_name(height_name)
                        .bounds(CONTROL_X + 64, y, 48, 21)
                        .anchors(Anchors::LEFT | Anchors::TOP)
                        .with_hint(format!("{} in tiles", field_label(height_field))),
                );
                ui.add(
                    body,
                    Label::new("Anchor")
                        .show_accel_char(false)
                        .with_hint("Which side stays fixed while resizing")
                        .bounds(MARGIN, y + 34, LABEL_WIDTH, 14)
                        .anchors(Anchors::LEFT | Anchors::TOP),
                );
                let mouse_doc = doc.clone();
                let key_doc = doc.clone();
                let anchor = ui.add(
                    body,
                    Canvas::new()
                        .focusable(true)
                        .with_accessible_name("Resize anchor: Top Left")
                        .with_accessible_description("Choose which side stays fixed when resizing; arrow keys move the anchor")
                        .bounds(CONTROL_X, y + 24, ANCHOR_WIDTH, ANCHOR_HEIGHT)
                        .anchors(Anchors::LEFT | Anchors::TOP)
                        .on_mouse(move |event| {
                            if !matches!(
                                event.kind,
                                bevel::MouseKind::Down(bevel::MouseButton::Left)
                            ) {
                                return None;
                            }
                            let col = ((event.position.x - ANCHOR_INSET) / ANCHOR_CELL).clamp(0, 2);
                            let row = ((event.position.y - ANCHOR_INSET) / ANCHOR_CELL).clamp(0, 2);
                            Some(Msg::Map(MapMsg::ResizeAnchor {
                                doc: mouse_doc.clone(),
                                anchor: MapResizeAnchor::from_grid(row, col),
                            }))
                        })
                        .on_key(move |event| {
                                if !event.pressed {
                                    return None;
                                }
                                let (dx, dy) = match event.key {
                                    bevel::Key::Left => (-1, 0),
                                    bevel::Key::Right => (1, 0),
                                    bevel::Key::Up => (0, -1),
                                    bevel::Key::Down => (0, 1),
                                    _ => return None,
                                };
                                Some(Msg::Map(MapMsg::ResizeAnchorMove {
                                    doc: key_doc.clone(),
                                    dx,
                                    dy,
                                }))
                            }),
                );
                let resize_doc = doc.clone();
                let resize = ui.add(
                    body,
                    Button::new("Resize")
                        .with_hint("Resize the map and move its contents")
                        .with_accessible_description(
                            "Resize map and move its content from the chosen anchor; anything left outside is removed after confirmation",
                        )
                        .bounds(CONTROL_X + 46, y + 24, 76, 22)
                        .anchors(Anchors::LEFT | Anchors::TOP)
                        .on_click(Msg::Map(MapMsg::ResizeRequest { doc: resize_doc })),
                );
                let clipped = ui.add(
                    body,
                    Label::new("")
                        .show_accel_char(false)
                        .visible(clipped_now)
                        .text_color(ColorRole::GrayText)
                        .bounds(MARGIN, y + 68, DOCK_WIDTH - 2 * MARGIN, 14)
                        .anchors(Anchors::LEFT | Anchors::RIGHT | Anchors::TOP),
                );
                size = Some(SizeWidgets {
                    width: width_spin,
                    height: height_spin,
                    anchor,
                    resize,
                    clipped,
                });
                y += if clipped_now { 86 } else { 68 };
            }
            continue;
        }
        if field.role(&Role::MapMusic) {
            let FieldType::Struct(subfields) = &field.ty else {
                continue;
            };
            let Some(id_field) = subfields
                .iter()
                .find(|sub| matches!(sub.ty, FieldType::Int { .. }))
            else {
                continue;
            };
            let control_field = subfields
                .iter()
                .find(|sub| matches!(sub.ty, FieldType::Enum { .. }));
            let (min, max) = int_bounds(&id_field.ty);
            let max_track = max.max(min);
            let track_ids: Vec<i32> = (min..=max_track).collect();
            let labels: Vec<String> = track_ids.iter().map(|id| music_names.label(*id)).collect();
            let track_labels = labels;
            let initial_row = track_ids
                .iter()
                .position(|id| {
                    header_struct_i32(map, &field.name, &id_field.name).unwrap_or(min) == *id
                })
                .unwrap_or(0);
            add_label(ui, body, field_label(field), MARGIN, y + 3, LABEL_WIDTH);
            let path = FieldPath::new(format!("{}.{}", field.name, id_field.name));
            let picker = ui.add(
                body,
                ComboBox::new()
                    .with_accessible_name(field_label(field))
                    .style(ComboStyle::DropDownList)
                    .drop_down_count(14)
                    .items(track_labels)
                    .with_selected(initial_row)
                    .with_hint(field_help(field))
                    .with_accessible_description(format!(
                        "{}\nThe map stores the track number; names come from {MUSIC_FILE}.",
                        field_help_full(field)
                    ))
                    .bounds(CONTROL_X, y, CONTROL_WIDTH, 21)
                    .anchors(Anchors::LEFT | Anchors::RIGHT | Anchors::TOP)
                    .on_change({
                        let doc = doc.clone();
                        let path = path.clone();
                        let track_ids = track_ids.clone();
                        move |row| {
                            let value =
                                row.and_then(|row| track_ids.get(row).copied()).unwrap_or(0);
                            Msg::Map(MapMsg::HeaderEdit {
                                doc: doc.clone(),
                                path: path.clone(),
                                value: Value::Int(i64::from(value)),
                                coalesce: false,
                            })
                        }
                    }),
            );
            y += ROW_HEIGHT;
            let mut control = None;
            let mut control_variants = Vec::new();
            if let Some(control_field) = control_field {
                let variants = enum_variants(schema, &control_field.ty);
                let display_labels = enum_display_labels(schema, &control_field.ty, &variants);
                let path = FieldPath::new(format!("{}.{}", field.name, control_field.name));
                add_label(
                    ui,
                    body,
                    field_label(control_field),
                    MARGIN,
                    y + 3,
                    LABEL_WIDTH,
                );
                let initial = header_enum_index(schema, map, &field.name, control_field, &variants);
                let combo = ui.add(
                    body,
                    ComboBox::new()
                        .with_accessible_name(field_label(control_field))
                        .style(ComboStyle::DropDownList)
                        .items(display_labels)
                        .with_selected(initial.unwrap_or(0))
                        .with_hint(field_help(control_field))
                        .bounds(CONTROL_X, y, CONTROL_WIDTH, 21)
                        .anchors(Anchors::LEFT | Anchors::RIGHT | Anchors::TOP)
                        .on_change({
                            let doc = doc.clone();
                            let path = path.clone();
                            let variants = variants.clone();
                            move |row| {
                                let variant = row
                                    .and_then(|row| variants.get(row).cloned())
                                    .unwrap_or_default();
                                Msg::Map(MapMsg::HeaderEdit {
                                    doc: doc.clone(),
                                    path: path.clone(),
                                    value: Value::Enum(variant),
                                    coalesce: false,
                                })
                            }
                        }),
                );
                let _ = path;
                control = Some(combo);
                control_variants = variants;
                y += ROW_HEIGHT;
            }
            music = Some(MusicWidgets {
                field: field.name.clone(),
                id_field: id_field.name.clone(),
                picker,
                track_ids,
                control_field: control_field.map(|sub| sub.name.clone()),
                control,
                control_variants,
            });
            continue;
        }
        if let Some(info) = graphic_header_field(schema, &field.name) {
            let bounds = int_bounds(&field.ty);
            let initial = map_header_i32(map, &field.name).unwrap_or(bounds.0);
            let label_text = field_label(field);
            add_label(
                ui,
                body,
                label_text.clone(),
                MARGIN,
                y + (GRAPHIC_ROW_HEIGHT - 14) / 2,
                LABEL_WIDTH,
            );
            let path = FieldPath::new(&field.name);
            let spin = ui.add(
                body,
                SpinEdit::new()
                    .range(bounds.0, bounds.1)
                    .with_value(initial)
                    .with_accessible_name(label_text.clone())
                    .with_hint(field_help(field))
                    .bounds(
                        CONTROL_X,
                        y + (GRAPHIC_ROW_HEIGHT - 21) / 2,
                        GRAPHIC_SPIN_WIDTH,
                        21,
                    )
                    .anchors(Anchors::LEFT | Anchors::TOP)
                    .on_change({
                        let doc = doc.clone();
                        let path = path.clone();
                        move |value| {
                            Msg::Map(MapMsg::HeaderEdit {
                                doc: doc.clone(),
                                path: path.clone(),
                                value: Value::Int(i64::from(value)),
                                coalesce: false,
                            })
                        }
                    }),
            );
            let button = ui.add(
                body,
                Button::new("")
                    .with_accessible_name(format!("Choose {}", field_label(field)))
                    .with_hint("Choose a graphic")
                    .on_click(Msg::Editor(EditorMsg::OpenGfxPicker {
                        doc: doc.clone(),
                        path: path.clone(),
                    }))
                    .bounds(
                        GRAPHIC_BUTTON_LEFT,
                        y + (GRAPHIC_ROW_HEIGHT - GRAPHIC_BUTTON_HEIGHT) / 2,
                        GRAPHIC_BUTTON_WIDTH,
                        GRAPHIC_BUTTON_HEIGHT,
                    )
                    .anchors(Anchors::LEFT | Anchors::TOP),
            );
            let browse = ui.add(
                body,
                Button::new("\u{2026}")
                    .with_accessible_name(format!("Browse {}", field_label(field)))
                    .with_hint("Open this graphic in the Graphics Browser")
                    .on_click(Msg::Editor(EditorMsg::BrowseGfx {
                        doc: doc.clone(),
                        path: path.clone(),
                    }))
                    .bounds(
                        GRAPHIC_BROWSE_LEFT,
                        y + (GRAPHIC_ROW_HEIGHT - 21) / 2,
                        GRAPHIC_BROWSE_WIDTH,
                        21,
                    )
                    .anchors(Anchors::LEFT | Anchors::TOP),
            );
            widgets.push(HeaderWidget::Graphic {
                field: field.name.clone(),
                spin,
                button,
                browse,
                info,
            });
            y += GRAPHIC_ROW_HEIGHT;
            continue;
        }
        let label_text = field_label(field);
        let path = FieldPath::new(&field.name);
        match &field.ty {
            FieldType::Bool => {
                let check = ui.add(
                    body,
                    CheckBox::new(label_text)
                        .checked(header_bool(map, &field.name).unwrap_or(false))
                        .with_hint(field_help(field))
                        .bounds(MARGIN, y + 1, DOCK_WIDTH - 2 * MARGIN, 17)
                        .anchors(Anchors::LEFT | Anchors::RIGHT | Anchors::TOP)
                        .on_change({
                            let doc = doc.clone();
                            let path = path.clone();
                            move |checked| {
                                Msg::Map(MapMsg::HeaderEdit {
                                    doc: doc.clone(),
                                    path: path.clone(),
                                    value: Value::Bool(checked),
                                    coalesce: false,
                                })
                            }
                        }),
                );
                widgets.push(HeaderWidget::Bool {
                    field: field.name.clone(),
                    check,
                });
                y += 24;
            }
            FieldType::String { .. } => {
                add_label(ui, body, label_text.clone(), MARGIN, y + 3, LABEL_WIDTH);
                let text = header_string(map, &field.name).unwrap_or_default();
                let mut builder = Edit::new(text)
                    .with_accessible_name(label_text.clone())
                    .with_hint(field_help(field));
                if field.role(&Role::Name) {
                    builder = builder.with_placeholder("Unnamed map \u{2014} type a name");
                }
                let edit = ui.add(
                    body,
                    builder
                        .bounds(CONTROL_X, y, CONTROL_WIDTH, 21)
                        .anchors(Anchors::LEFT | Anchors::RIGHT | Anchors::TOP)
                        .on_change({
                            let doc = doc.clone();
                            let path = path.clone();
                            move |text| {
                                Msg::Map(MapMsg::HeaderEdit {
                                    doc: doc.clone(),
                                    path: path.clone(),
                                    value: Value::Str(text),
                                    coalesce: true,
                                })
                            }
                        }),
                );
                widgets.push(HeaderWidget::Text {
                    field: field.name.clone(),
                    edit,
                });
                y += ROW_HEIGHT;
            }
            FieldType::Int { .. } => {
                let bounds = int_bounds(&field.ty);
                add_label(ui, body, label_text.clone(), MARGIN, y + 3, LABEL_WIDTH);
                let initial = map_header_i32(map, &field.name).unwrap_or(bounds.0);
                let spin = ui.add(
                    body,
                    SpinEdit::new()
                        .range(bounds.0, bounds.1)
                        .with_value(initial)
                        .with_accessible_name(label_text.clone())
                        .with_hint(field_help(field))
                        .bounds(CONTROL_X, y, CONTROL_WIDTH, 21)
                        .anchors(Anchors::LEFT | Anchors::RIGHT | Anchors::TOP)
                        .on_change({
                            let doc = doc.clone();
                            let path = path.clone();
                            move |value| {
                                Msg::Map(MapMsg::HeaderEdit {
                                    doc: doc.clone(),
                                    path: path.clone(),
                                    value: Value::Int(i64::from(value)),
                                    coalesce: false,
                                })
                            }
                        }),
                );
                widgets.push(HeaderWidget::Int {
                    field: field.name.clone(),
                    spin,
                });
                y += ROW_HEIGHT;
            }
            FieldType::Enum { name } => {
                let variants = enum_variants(schema, &field.ty);
                let display_labels = enum_display_labels(schema, &field.ty, &variants);
                add_label(ui, body, label_text.clone(), MARGIN, y + 3, LABEL_WIDTH);
                let initial = header_enum_index_direct(schema, map, field, &variants);
                let combo = ui.add(
                    body,
                    ComboBox::new()
                        .with_accessible_name(label_text.clone())
                        .style(ComboStyle::DropDownList)
                        .items(display_labels)
                        .with_selected(initial.unwrap_or(0))
                        .with_hint(field_help(field))
                        .bounds(CONTROL_X, y, CONTROL_WIDTH, 21)
                        .anchors(Anchors::LEFT | Anchors::RIGHT | Anchors::TOP)
                        .on_change({
                            let doc = doc.clone();
                            let path = path.clone();
                            let variants = variants.clone();
                            move |row| {
                                let variant = row
                                    .and_then(|row| variants.get(row).cloned())
                                    .unwrap_or_default();
                                Msg::Map(MapMsg::HeaderEdit {
                                    doc: doc.clone(),
                                    path: path.clone(),
                                    value: Value::Enum(variant),
                                    coalesce: false,
                                })
                            }
                        }),
                );
                widgets.push(HeaderWidget::Enum {
                    field: field.name.clone(),
                    enum_name: name.clone(),
                    variants,
                    combo,
                });
                y += ROW_HEIGHT;
            }
            FieldType::List { .. } | FieldType::Struct(_) => {}
        }
    }

    let leads_y = y + 4;
    add_label(
        ui,
        body,
        "Leads Here".to_owned(),
        MARGIN,
        leads_y,
        LABEL_WIDTH,
    );
    let leads_list = ui.add(
        body,
        ListView::new()
            .with_accessible_name("Leads Here")
            .with_style(bevel::ListViewStyle::Report)
            .row_height(crate::list_style::TEXT_ROW_HEIGHT)
            .show_header(true)
            .row_select(true)
            .hide_selection(false)
            .column(Column::new("Name").with_width(146))
            .column(Column::new("Tile").with_width(82))
            .bounds(
                MARGIN,
                leads_y + 20,
                DOCK_WIDTH - 2 * MARGIN,
                crate::list_style::TEXT_ROW_HEIGHT + 24,
            )
            .on_click({
                let doc = doc.clone();
                move |row| {
                    Msg::Map(MapMsg::LeadActivate {
                        doc: doc.clone(),
                        row,
                    })
                }
            })
            .on_activate({
                let doc = doc.clone();
                move |row| {
                    Msg::Map(MapMsg::LeadActivate {
                        doc: doc.clone(),
                        row,
                    })
                }
            }),
    );
    let leads_empty = ui.add(
        body,
        Label::new("No warps, quests or items lead to this map.")
            .show_accel_char(false)
            .word_wrap(true)
            .auto_size(false)
            .text_color(ColorRole::GrayText)
            .bounds(MARGIN + 2, leads_y + 20, DOCK_WIDTH - 2 * MARGIN - 4, 32)
            .visible(false),
    );
    let mut dock = PropertiesDock {
        panel,
        scroll,
        #[cfg(test)]
        body,
        map_key: map_key.clone(),
        content: body,
        widgets,
        size,
        music,
        leads: Vec::new(),
        leads_list,
        leads_empty,
        leads_y,
        leads_revision: u64::MAX,
        leads_map_key: None,
        revision: 0,
        clipped_shown: clipped_now,
        anchor,
    };
    refresh(
        ui,
        &mut dock,
        map,
        schema,
        music_names,
        project,
        refs,
        source,
    );
    dock.revision = project.revision();
    dock
}

fn draw_resize_anchor(ui: &mut Ui<Msg>, anchor: MapResizeAnchor, canvas: Handle<Canvas<Msg>>) {
    let window = ui.scheme().window;
    let shadow = ui.scheme().button_shadow;
    let highlight = ui.scheme().highlight;
    let highlight_text = ui.scheme().highlight_text;
    let button_face = ui.scheme().button_face;
    let focused = ui.has_focus(canvas);
    ui[canvas].draw(move |d| {
        d.fill_rect(Rect::new(0, 0, ANCHOR_WIDTH, ANCHOR_HEIGHT), button_face);
        for row in 0..3 {
            for col in 0..3 {
                let x = ANCHOR_INSET + col * ANCHOR_CELL;
                let y = ANCHOR_INSET + row * ANCHOR_CELL;
                let cell = Rect::new(x, y, ANCHOR_CELL - 1, ANCHOR_CELL - 1);
                let selected = anchor.row() == row && anchor.column() == col;
                d.fill_rect(cell, if selected { highlight } else { window });
                d.frame_rect(cell, shadow);
                if selected {
                    let dot = Rect::new(x + 4, y + 4, 3, 3);
                    d.fill_rect(dot, highlight_text);
                }
            }
        }
        if focused {
            d.frame_rect(Rect::new(0, 0, ANCHOR_WIDTH, ANCHOR_HEIGHT), highlight_text);
            d.frame_rect(
                Rect::new(1, 1, ANCHOR_WIDTH - 2, ANCHOR_HEIGHT - 2),
                highlight_text,
            );
        }
    });
}

/// Redraws scheme-colored controls (the resize anchor) after an appearance change.
pub(crate) fn refresh_theme(ui: &mut Ui<Msg>, dock: &PropertiesDock) {
    if let Some(size) = &dock.size {
        draw_resize_anchor(ui, dock.anchor, size.anchor);
    }
}

/// Updates every widget of the dock from the map model. Returns `true` when
/// the clipped-entities notice row appeared or disappeared, so the caller must
/// rebuild the panel with the new reserved height before refreshing it again.
#[allow(clippy::too_many_arguments)]
pub fn refresh(
    ui: &mut Ui<Msg>,
    dock: &mut PropertiesDock,
    map: &MapDocument,
    schema: &Schema,
    music_names: &MusicNames,
    project: &Project,
    refs: &RefIndex,
    source: Option<&AppBitmapSource>,
) -> bool {
    let clipped_now =
        clipped_entities(map, schema, map_width(map, schema), map_height(map, schema)) > 0;
    if clipped_now != dock.clipped_shown {
        return true;
    }
    for widget in &dock.widgets {
        match widget {
            HeaderWidget::Text { field, edit } => {
                let text = header_string(map, field).unwrap_or_default();
                if ui[*edit].text() != text {
                    ui[*edit].set_text(text);
                }
            }
            HeaderWidget::Int { field, spin } => {
                let value = map_header_i32(map, field).unwrap_or(0);
                if ui[*spin].value() != value {
                    ui[*spin].set_value(value);
                }
            }
            HeaderWidget::Graphic {
                field,
                spin,
                button,
                info,
                ..
            } => {
                let value = map_header_i32(map, field).unwrap_or(0);
                if ui[*spin].value() != value {
                    ui[*spin].set_value(value);
                }
                let hint = if value < 1 {
                    "No graphic chosen \u{2014} click to choose a graphic".to_owned()
                } else {
                    format!(
                        "{} graphic \u{2014} click to choose a graphic",
                        project.gfx_display_name(&info.file)
                    )
                };
                if ui[*button].hint() != hint {
                    ui[*button].set_hint(hint);
                }
                if !ui[*button].caption().is_empty() {
                    ui[*button].set_caption("");
                }
                let image = graphic_header_thumbnail(project, source, info, value)
                    .unwrap_or_else(|| table_icon("maps"));
                ui[*button].set_image(Some(image));
            }
            HeaderWidget::Bool { field, check } => {
                let flag = header_bool(map, field).unwrap_or(false);
                if ui[*check].is_checked() != flag {
                    ui[*check].set_checked(flag);
                }
            }
            HeaderWidget::Enum {
                field,
                enum_name,
                variants,
                combo,
            } => {
                let current = header_value(map, field);
                let selected = enum_index(schema, enum_name, current, variants);
                if ui[*combo].selected() != selected {
                    ui[*combo].set_selected(selected);
                }
            }
        }
    }
    if let Some(size) = &dock.size {
        draw_resize_anchor(ui, dock.anchor, size.anchor);
        let anchor_name = format!("Resize anchor: {}", dock.anchor.label());
        if ui[size.anchor].accessible_name() != Some(anchor_name.as_str()) {
            ui[size.anchor].set_accessible_name(anchor_name);
        }
        let (width, height) = map_tile_size(map, schema);
        if ui[size.width].value() != width {
            ui[size.width].set_value(width);
        }
        if ui[size.height].value() != height {
            ui[size.height].set_value(height);
        }
        let clipped =
            clipped_entities(map, schema, map_width(map, schema), map_height(map, schema));
        if clipped == 0 {
            if !ui[size.clipped].caption().is_empty() {
                ui[size.clipped].set_caption("");
            }
            ui[size.clipped].set_visible(false);
        } else {
            let caption = if clipped == 1 {
                "1 entity is outside the map".to_owned()
            } else {
                format!("{clipped} entities are outside the map")
            };
            if ui[size.clipped].caption() != caption {
                ui[size.clipped].set_caption(caption);
            }
            ui[size.clipped].set_visible(true);
            ui[size.clipped].set_text_color(Some(ColorRole::ErrorText.into()));
        }
    }
    if let Some(music) = &dock.music {
        let labels: Vec<String> = music
            .track_ids
            .iter()
            .map(|id| music_names.label(*id))
            .collect();
        // Rebuild the track list so names from music.toml are shown, then keep
        // the map's current track selected.
        ui[music.picker].set_items(labels);
        let id = header_struct_i32(map, &music.field, &music.id_field).unwrap_or(0);
        let selected = music.track_ids.iter().position(|track| *track == id);
        ui[music.picker].set_selected(selected);
        if let (Some(control), Some(control_field)) = (&music.control, &music.control_field) {
            let current = header_struct_value(map, &music.field, control_field);
            let enum_name = schema
                .field(&music.field)
                .and_then(|outer| match &outer.ty {
                    FieldType::Struct(subfields) => subfields
                        .iter()
                        .find(|sub| sub.name == *control_field)
                        .and_then(|sub| match &sub.ty {
                            FieldType::Enum { name } => Some(name.clone()),
                            _ => None,
                        }),
                    _ => None,
                });
            let selected = match enum_name {
                Some(enum_name) => enum_index(
                    schema,
                    &enum_name,
                    current.as_ref(),
                    &music.control_variants,
                ),
                None => None,
            };
            if ui[*control].selected() != selected {
                ui[*control].set_selected(selected);
            }
        }
    }
    let revision = project.revision();
    if dock.leads_revision != revision || dock.leads_map_key.as_ref() != Some(&dock.map_key) {
        dock.leads = collect_leads(project, refs, schema, &dock.map_key);
        dock.leads_revision = revision;
        dock.leads_map_key = Some(dock.map_key.clone());
        let items: Vec<ListItem> = dock
            .leads
            .iter()
            .map(|lead| {
                let tile = lead
                    .tile
                    .map(|(x, y)| format!("({x}, {y})"))
                    .unwrap_or_else(|| "\u{2014}".to_owned());
                ListItem::new(format!("{}: {}", lead.kind, lead.name)).subitem(tile)
            })
            .collect();
        let empty = items.is_empty();
        ui[dock.leads_list].set_items(items);
        ui[dock.leads_list].set_bounds(
            MARGIN,
            dock.leads_y + 20,
            DOCK_WIDTH - 2 * MARGIN,
            if empty {
                1
            } else {
                (dock.leads.len() as i32).clamp(1, 6) * crate::list_style::TEXT_ROW_HEIGHT + 22
            },
        );
        ui[dock.leads_list].set_visible(!empty);
        ui[dock.leads_empty].set_visible(empty);
    }
    let list_height = if dock.leads.is_empty() {
        20
    } else {
        (dock.leads.len() as i32).clamp(1, 6) * crate::list_style::TEXT_ROW_HEIGHT + 22
    };
    let total_height = (dock.leads_y + 24 + list_height + 16).max(520);
    ui[dock.content].set_bounds(0, 0, DOCK_WIDTH, total_height);
    false
}

/// Activates a "Leads Here" row: jumps to the source map tile, opens the item
/// or opens the quest at its referencing state.
pub fn handle_lead_activate(app: &mut crate::app::App, ui: &mut Ui<Msg>, doc: &DocKey, row: usize) {
    let DocKey::Map(map_key) = doc else {
        return;
    };
    let Some(dock) = app.properties_dock.as_ref() else {
        return;
    };
    if dock.map_key != *map_key {
        return;
    }
    let Some(lead) = dock.leads.get(row).cloned() else {
        return;
    };
    match lead.target {
        LeadTarget::Map { key, tile } => app.open_map_at(ui, &key, Some(tile)),
        LeadTarget::Record { table, key } => {
            app.open_record_ref_persistent(ui, &table, &key);
        }
        LeadTarget::Quest { key, state } => {
            let state = (!state.trim().is_empty()).then_some(state);
            app.open_quest_at(ui, &key, None, state.as_deref());
        }
    }
}

/// Inline thumbnail for a map header graphic number, keyed from the layer's
/// graphics library with its `resource_offset` applied.
fn graphic_header_thumbnail(
    project: &Project,
    source: Option<&AppBitmapSource>,
    info: &GraphicHeaderField,
    value: i32,
) -> Option<bevel::Image> {
    let source = source?;
    if value < 1 {
        return None;
    }
    let resource = i64::from(value)
        .checked_add(i64::from(info.resource_offset))
        .and_then(|resource| u32::try_from(resource).ok())?;
    let entry = gfx_lib::group_entries(&info.file, &[resource])
        .into_iter()
        .find(|entry| {
            entry.resources.contains(&resource)
                || entry.primary_resource(&info.file) == Some(resource)
        })?;
    let layer = info.layer_key.as_deref().and_then(|key| {
        project
            .map_schema()?
            .map
            .as_ref()?
            .graphic_layers
            .iter()
            .find(|layer| layer.key == key)
            .cloned()
    });
    let image = gfx_preview::entry_thumbnail_with_layer(
        project,
        source,
        &info.file,
        &entry,
        layer.as_ref(),
    )?;
    Some(fit_image_height(image, GRAPHIC_BUTTON_HEIGHT as u32))
}

/// Counts every entity record outside the inclusive stored bounds
/// `0..=width, 0..=height`.
pub fn clipped_entities(map: &MapDocument, schema: &Schema, width: i32, height: i32) -> usize {
    let Some(map_schema) = &schema.map else {
        return 0;
    };
    let mut count = 0usize;
    for layer in &map_schema.entity_layers {
        for record in entity_layer_records(map, &layer.key) {
            if let Some((x, y)) = entity_coord(&layer.fields, record)
                && (x < 0 || y < 0 || x > width || y > height)
            {
                count += 1;
            }
        }
    }
    count
}

/// Plain two-column rows for the Resize Map confirmation: the kind of content
/// and its count.
pub fn resize_removal_rows(schema: &Schema, summary: &MapResizeSummary) -> Vec<(String, usize)> {
    let mut rows = Vec::new();
    for (key, count) in &summary.tiles {
        let label = schema
            .graphic_layer(key)
            .map(|layer| layer.label.clone())
            .unwrap_or_else(|| key.clone());
        rows.push((format!("{label} tiles"), *count));
    }
    for (key, count) in &summary.grid_tiles {
        let def = schema.grid_layer(key);
        let label = match def {
            Some(layer)
                if layer.role.as_deref() == Some(eostudio_core::schema::GRID_LAYER_ROLE_SPEC) =>
            {
                "Spec tiles".to_owned()
            }
            Some(layer) => format!("{} tiles", layer.label),
            None => format!("{} tiles", key),
        };
        rows.push((label, *count));
    }
    for (key, count) in &summary.entities {
        let label = schema
            .entity_layer(key)
            .map(crate::display::entity_layer_label)
            .unwrap_or_else(|| key.clone());
        rows.push((label, *count));
    }
    rows
}

/// Plain-language removal lines for status reports and tests, one per kind
/// with its thousands-separated count.
pub fn resize_removal_lines(schema: &Schema, summary: &MapResizeSummary) -> Vec<String> {
    resize_removal_rows(schema, summary)
        .into_iter()
        .map(|(kind, count)| format!("{kind} {}", crate::display::grouped_number(count)))
        .collect()
}

/// Lines naming inbound links clamped to the new edge and a removed relog.
pub fn resize_edge_notices(summary: &MapResizeSummary) -> Vec<String> {
    let mut notices = Vec::new();
    if summary.links_moved_to_edge > 0 {
        let count = summary.links_moved_to_edge;
        notices.push(format!(
            "{count} link{} into this map move{} to its edge",
            if count == 1 { "" } else { "s" },
            if count == 1 { "s" } else { "" }
        ));
    }
    if summary.relog_removed {
        notices.push("The relog position is removed because it falls outside the map".to_owned());
    }
    notices
}

/// Shows the confirmation for a shrinking resize that removes out-of-bounds
/// content. Returns the modal form id; the result arrives as
/// `MapMsg::ResizeResult`.
#[allow(clippy::too_many_arguments)]
pub fn show_resize_confirm_dialog(
    ui: &mut Ui<Msg>,
    owner: FormId,
    doc: &DocKey,
    width: i32,
    height: i32,
    anchor: MapResizeAnchor,
    schema: &Schema,
    summary: &MapResizeSummary,
) -> FormId {
    let width_px = 460;
    let rows = resize_removal_rows(schema, summary);
    let notices = resize_edge_notices(summary);
    let visible_rows = rows.len().clamp(1, 7) as i32;
    let list_top = 52;
    let list_height = if rows.is_empty() {
        0
    } else {
        visible_rows * 20 + 24
    };
    let mut cursor = list_top + if rows.is_empty() { 0 } else { list_height + 8 };
    let notice_height = 28;
    let notice_top = cursor;
    if !notices.is_empty() {
        cursor += notices.len() as i32 * notice_height;
    }
    let undo_y = cursor + 4;
    let buttons_y = undo_y + 16 + 16;
    let height_px = buttons_y + 23 + 12;
    let doc_key = doc.clone();
    let mut form = ui
        .form()
        .caption("Resize Map")
        .client_size(width_px, height_px)
        .border(BorderStyle::Dialog)
        .modal(owner)
        .centered()
        .on_result(move |result| {
            Msg::Map(MapMsg::ResizeResult {
                doc: doc_key.clone(),
                width,
                height,
                anchor,
                result,
            })
        });
    let intro = if rows.is_empty() {
        let affected = match (summary.links_moved_to_edge > 0, summary.relog_removed) {
            (true, true) => "links and the relog",
            (true, false) => "links",
            (false, true) => "the relog position",
            (false, false) => "content",
        };
        format!(
            "Resizing to {width} \u{00d7} {height} changes {affected} outside the new map bounds:"
        )
    } else {
        format!("Resizing to {width} \u{00d7} {height} removes content outside the new map bounds:")
    };
    form.add(
        Label::new(intro)
            .show_accel_char(false)
            .word_wrap(true)
            .bounds(14, 12, width_px - 28, 34),
    );
    if !rows.is_empty() {
        let list_width = width_px - 24;
        let kind_width = 260;
        let count_width = list_width - kind_width;
        let items: Vec<ListItem> = rows
            .iter()
            .map(|(kind, count)| {
                ListItem::new(kind.clone()).subitem(crate::display::grouped_number(*count))
            })
            .collect();
        form.add(
            ListView::new()
                .with_accessible_name("Removed content")
                .with_style(bevel::ListViewStyle::Report)
                .row_height(crate::list_style::TEXT_ROW_HEIGHT)
                .show_header(true)
                .row_select(false)
                .column(Column::new("Kind").with_width(kind_width))
                .column(Column::new("Count").with_width(count_width))
                .items(items)
                .bounds(12, list_top, list_width, list_height),
        );
    }
    for (index, notice) in notices.iter().enumerate() {
        form.add(
            Label::new(notice.clone())
                .show_accel_char(false)
                .word_wrap(true)
                .bounds(
                    14,
                    notice_top + index as i32 * notice_height,
                    width_px - 28,
                    notice_height - 2,
                ),
        );
    }
    form.add(
        Label::new("Undo restores everything in one step.")
            .show_accel_char(false)
            .text_color(ColorRole::GrayText)
            .bounds(14, undo_y, width_px - 28, 16),
    );
    form.add(Button::new("&Resize").modal_result(ModalResult::Ok).bounds(
        width_px - 14 - 75 - 8 - 78,
        buttons_y,
        75,
        23,
    ));
    let cancel = form.add(
        Button::new("Cancel")
            .default(true)
            .cancel(true)
            .modal_result(ModalResult::Cancel)
            .bounds(width_px - 14 - 78, buttons_y, 78, 23),
    );
    form.ui().focus(cancel);
    form.id()
}

fn add_label(
    ui: &mut Ui<Msg>,
    parent: Handle<Panel>,
    text: String,
    x: i32,
    y: i32,
    width: i32,
) -> Handle<Label> {
    ui.add(
        parent,
        Label::new(text)
            .show_accel_char(false)
            .bounds(x, y, width, 14)
            .anchors(Anchors::LEFT | Anchors::TOP),
    )
}

fn field_label(field: &Field) -> String {
    crate::display::field_label(field)
}

fn field_help_full(field: &Field) -> String {
    let mut text = field.hints.help.clone().unwrap_or_default();
    let limit = match &field.ty {
        FieldType::Int { min, max } => Some(format!("Range {min}–{max}")),
        FieldType::String { max_length } => Some(format!("Max length {max_length}")),
        _ => None,
    };
    if let Some(limit) = limit {
        if text.is_empty() {
            text = limit;
        } else {
            text.push('\n');
            text.push_str(&limit);
        }
    }
    text
}

/// A short one-line tooltip for a map field; the full help is the accessible description.
fn field_help(field: &Field) -> String {
    crate::editor::record::compact_field_hint(&field_help_full(field))
}

fn int_bounds(ty: &FieldType) -> (i32, i32) {
    let FieldType::Int { min, max } = ty else {
        return (0, 0);
    };
    let min = i32::try_from(*min).unwrap_or(i32::MIN);
    let max = i32::try_from(*max).unwrap_or(i32::MAX);
    (min.min(max), max.max(min))
}

/// Tile-count bounds for a stored map width/height field: the schema stores
/// the highest coordinate, so a stored 0..=252 allows 1..=253 tiles.
fn tile_bounds(ty: &FieldType) -> (i32, i32) {
    let (min, max) = int_bounds(ty);
    (min.saturating_add(1).max(1), max.saturating_add(1))
}

fn enum_variants(schema: &Schema, ty: &FieldType) -> Vec<String> {
    let FieldType::Enum { name } = ty else {
        return Vec::new();
    };
    schema
        .enum_def(name)
        .map(|definition| definition.values.keys().cloned().collect())
        .unwrap_or_default()
}

fn enum_display_labels(schema: &Schema, ty: &FieldType, variants: &[String]) -> Vec<String> {
    let FieldType::Enum { name } = ty else {
        return variants.to_vec();
    };
    crate::display::enum_display_labels(schema, name, variants)
}

fn enum_index(
    schema: &Schema,
    enum_name: &str,
    value: Option<&Value>,
    variants: &[String],
) -> Option<usize> {
    match value {
        Some(Value::Enum(label)) => variants.iter().position(|variant| variant == label),
        Some(Value::Int(number)) => {
            let label = schema.enum_def(enum_name)?.variant(*number)?;
            variants.iter().position(|variant| variant == label)
        }
        _ => None,
    }
}

fn header_value<'a>(map: &'a MapDocument, field: &str) -> Option<&'a Value> {
    map.header.get(field)
}

fn header_string(map: &MapDocument, field: &str) -> Option<String> {
    match map.header.get(field) {
        Some(Value::Str(text)) => Some(text.clone()),
        _ => None,
    }
}

fn header_bool(map: &MapDocument, field: &str) -> Option<bool> {
    match map.header.get(field) {
        Some(Value::Bool(flag)) => Some(*flag),
        _ => None,
    }
}

fn map_header_i32(map: &MapDocument, field: &str) -> Option<i32> {
    match map.header.get(field) {
        Some(Value::Int(number)) => i32::try_from(*number).ok(),
        _ => None,
    }
}

fn header_struct_i32(map: &MapDocument, field: &str, subfield: &str) -> Option<i32> {
    match header_struct_value(map, field, subfield) {
        Some(Value::Int(number)) => i32::try_from(number).ok(),
        _ => None,
    }
}

fn header_struct_value(map: &MapDocument, field: &str, subfield: &str) -> Option<Value> {
    match map.header.get(field) {
        Some(Value::Struct(record)) => record.get(subfield).cloned(),
        _ => None,
    }
}

fn header_enum_index(
    schema: &Schema,
    map: &MapDocument,
    field: &str,
    subfield: &Field,
    variants: &[String],
) -> Option<usize> {
    let value = header_struct_value(map, field, &subfield.name);
    enum_name_index(schema, &subfield.ty, value.as_ref(), variants)
}

fn enum_name_index(
    schema: &Schema,
    ty: &FieldType,
    value: Option<&Value>,
    variants: &[String],
) -> Option<usize> {
    let FieldType::Enum { name } = ty else {
        return None;
    };
    enum_index(schema, name, value, variants)
}

fn header_enum_index_direct(
    schema: &Schema,
    map: &MapDocument,
    field: &Field,
    variants: &[String],
) -> Option<usize> {
    let value = header_value(map, &field.name);
    enum_name_index(schema, &field.ty, value, variants)
}

fn size_fields(schema: &Schema) -> Option<(&Field, &Field)> {
    let width = schema
        .fields
        .iter()
        .find(|field| field.role(&Role::MapWidth))?;
    let height = schema
        .fields
        .iter()
        .find(|field| field.role(&Role::MapHeight))?;
    Some((width, height))
}

/// Reads the map's stored width/height through the schema roles.
#[allow(dead_code)]
pub fn map_size_fields(schema: &Schema) -> Option<(String, String)> {
    let (width, height) = size_fields(schema)?;
    Some((width.name.clone(), height.name.clone()))
}

/// Finds the `map_music` header field and its track-id / control subfields.
#[allow(dead_code)]
pub fn music_field(schema: &Schema) -> Option<(&Field, &Field, Option<&Field>)> {
    let field = schema
        .fields
        .iter()
        .find(|field| field.role(&Role::MapMusic))?;
    let FieldType::Struct(subfields) = &field.ty else {
        return None;
    };
    let id = subfields
        .iter()
        .find(|sub| matches!(sub.ty, FieldType::Int { .. }))?;
    let control = subfields
        .iter()
        .find(|sub| matches!(sub.ty, FieldType::Enum { .. }));
    Some((field, id, control))
}

/// Resolves a filtered table lookup to its labeled choices (schema-driven).
/// Used by the generated entity forms for key/door fields.
pub fn lookup_choices(project: &Project, lookup: &FieldLookup) -> Vec<LookupEntry> {
    lookup_entries(project, lookup)
}

/// Decodes the stored warp `door` value into the checkbox state and key
/// number. Verified against eo-verity:
/// - `server/src/game/Mapcontrol.cpp:1032-1041`: `lock_key` 0 is no door,
///   1 is a passable door with key 0, and >1 sets the door key to `lock_key`;
/// - `client/game-0.3.29k/Mapprotection.cpp:286-304`: `warp_door` 1 calls
///   `AddDoor(x, y, 0)`, otherwise `AddDoor(x, y, warp_door)`.
///
/// So 0 = open warp, 1 = door without key, >=2 = key number (a Key item's
/// `spec1`; `server/src/game/Players.cpp:437-445`).
pub fn door_state(value: i32) -> (bool, Option<i64>) {
    match value {
        0 => (false, None),
        1 => (true, None),
        key if key >= 2 => (true, Some(i64::from(key))),
        _ => (false, None),
    }
}

/// Encodes the door checkbox and key number back to the binary `door` value.
/// A key number of 1 cannot be represented as a locked door (1 means keyless),
/// matching the client's `warp_door == 1` branch (`Mapprotection.cpp:299-302`).
pub fn door_value(door: bool, key: Option<i64>) -> i64 {
    if !door {
        return 0;
    }
    match key {
        Some(key) if key >= 2 => key,
        _ => 1,
    }
}

/// Label for a field presentation, falling back to the schema field name.
pub fn presentation_label(
    field: &Field,
    presentation: &eostudio_core::schema::FieldPresentation,
) -> String {
    presentation
        .label
        .clone()
        .filter(|label| !label.is_empty())
        .unwrap_or_else(|| crate::display::field_label(field))
}

/// Help text for a field presentation (base + matching case).
pub fn presentation_help(presentation: &eostudio_core::schema::FieldPresentation) -> String {
    presentation.help.clone().unwrap_or_default()
}
