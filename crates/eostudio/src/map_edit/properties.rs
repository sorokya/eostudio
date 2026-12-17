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
    Anchors, Bevel, Button, CheckBox, ColorRole, ComboBox, ComboStyle, DockHost, DockPanel,
    DockSide, Edit, Grid, GridColumn, Handle, Label, Panel, ScrollBox, SpinEdit, Ui,
};
use eostudio_core::edit::FieldPath;
use eostudio_core::keys::Key;
use eostudio_core::map_model::{
    LookupEntry, MapDocument, entity_coord, entity_layer_records, lookup_entries, map_height,
    map_width,
};
use eostudio_core::project::Project;
use eostudio_core::record::{Record, Value};
use eostudio_core::schema::{EntityLayerDef, Field, FieldLookup, FieldType, Role, Schema};

use crate::documents::DocKey;
use crate::msg::{MapMsg, Msg};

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
    pub width_field: String,
    pub height_field: String,
    pub width: Handle<SpinEdit<Msg>>,
    pub height: Handle<SpinEdit<Msg>>,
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

/// Legacy door-key grid generated from the `door_key` entity layer.
#[derive(Debug)]
pub struct DoorsWidgets {
    pub layer_key: String,
    pub fields: Vec<Field>,
    pub grid: Handle<Grid<Msg>>,
    #[allow(dead_code)]
    pub add: Handle<Button<Msg>>,
    pub remove: Handle<Button<Msg>>,
}

/// State and widgets of the Map Properties dock.
#[derive(Debug)]
pub struct PropertiesDock {
    pub panel: Handle<DockPanel>,
    pub map_key: Key,
    pub widgets: Vec<HeaderWidget>,
    pub size: Option<SizeWidgets>,
    pub music: Option<MusicWidgets>,
    pub doors: Option<DoorsWidgets>,
    pub selected_door_row: Option<usize>,
    pub revision: u64,
}

const DOCK_WIDTH: i32 = 240;
const MARGIN: i32 = 8;
const LABEL_WIDTH: i32 = 82;
const CONTROL_X: i32 = 88;
const CONTROL_WIDTH: i32 = 144;
const ROW_HEIGHT: i32 = 26;

/// Builds the Map Properties dock on the right side of `dock` and fills it
/// for `map`.
#[allow(clippy::too_many_arguments)]
pub fn build_dock(
    ui: &mut Ui<Msg>,
    dock: Handle<DockHost<Msg>>,
    map_key: &Key,
    doc: &DocKey,
    project: &Project,
    map: &MapDocument,
    schema: &Schema,
    music_names: &MusicNames,
) -> PropertiesDock {
    let content_height = 520;
    let (panel, scroll) = ui.dock_tool(
        dock,
        DockPanel::new("Map Properties")
            .id(PROPERTIES_PANEL_ID)
            .closable(false),
        DockSide::Right,
        ScrollBox::new(),
    );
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
                let width_bounds = int_bounds(&width_field.ty);
                let height_bounds = int_bounds(&height_field.ty);
                add_label(ui, body, "Size".to_owned(), MARGIN, y + 3, LABEL_WIDTH);
                let width_spin = ui.add(
                    body,
                    SpinEdit::new()
                        .range(width_bounds.0, width_bounds.1)
                        .bounds(CONTROL_X, y, 46, 21)
                        .anchors(Anchors::LEFT | Anchors::TOP)
                        .hint(field_help(width_field)),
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
                        .bounds(CONTROL_X + 64, y, 48, 21)
                        .anchors(Anchors::LEFT | Anchors::TOP)
                        .hint(field_help(height_field)),
                );
                let resize_doc = doc.clone();
                let resize = ui.add(
                    body,
                    Button::new("Resize")
                        .hint("Resize map, keeping content; entities outside bounds are reported")
                        .bounds(CONTROL_X, y + 24, 76, 21)
                        .anchors(Anchors::LEFT | Anchors::TOP)
                        .on_click(Msg::Map(MapMsg::ResizeRequest { doc: resize_doc })),
                );
                let clipped = ui.add(
                    body,
                    Label::new("No clipped entities")
                        .show_accel_char(false)
                        .text_color(ColorRole::GrayText)
                        .bounds(MARGIN, y + 48, DOCK_WIDTH - 2 * MARGIN, 14)
                        .anchors(Anchors::LEFT | Anchors::RIGHT | Anchors::TOP),
                );
                size = Some(SizeWidgets {
                    width_field: width_field.name.clone(),
                    height_field: height_field.name.clone(),
                    width: width_spin,
                    height: height_spin,
                    resize,
                    clipped,
                });
                y += 66;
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
                    .style(ComboStyle::DropDownList)
                    .drop_down_count(14)
                    .items(track_labels)
                    .selected(initial_row)
                    .hint(format!(
                        "{}\nThe map stores the track number; names come from {MUSIC_FILE}.",
                        field_help(field)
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
                        .style(ComboStyle::DropDownList)
                        .items(display_labels)
                        .selected(initial.unwrap_or(0))
                        .hint(field_help(control_field))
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
        let label_text = field_label(field);
        let path = FieldPath::new(&field.name);
        match &field.ty {
            FieldType::Bool => {
                let check = ui.add(
                    body,
                    CheckBox::new(label_text)
                        .checked(header_bool(map, &field.name).unwrap_or(false))
                        .hint(field_help(field))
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
                add_label(ui, body, label_text, MARGIN, y + 3, LABEL_WIDTH);
                let text = header_string(map, &field.name).unwrap_or_default();
                let edit = ui.add(
                    body,
                    Edit::new(text)
                        .hint(field_help(field))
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
                add_label(ui, body, label_text, MARGIN, y + 3, LABEL_WIDTH);
                let initial = map_header_i32(map, &field.name).unwrap_or(bounds.0);
                let spin = ui.add(
                    body,
                    SpinEdit::new()
                        .range(bounds.0, bounds.1)
                        .value(initial)
                        .hint(field_help(field))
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
                add_label(ui, body, label_text, MARGIN, y + 3, LABEL_WIDTH);
                let initial = header_enum_index_direct(schema, map, field, &variants);
                let combo = ui.add(
                    body,
                    ComboBox::new()
                        .style(ComboStyle::DropDownList)
                        .items(display_labels)
                        .selected(initial.unwrap_or(0))
                        .hint(field_help(field))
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

    let mut doors = None;
    if let Some(layer) = schema
        .map
        .as_ref()
        .and_then(|map| {
            map.entity_layers
                .iter()
                .find(|layer| layer.role.as_deref() == Some("door_key"))
        })
        .cloned()
    {
        y += 4;
        ui.add(
            body,
            Label::new("Legacy Door Keys")
                .bold(true)
                .show_accel_char(false)
                .bounds(MARGIN, y, DOCK_WIDTH - 2 * MARGIN, 14)
                .anchors(Anchors::LEFT | Anchors::RIGHT | Anchors::TOP),
        );
        y += 17;
        let fields: Vec<Field> = layer
            .fields
            .iter()
            .filter(|field| {
                matches!(
                    field.ty,
                    FieldType::Int { .. }
                        | FieldType::String { .. }
                        | FieldType::Bool
                        | FieldType::Enum { .. }
                )
            })
            .cloned()
            .collect();
        let mut grid_builder = Grid::new()
            .row_select(true)
            .bounds(MARGIN, y, DOCK_WIDTH - 2 * MARGIN, 86)
            .anchors(Anchors::LEFT | Anchors::RIGHT | Anchors::TOP)
            .on_select({
                let doc = doc.clone();
                move |row, _col| {
                    Msg::Map(MapMsg::DoorKeySelect {
                        doc: doc.clone(),
                        row,
                    })
                }
            })
            .on_edit({
                let doc = doc.clone();
                move |row, col, text| {
                    Msg::Map(MapMsg::DoorKeyCell {
                        doc: doc.clone(),
                        row,
                        col,
                        text,
                    })
                }
            });
        let grid_width = DOCK_WIDTH - 2 * MARGIN;
        let weights: Vec<i32> = fields
            .iter()
            .map(|field| field_label(field).chars().count().max(2) as i32)
            .collect();
        let total_weight: i32 = weights.iter().sum::<i32>().max(1);
        let mut used = 0;
        for (index, field) in fields.iter().enumerate() {
            let width = if index + 1 == fields.len() {
                (grid_width - used).max(40)
            } else {
                ((grid_width * weights[index]) / total_weight).max(40)
            };
            used += width;
            grid_builder = grid_builder.column(GridColumn::new(field_label(field)).width(width));
        }
        let grid = ui.add(body, grid_builder);
        y += 89;
        let add = ui.add(
            body,
            Button::new("+ Add")
                .bounds(MARGIN, y, 76, 21)
                .anchors(Anchors::LEFT | Anchors::TOP)
                .on_click(Msg::Map(MapMsg::DoorKeyAdd { doc: doc.clone() })),
        );
        let remove = ui.add(
            body,
            Button::new("Remove")
                .bounds(MARGIN + 82, y, 76, 21)
                .anchors(Anchors::LEFT | Anchors::TOP)
                .on_click(Msg::Map(MapMsg::DoorKeyRemove { doc: doc.clone() })),
        );
        doors = Some(DoorsWidgets {
            layer_key: layer.key.clone(),
            fields,
            grid,
            add,
            remove,
        });
    }

    let mut dock = PropertiesDock {
        panel,
        map_key: map_key.clone(),
        widgets,
        size,
        music,
        doors,
        selected_door_row: None,
        revision: 0,
    };
    refresh(ui, &mut dock, map, schema, music_names);
    dock.revision = project.revision();
    dock
}

/// Updates every widget of the dock from the map model.
pub fn refresh(
    ui: &mut Ui<Msg>,
    dock: &mut PropertiesDock,
    map: &MapDocument,
    schema: &Schema,
    music_names: &MusicNames,
) {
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
                if ui[*spin].get_value() != value {
                    ui[*spin].set_value(value);
                }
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
                if ui[*combo].selection() != selected {
                    ui[*combo].select(selected);
                }
            }
        }
    }
    if let Some(size) = &dock.size {
        let width = map_header_i32(map, &size.width_field).unwrap_or(0);
        let height = map_header_i32(map, &size.height_field).unwrap_or(0);
        if ui[size.width].get_value() != width {
            ui[size.width].set_value(width);
        }
        if ui[size.height].get_value() != height {
            ui[size.height].set_value(height);
        }
        let clipped =
            clipped_entities(map, schema, map_width(map, schema), map_height(map, schema));
        let caption = if clipped == 0 {
            "No clipped entities".to_owned()
        } else if clipped == 1 {
            "1 clipped entity outside bounds".to_owned()
        } else {
            format!("{clipped} clipped entities outside bounds")
        };
        if ui[size.clipped].caption() != caption {
            ui[size.clipped].set_caption(caption);
        }
        if clipped == 0 {
            ui[size.clipped].set_text_color(Some(ColorRole::GrayText.into()));
        } else {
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
        ui[music.picker].select(selected);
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
            if ui[*control].selection() != selected {
                ui[*control].select(selected);
            }
        }
    }
    if let Some(doors) = &dock.doors {
        let records = entity_layer_records(map, &doors.layer_key);
        let rows: Vec<Vec<String>> = records
            .iter()
            .map(|record| {
                doors
                    .fields
                    .iter()
                    .map(|field| cell_text(record, field))
                    .collect()
            })
            .collect();
        ui[doors.grid].set_cells(rows);
        let has_rows = !records.is_empty();
        ui[doors.remove].set_enabled(has_rows);
    }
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

/// Formats a cell value for a grid column.
pub fn cell_text(record: &Record, field: &Field) -> String {
    match record.get(&field.name) {
        Some(Value::Int(number)) => number.to_string(),
        Some(Value::Str(text)) => text.clone(),
        Some(Value::Bool(flag)) => if *flag { "true" } else { "false" }.to_owned(),
        Some(Value::Enum(label)) => label.clone(),
        Some(Value::List(_)) => "(list)".to_owned(),
        Some(Value::Struct(_)) => "(record)".to_owned(),
        Some(Value::Ref(_)) | None => String::new(),
    }
}

/// Parses text from a map entity grid cell into a schema value.
pub fn parse_cell_value(field: &Field, text: &str) -> Result<Value, String> {
    match &field.ty {
        FieldType::Int { .. } => text
            .trim()
            .parse::<i64>()
            .map(Value::Int)
            .map_err(|_| format!("`{}` is not a whole number", text.trim())),
        FieldType::String { .. } => Ok(Value::Str(text.to_owned())),
        FieldType::Bool => {
            let lower = text.trim().to_ascii_lowercase();
            if matches!(
                lower.as_str(),
                "true" | "yes" | "y" | "1" | "on" | "checked"
            ) {
                Ok(Value::Bool(true))
            } else if matches!(lower.as_str(), "false" | "no" | "n" | "0" | "off") {
                Ok(Value::Bool(false))
            } else {
                Err(format!("`{}` is not a boolean", text.trim()))
            }
        }
        FieldType::Enum { .. } => Ok(Value::Enum(text.trim().to_owned())),
        FieldType::List { .. } | FieldType::Struct(_) => Err("this cell is read-only".to_owned()),
    }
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
    field
        .hints
        .label
        .clone()
        .filter(|label| !label.is_empty())
        .unwrap_or_else(|| crate::editor::record::humanize_name(&field.name))
}

fn field_help(field: &Field) -> String {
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

fn int_bounds(ty: &FieldType) -> (i32, i32) {
    let FieldType::Int { min, max } = ty else {
        return (0, 0);
    };
    let min = i32::try_from(*min).unwrap_or(i32::MIN);
    let max = i32::try_from(*max).unwrap_or(i32::MAX);
    (min.min(max), max.max(min))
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
    variants
        .iter()
        .map(|variant| {
            schema
                .enum_attr_str(name, variant, "label")
                .map(str::to_owned)
                .unwrap_or_else(|| variant.clone())
        })
        .collect()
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

/// Finds the legacy door-key layer definition in a schema.
pub fn door_layer(schema: &Schema) -> Option<&EntityLayerDef> {
    schema
        .map
        .as_ref()?
        .entity_layers
        .iter()
        .find(|layer| layer.role.as_deref() == Some("door_key"))
}

/// Reads the map's stored width/height through the schema roles.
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
        .unwrap_or_else(|| crate::editor::record::humanize_name(&field.name))
}

/// Help text for a field presentation (base + matching case).
pub fn presentation_help(presentation: &eostudio_core::schema::FieldPresentation) -> String {
    presentation.help.clone().unwrap_or_default()
}
