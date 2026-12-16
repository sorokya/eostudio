//! The generated record form (M3 A4).
//!
//! A record schema drives a scrolling column of group boxes. Each field gets a
//! widget by value type: spin/text edit for ints, edit with max length for
//! strings, check box for bools, combo for enums, a read-only reference stub
//! with a "Go to" button for refs, and a grid with row buttons for list of
//! structs. Reserved fields are hidden. Attached tables (drops, talk) follow as
//! their own groups, and a "Used by" group lists reverse references.
//!
//! Reference cells in list grids are app-driven (`GridEdit::App`): F2, Enter,
//! a double-click, the drop button or Alt+Down opens the shared `RecordPicker`
//! at the cell rectangle, and typing opens it pre-filtered. F12 on a focused
//! reference cell is "Go to definition": it opens the referenced record.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;

use bevel::{
    Alignment, Anchors, Button, CheckBox, ColorRole, ComboBox, ComboStyle, Edit, Grid, GridColumn,
    GridEdit, GroupBox, Handle, Label, LinkLabel, Point, Rect, ScrollBox, SpinEdit, TextColor, Ui,
    Widget,
};
use eostudio::table_icons::table_icon;
use eostudio::thumbs::{ThumbKey, ThumbService, record_icon};
use eostudio_core::edit::{self, FieldPath, RecordRef};
use eostudio_core::index::{RefIndex, RefSite, Source};
use eostudio_core::keys::Key;
use eostudio_core::project::Project;
use eostudio_core::record::{Record, RefValue, Value};
use eostudio_core::schema::{Field, FieldType, Role, Schema};

use crate::bitmap_source::AppBitmapSource;
use crate::documents::DocKey;
use crate::editor::preview::{self, RecordPreview};
use crate::editor::ref_field::{self, RefField};
use crate::msg::{EditorMsg, Msg, RefMsg};

pub const GROUP_X: i32 = 8;
pub const GROUP_WIDTH: i32 = 624;
const FIELD_X: i32 = 10;
const FIELD_LABEL_WIDTH: i32 = 132;
const INPUT_X: i32 = 148;
const INPUT_WIDTH: i32 = 300;
const TOP_PAD: i32 = 22;
const ROW_HEIGHT: i32 = 28;
const GRID_WIDTH: i32 = 390;
const BUTTON_X: i32 = 544;
const BUTTON_WIDTH: i32 = 70;

/// The widget bound to one generated form field.
#[derive(Debug, Clone)]
pub enum FieldBinding {
    IntSpin {
        widget: Handle<SpinEdit<Msg>>,
    },
    IntEdit {
        widget: Handle<Edit<Msg>>,
    },
    Str {
        widget: Handle<Edit<Msg>>,
    },
    Bool {
        widget: Handle<CheckBox<Msg>>,
    },
    Enum {
        widget: Handle<ComboBox<Msg>>,
        schema_table: String,
        enum_name: String,
    },
    Ref {
        field: RefField,
    },
}

/// One column of a generated list grid.
#[derive(Debug, Clone)]
pub struct GridColumnSpec {
    /// The struct field, or `None` for a list of primitives.
    pub field: Option<Field>,
    pub label: String,
    pub ty: FieldType,
    pub reference: bool,
}

/// The outer grid a nested list grid belongs to.
#[derive(Debug, Clone)]
pub struct NestedListBinding {
    pub outer_path: FieldPath,
    pub field_name: String,
    /// Human label of the inner list field, e.g. `Ingredients`.
    pub list_label: String,
    /// Selected outer row shared with the grid's dynamic path callbacks;
    /// `usize::MAX` means no row is selected.
    pub row: Rc<Cell<usize>>,
    pub outer_caption_field: Option<Field>,
    pub label: Handle<Label>,
    pub add: Handle<Button<Msg>>,
    pub remove: Handle<Button<Msg>>,
    pub up: Handle<Button<Msg>>,
    pub down: Handle<Button<Msg>>,
}

/// The grid bound to one list field.
#[derive(Debug, Clone)]
pub struct GridBinding {
    pub grid: Handle<Grid<Msg>>,
    pub path: FieldPath,
    pub schema_table: String,
    pub item_fields: Vec<Field>,
    pub columns: Vec<GridColumnSpec>,
    /// Thumbnail key for each reference cell, so `ThumbReady` can fill in an
    /// arrived icon with `set_cell_image` without resetting the selection.
    pub cell_icons: RefCell<Vec<Vec<Option<ThumbKey>>>>,
    /// Set for a grid showing a list nested inside an outer list row.
    pub parent: Option<NestedListBinding>,
}

#[derive(Debug, Clone)]
enum GridPathSource {
    Fixed(FieldPath),
    Nested {
        outer_path: FieldPath,
        field_name: String,
        row: Rc<Cell<usize>>,
    },
}

impl GridPathSource {
    fn current(&self) -> FieldPath {
        match self {
            Self::Fixed(path) => path.clone(),
            Self::Nested {
                outer_path,
                field_name,
                row,
            } => nested_list_path(outer_path, field_name, row.get()),
        }
    }
}

const NESTED_GRID_HEIGHT: i32 = 140;

fn nested_list_path(outer_path: &FieldPath, field_name: &str, row: usize) -> FieldPath {
    if row == usize::MAX {
        FieldPath::new(format!("{}.{}", outer_path.as_str(), field_name))
    } else {
        outer_path.index(row).field(field_name)
    }
}

/// State for one open record document.
#[derive(Debug, Clone)]
pub struct RecordEditor {
    pub target: RecordRef,
    pub scroll: Handle<ScrollBox>,
    pub fields: BTreeMap<FieldPath, FieldBinding>,
    /// Field paths in the order their widgets were created (the schema's order).
    pub field_order: Vec<FieldPath>,
    pub grids: BTreeMap<FieldPath, GridBinding>,
    /// The "..." smart graphic picker button for each `graphic:<file>` or
    /// `doll_graphic` field.
    pub gfx_picker_buttons: BTreeMap<FieldPath, Handle<Button<Msg>>>,
    /// NPC, item or spell preview panel when the table has one.
    pub preview: Option<RecordPreview>,
}

/// Humanises a schema field name: `min_amount` becomes `Min amount`.
pub fn humanize_name(name: &str) -> String {
    let mut out = String::new();
    for (index, part) in name.split('_').filter(|part| !part.is_empty()).enumerate() {
        if index > 0 {
            out.push(' ');
        }
        let mut chars = part.chars();
        if let Some(first) = chars.next() {
            out.extend(first.to_uppercase());
            out.push_str(chars.as_str());
        }
    }
    if out.is_empty() { name.to_owned() } else { out }
}

fn field_label(field: &Field) -> String {
    field
        .hints
        .label
        .clone()
        .filter(|label| !label.is_empty())
        .unwrap_or_else(|| humanize_name(&field.name))
}

fn hidden_field(field: &Field, attached_owner: bool) -> bool {
    field.reserved || field.role(&Role::Id) || (attached_owner && field.role(&Role::Owner))
}

fn collect_groups<'a>(schema: &'a Schema, skip_owner: bool) -> Vec<(String, Vec<&'a Field>)> {
    let mut groups: Vec<(String, Vec<&'a Field>)> = Vec::new();
    for field in &schema.fields {
        if hidden_field(field, skip_owner) {
            continue;
        }
        let group = field
            .hints
            .group
            .clone()
            .filter(|group| !group.is_empty())
            .unwrap_or_else(|| "General".to_owned());
        if let Some((_, fields)) = groups.iter_mut().find(|(name, _)| name == &group) {
            fields.push(field);
        } else {
            groups.push((group, vec![field]));
        }
    }
    groups
}

/// Builds the generated form's group boxes inside `scroll`.
#[allow(clippy::too_many_arguments)]
pub fn build_record_editor(
    ui: &mut Ui<Msg>,
    scroll: Handle<ScrollBox>,
    doc_key: &DocKey,
    target: &RecordRef,
    project: &Project,
    refs: &RefIndex,
    thumbs: Option<&ThumbService>,
    bitmaps: Option<&AppBitmapSource>,
) -> RecordEditor {
    let mut editor = RecordEditor {
        target: target.clone(),
        scroll,
        fields: BTreeMap::new(),
        field_order: Vec::new(),
        grids: BTreeMap::new(),
        gfx_picker_buttons: BTreeMap::new(),
        preview: None,
    };
    let mut y = 8i32;

    if let Some(schema) = project.schema(&target.table) {
        let record = project
            .tables
            .get(&target.table)
            .and_then(|records| records.get(&target.key));
        if let Some(record) = record {
            let (preview, next_y) = preview::build_preview(
                ui,
                scroll,
                doc_key,
                &target.table,
                &target.key,
                project,
                record,
                bitmaps,
                y,
            );
            editor.preview = preview;
            y = next_y;
            for (caption, fields) in collect_groups(schema, false) {
                y = add_group(
                    ui,
                    scroll,
                    doc_key,
                    &mut editor,
                    project,
                    &FieldPath::default(),
                    &schema.table,
                    &caption,
                    &fields,
                    record,
                    y,
                );
            }
        }

        // Attached tables are their own groups at the end.
        let attached_schemas: Vec<Schema> = project
            .attached_schemas(&target.table)
            .into_iter()
            .cloned()
            .collect();
        for attached_schema in attached_schemas {
            let Some(records) = project
                .attached
                .get(&attached_schema.table)
                .and_then(|owners| owners.get(&target.key))
            else {
                continue;
            };
            let title = humanize_name(&attached_schema.table);
            for (index, record) in records.iter().enumerate() {
                let caption = if records.len() > 1 {
                    format!("{title} {}", index + 1)
                } else {
                    title.clone()
                };
                let base = FieldPath::new(&attached_schema.table).index(index);
                let fields: Vec<&Field> = attached_schema
                    .fields
                    .iter()
                    .filter(|field| !hidden_field(field, true))
                    .collect();
                y = add_group(
                    ui,
                    scroll,
                    doc_key,
                    &mut editor,
                    project,
                    &base,
                    &attached_schema.table,
                    &caption,
                    &fields,
                    record,
                    y,
                );
            }
        }
    }

    // "Used by" group: reverse references pointing at this record.
    add_used_by_group(ui, scroll, project, refs, target, y);

    refresh_record_editor(ui, &editor, project, thumbs);
    editor
}

fn bind_field(editor: &mut RecordEditor, path: FieldPath, binding: FieldBinding) {
    if !editor.fields.contains_key(&path) {
        editor.field_order.push(path.clone());
    }
    editor.fields.insert(path, binding);
}

#[allow(clippy::too_many_arguments)]
fn add_group(
    ui: &mut Ui<Msg>,
    scroll: Handle<ScrollBox>,
    doc_key: &DocKey,
    editor: &mut RecordEditor,
    project: &Project,
    base_path: &FieldPath,
    schema_table: &str,
    caption: &str,
    fields: &[&Field],
    record: &Record,
    group_y: i32,
) -> i32 {
    let schema = project.schema(schema_table);
    let group = ui.add(
        scroll,
        GroupBox::new(caption)
            .anchors(Anchors::LEFT | Anchors::RIGHT)
            .bounds(GROUP_X, group_y, GROUP_WIDTH, 48),
    );
    let mut offset = TOP_PAD;
    for field in fields {
        let path = base_path.field(&field.name);
        let help = field.hints.help.clone().unwrap_or_default();
        let unit = field.hints.unit.clone();
        let value = record.get(&field.name);
        let label = Label::new(format!("{}:", field_label(field))).bounds(
            FIELD_X,
            offset + 3,
            FIELD_LABEL_WIDTH,
            14,
        );
        ui.add(group, label);

        match (&field.ty, field.reference.is_some()) {
            (FieldType::Int { .. }, true) => {
                let field = ref_field::build_ref_field(
                    ui,
                    group,
                    doc_key,
                    &path,
                    INPUT_X,
                    offset,
                    INPUT_WIDTH,
                    help.clone(),
                );
                if let Some(unit) = unit.clone() {
                    ui.add(
                        group,
                        Label::new(unit).bounds(INPUT_X + INPUT_WIDTH + 8, offset + 3, 90, 14),
                    );
                }
                bind_field(editor, path, FieldBinding::Ref { field });
                offset += ROW_HEIGHT;
            }
            (FieldType::Int { min, max }, false) => {
                let number = match value {
                    Some(Value::Int(number)) => *number,
                    _ => 0,
                };
                if *min >= i64::from(i32::MIN) && *max <= i64::from(i32::MAX) {
                    let (min_i32, max_i32) = (*min as i32, *max as i32);
                    let widget = SpinEdit::new()
                        .range(min_i32, max_i32)
                        .value(number.clamp(*min, *max) as i32)
                        .hint(help.clone())
                        .on_change({
                            let doc = doc_key.clone();
                            let path = path.clone();
                            move |value| {
                                Msg::Editor(EditorMsg::Int {
                                    doc: doc.clone(),
                                    path: path.clone(),
                                    value: i64::from(value),
                                })
                            }
                        })
                        .bounds(INPUT_X, offset, INPUT_WIDTH, 21);
                    let widget = ui.add(group, widget);
                    bind_field(editor, path.clone(), FieldBinding::IntSpin { widget });
                } else {
                    let widget = Edit::new(number.to_string())
                        .hint(help.clone())
                        .on_change({
                            let doc = doc_key.clone();
                            let path = path.clone();
                            move |text| {
                                Msg::Editor(EditorMsg::IntText {
                                    doc: doc.clone(),
                                    path: path.clone(),
                                    text,
                                })
                            }
                        })
                        .bounds(INPUT_X, offset, INPUT_WIDTH, 21);
                    let widget = ui.add(group, widget);
                    bind_field(editor, path.clone(), FieldBinding::IntEdit { widget });
                }
                let has_gfx_picker = field
                    .roles
                    .iter()
                    .any(|role| matches!(role, Role::Graphic(Some(_)) | Role::DollGraphic));
                if has_gfx_picker {
                    let button = ui.add(
                        group,
                        Button::new("\u{2026}")
                            .hint("Choose a graphic")
                            .bounds(INPUT_X + INPUT_WIDTH + 4, offset, 22, 21)
                            .on_click(Msg::Editor(EditorMsg::OpenGfxPicker {
                                doc: doc_key.clone(),
                                path: path.clone(),
                            })),
                    );
                    editor.gfx_picker_buttons.insert(path.clone(), button);
                    if let Some(unit) = unit.as_deref() {
                        ui.add(
                            group,
                            Label::new(unit).bounds(INPUT_X + INPUT_WIDTH + 30, offset + 3, 80, 14),
                        );
                    }
                } else {
                    add_unit(ui, group, unit.as_deref(), offset);
                }
                offset += ROW_HEIGHT;
            }
            (FieldType::String { max_length }, _) => {
                let text = match value {
                    Some(Value::Str(text)) => text.clone(),
                    _ => String::new(),
                };
                let widget = Edit::new(&text)
                    .max_length(*max_length as usize)
                    .hint(help.clone())
                    .on_change({
                        let doc = doc_key.clone();
                        let path = path.clone();
                        move |value| {
                            Msg::Editor(EditorMsg::Str {
                                doc: doc.clone(),
                                path: path.clone(),
                                value,
                                coalesce: true,
                            })
                        }
                    })
                    .bounds(INPUT_X, offset, INPUT_WIDTH, 21);
                let widget = ui.add(group, widget);
                bind_field(editor, path.clone(), FieldBinding::Str { widget });
                add_unit(ui, group, unit.as_deref(), offset);
                offset += ROW_HEIGHT;
            }
            (FieldType::Bool, _) => {
                let checked = matches!(value, Some(Value::Bool(true)));
                let widget = CheckBox::new("")
                    .checked(checked)
                    .hint(help.clone())
                    .on_change({
                        let doc = doc_key.clone();
                        let path = path.clone();
                        move |value| {
                            Msg::Editor(EditorMsg::Bool {
                                doc: doc.clone(),
                                path: path.clone(),
                                value,
                            })
                        }
                    })
                    .bounds(INPUT_X, offset + 2, INPUT_WIDTH, 17);
                let widget = ui.add(group, widget);
                bind_field(editor, path.clone(), FieldBinding::Bool { widget });
                offset += ROW_HEIGHT;
            }
            (FieldType::Enum { name }, _) => {
                let variants = schema
                    .and_then(|schema| schema.enum_def(name))
                    .map(|definition| definition.values.keys().cloned().collect::<Vec<_>>())
                    .unwrap_or_default();
                let (items, selected) = enum_items(&variants, value);
                let mut combo = ComboBox::new()
                    .style(ComboStyle::DropDownList)
                    .items(items)
                    .hint(help.clone())
                    .on_change({
                        let doc = doc_key.clone();
                        let path = path.clone();
                        move |row| {
                            Msg::Editor(EditorMsg::Enum {
                                doc: doc.clone(),
                                path: path.clone(),
                                row: row.unwrap_or(usize::MAX),
                            })
                        }
                    })
                    .bounds(INPUT_X, offset, INPUT_WIDTH, 21);
                if let Some(row) = selected {
                    combo = combo.selected(row);
                }
                let widget = ui.add(group, combo);
                bind_field(
                    editor,
                    path.clone(),
                    FieldBinding::Enum {
                        widget,
                        schema_table: schema_table.to_owned(),
                        enum_name: name.clone(),
                    },
                );
                add_unit(ui, group, unit.as_deref(), offset);
                offset += ROW_HEIGHT;
            }
            (FieldType::List { item, .. }, _) => {
                offset = add_list_field(
                    ui,
                    group,
                    doc_key,
                    editor,
                    schema,
                    schema_table,
                    &path,
                    item,
                    value,
                    offset,
                );
            }
            (FieldType::Struct(_), _) => {
                ui.add(
                    group,
                    Label::new("(nested record)").bounds(INPUT_X, offset + 3, INPUT_WIDTH, 14),
                );
                offset += ROW_HEIGHT;
            }
        }
    }
    let height = offset + 6;
    ui[group].set_bounds(GROUP_X, group_y, GROUP_WIDTH, height);
    group_y + height + 8
}

fn add_unit(ui: &mut Ui<Msg>, group: Handle<GroupBox>, unit: Option<&str>, y: i32) {
    if let Some(unit) = unit {
        ui.add(
            group,
            Label::new(unit).bounds(INPUT_X + INPUT_WIDTH + 8, y + 3, 90, 14),
        );
    }
}

fn enum_items(variants: &[String], value: Option<&Value>) -> (Vec<String>, Option<usize>) {
    let mut items = variants.to_vec();
    match value {
        Some(Value::Enum(variant)) => {
            if let Some(index) = variants.iter().position(|candidate| candidate == variant) {
                (items, Some(index))
            } else {
                items.push(format!("Unknown ({variant})"));
                let selected = items.len() - 1;
                (items, Some(selected))
            }
        }
        Some(Value::Int(number)) => {
            items.push(format!("Unknown ({number})"));
            let selected = items.len() - 1;
            (items, Some(selected))
        }
        _ => (items, (!variants.is_empty()).then_some(0)),
    }
}

fn columns_for_item(item: &FieldType) -> (Vec<GridColumnSpec>, Vec<Field>) {
    match item {
        FieldType::Struct(fields) => {
            let item_fields: Vec<Field> = fields
                .iter()
                .filter(|field| !hidden_field(field, false))
                .cloned()
                .collect();
            let columns: Vec<GridColumnSpec> = item_fields
                .iter()
                .map(|field| GridColumnSpec {
                    field: Some(field.clone()),
                    label: field_label(field),
                    ty: field.ty.clone(),
                    reference: field.reference.is_some(),
                })
                .collect();
            (columns, item_fields)
        }
        other => (
            vec![GridColumnSpec {
                field: None,
                label: "Value".to_owned(),
                ty: other.clone(),
                reference: false,
            }],
            Vec::new(),
        ),
    }
}

#[allow(clippy::too_many_arguments)]
fn build_list_grid(
    ui: &mut Ui<Msg>,
    group: Handle<GroupBox>,
    doc_key: &DocKey,
    source: &GridPathSource,
    schema: Option<&Schema>,
    columns: &[GridColumnSpec],
    y: i32,
    height: i32,
) -> Handle<Grid<Msg>> {
    let mut grid_builder = Grid::new()
        .header(true)
        .row_select(true)
        .row_resize(false)
        .indicator(false)
        .on_edit({
            let doc = doc_key.clone();
            let source = source.clone();
            move |row, col, text| {
                Msg::Editor(EditorMsg::Cell {
                    doc: doc.clone(),
                    path: source.current(),
                    row,
                    col,
                    text,
                })
            }
        })
        .on_app_edit({
            let doc = doc_key.clone();
            let source = source.clone();
            move |row, col, anchor| {
                Msg::Ref(RefMsg::OpenGridPicker {
                    doc: doc.clone(),
                    path: source.current(),
                    row,
                    col,
                    anchor,
                    filter: None,
                })
            }
        })
        .on_app_edit_text({
            let doc = doc_key.clone();
            let source = source.clone();
            move |row, col, anchor, text| {
                Msg::Ref(RefMsg::OpenGridPicker {
                    doc: doc.clone(),
                    path: source.current(),
                    row,
                    col,
                    anchor,
                    filter: Some(text),
                })
            }
        })
        .on_select({
            let doc = doc_key.clone();
            let source = source.clone();
            move |row, _col| {
                Msg::Editor(EditorMsg::GridSelected {
                    doc: doc.clone(),
                    path: source.current(),
                    row,
                })
            }
        });
    for column in columns {
        let mut grid_column = GridColumn::new(column.label.clone())
            .width(column_width(&column.ty, column.reference))
            .alignment(
                if matches!(column.ty, FieldType::Int { .. }) && !column.reference {
                    Alignment::Right
                } else {
                    Alignment::Left
                },
            );
        grid_column = match &column.ty {
            _ if column.reference => grid_column.app_edit(),
            FieldType::Int { .. } | FieldType::String { .. } => grid_column.edit(GridEdit::Text),
            FieldType::Bool => grid_column.check(),
            FieldType::Enum { name } => {
                let variants = schema
                    .and_then(|schema| schema.enum_def(name))
                    .map(|definition| definition.values.keys().cloned().collect::<Vec<_>>())
                    .unwrap_or_default();
                grid_column.combo(variants)
            }
            FieldType::List { .. } | FieldType::Struct(_) => grid_column.read_only(),
        };
        grid_builder = grid_builder.column(grid_column);
    }
    ui.add(group, grid_builder.bounds(INPUT_X, y, GRID_WIDTH, height))
}

#[allow(clippy::too_many_arguments)]
fn add_list_field(
    ui: &mut Ui<Msg>,
    group: Handle<GroupBox>,
    doc_key: &DocKey,
    editor: &mut RecordEditor,
    schema: Option<&Schema>,
    schema_table: &str,
    list_path: &FieldPath,
    item: &FieldType,
    value: Option<&Value>,
    offset: i32,
) -> i32 {
    let (columns, item_fields) = columns_for_item(item);
    let nested_fields: Vec<Field> = item_fields
        .iter()
        .filter(|field| matches!(field.ty, FieldType::List { .. }))
        .cloned()
        .collect();

    let rows = match value {
        Some(Value::List(values)) => values.len(),
        _ => 0,
    };
    // Leave room for the header, rows and the horizontal scroll bar (wide ref
    // columns can trigger one) so the first row is not clipped.
    let grid_height = (((rows as i32) + 1) * 24 + 20).clamp(72, 160);
    let row_height = grid_height.max(96) + 8;
    let source = GridPathSource::Fixed(list_path.clone());
    let grid = build_list_grid(
        ui,
        group,
        doc_key,
        &source,
        schema,
        &columns,
        offset,
        grid_height,
    );

    ui.add(
        group,
        Button::new("&Add")
            .bounds(BUTTON_X, offset, BUTTON_WIDTH, 21)
            .on_click(Msg::Editor(EditorMsg::AddRow {
                doc: doc_key.clone(),
                path: list_path.clone(),
            })),
    );
    ui.add(
        group,
        Button::new("&Remove")
            .bounds(BUTTON_X, offset + 24, BUTTON_WIDTH, 21)
            .on_click(Msg::Editor(EditorMsg::RemoveRow {
                doc: doc_key.clone(),
                path: list_path.clone(),
            })),
    );
    ui.add(
        group,
        Button::new("&Up")
            .bounds(BUTTON_X, offset + 48, BUTTON_WIDTH, 21)
            .on_click(Msg::Editor(EditorMsg::MoveRow {
                doc: doc_key.clone(),
                path: list_path.clone(),
                delta: -1,
            })),
    );
    ui.add(
        group,
        Button::new("&Down")
            .bounds(BUTTON_X, offset + 72, BUTTON_WIDTH, 21)
            .on_click(Msg::Editor(EditorMsg::MoveRow {
                doc: doc_key.clone(),
                path: list_path.clone(),
                delta: 1,
            })),
    );

    let outer_caption_field = item_fields
        .iter()
        .find(|field| field.reference.is_some())
        .or_else(|| {
            item_fields
                .iter()
                .find(|field| matches!(field.ty, FieldType::String { .. }))
        })
        .cloned();
    editor.grids.insert(
        list_path.clone(),
        GridBinding {
            grid,
            path: list_path.clone(),
            schema_table: schema_table.to_owned(),
            item_fields,
            columns,
            cell_icons: RefCell::new(Vec::new()),
            parent: None,
        },
    );

    let mut next_y = offset + row_height;
    if !nested_fields.is_empty() {
        let selected_row = Rc::new(Cell::new(if rows > 0 { 0 } else { usize::MAX }));
        for field in &nested_fields {
            let FieldType::List {
                item: inner_item, ..
            } = &field.ty
            else {
                continue;
            };
            let (columns, item_fields) = columns_for_item(inner_item);
            let list_label = field_label(field);
            let label = ui.add(
                group,
                Label::new(list_label.clone()).bounds(INPUT_X, next_y, GRID_WIDTH, 16),
            );
            let grid_y = next_y + 20;
            let source = GridPathSource::Nested {
                outer_path: list_path.clone(),
                field_name: field.name.clone(),
                row: selected_row.clone(),
            };
            let path = source.current();
            let grid = build_list_grid(
                ui,
                group,
                doc_key,
                &source,
                schema,
                &columns,
                grid_y,
                NESTED_GRID_HEIGHT,
            );
            let nested_message = |field_name: &str| {
                Msg::Editor(EditorMsg::NestedAddRow {
                    doc: doc_key.clone(),
                    outer_path: list_path.clone(),
                    field_name: field_name.to_owned(),
                })
            };
            let add = ui.add(
                group,
                Button::new("&Add")
                    .bounds(BUTTON_X, grid_y, BUTTON_WIDTH, 21)
                    .on_click(nested_message(&field.name)),
            );
            let remove = ui.add(
                group,
                Button::new("&Remove")
                    .bounds(BUTTON_X, grid_y + 24, BUTTON_WIDTH, 21)
                    .on_click(Msg::Editor(EditorMsg::NestedRemoveRow {
                        doc: doc_key.clone(),
                        outer_path: list_path.clone(),
                        field_name: field.name.clone(),
                    })),
            );
            let up = ui.add(
                group,
                Button::new("&Up")
                    .bounds(BUTTON_X, grid_y + 48, BUTTON_WIDTH, 21)
                    .on_click(Msg::Editor(EditorMsg::NestedMoveRow {
                        doc: doc_key.clone(),
                        outer_path: list_path.clone(),
                        field_name: field.name.clone(),
                        delta: -1,
                    })),
            );
            let down = ui.add(
                group,
                Button::new("&Down")
                    .bounds(BUTTON_X, grid_y + 72, BUTTON_WIDTH, 21)
                    .on_click(Msg::Editor(EditorMsg::NestedMoveRow {
                        doc: doc_key.clone(),
                        outer_path: list_path.clone(),
                        field_name: field.name.clone(),
                        delta: 1,
                    })),
            );
            editor.grids.insert(
                path.clone(),
                GridBinding {
                    grid,
                    path,
                    schema_table: schema_table.to_owned(),
                    item_fields,
                    columns,
                    cell_icons: RefCell::new(Vec::new()),
                    parent: Some(NestedListBinding {
                        outer_path: list_path.clone(),
                        field_name: field.name.clone(),
                        list_label,
                        row: selected_row.clone(),
                        outer_caption_field: outer_caption_field.clone(),
                        label,
                        add,
                        remove,
                        up,
                        down,
                    }),
                },
            );
            next_y = grid_y + NESTED_GRID_HEIGHT + 8;
        }
    }
    next_y
}

fn column_width(ty: &FieldType, reference: bool) -> i32 {
    if reference {
        return 130;
    }
    match ty {
        FieldType::Int { .. } => 86,
        FieldType::String { .. } => 140,
        FieldType::Bool => 60,
        FieldType::Enum { .. } => 110,
        FieldType::List { .. } | FieldType::Struct(_) => 90,
    }
}

/// Formats one "Used by" source as readable text, never a raw path:
/// `<source record name> — <field label>`, with 1-based list positions.
/// Maps show their name and the entity site; quests fall back to the key.
pub(crate) fn format_source_site(project: &Project, site: &RefSite) -> String {
    let path = &site.path;
    let (name, what) = match &site.source {
        Source::Record { table, key } => {
            let name = record_display_name(project, table, key);
            let what = format_field_path(project.schema(table), path);
            (name, what)
        }
        Source::Attached {
            owner_table,
            owner_key,
            table,
            index: _,
        } => {
            let name = record_display_name(project, owner_table, owner_key);
            let what = format_field_path(project.schema(table), path);
            (name, what)
        }
        Source::Map { key, site } => {
            let name = record_display_name(project, "maps", key);
            let what = match site {
                eostudio_core::index::MapSite::Spawn { index } => {
                    format!("NPC spawn #{}", index + 1)
                }
                eostudio_core::index::MapSite::Warp { x, y } => {
                    format!("Warp at ({x}, {y})")
                }
                eostudio_core::index::MapSite::Chest { index } => {
                    format!("Chest item #{}", index + 1)
                }
            };
            (name, what)
        }
        Source::Quest { key } => {
            let name = record_display_name(project, "quests", key);
            let what = format_field_path(None, path);
            let what = if what.is_empty() {
                "Quest reference".to_owned()
            } else {
                what
            };
            (name, what)
        }
    };
    format!("{name} \u{2014} {what}")
}

/// Renders a field path with schema labels and 1-based list positions:
/// `drops[0].item_id` becomes `Drops #1 Item`.
fn format_field_path(schema: Option<&Schema>, path: &FieldPath) -> String {
    let mut parts: Vec<String> = Vec::new();
    let mut current_fields: Option<&[Field]> = schema.map(|schema| schema.fields.as_slice());
    let mut current_type: Option<&FieldType> = None;
    for token in tokenize_path(path.as_str()) {
        match token {
            PathToken::Field(name) => {
                let field =
                    current_fields.and_then(|fields| fields.iter().find(|f| f.name == name));
                let label = match field {
                    Some(field) => {
                        current_type = Some(&field.ty);
                        current_fields = match &field.ty {
                            FieldType::Struct(fields) => Some(fields.as_slice()),
                            _ => None,
                        };
                        field_label(field)
                    }
                    None => {
                        current_type = None;
                        current_fields = None;
                        humanize_name(&name)
                    }
                };
                parts.push(label);
            }
            PathToken::Index(index) => {
                let position = index.parse::<usize>().map(|value| value + 1).ok();
                if let Some(last) = parts.last_mut() {
                    match position {
                        Some(position) => last.push_str(&format!(" #{position}")),
                        None => last.push_str(&format!(" [{index}]")),
                    }
                }
                let item = match current_type {
                    Some(FieldType::List { item, .. }) => Some(item.as_ref()),
                    _ => None,
                };
                current_type = item;
                current_fields = match item {
                    Some(FieldType::Struct(fields)) => Some(fields.as_slice()),
                    _ => None,
                };
            }
        }
    }
    parts.join(" ")
}

enum PathToken {
    Field(String),
    Index(String),
}

fn tokenize_path(path: &str) -> Vec<PathToken> {
    let mut tokens = Vec::new();
    let chars: Vec<char> = path.chars().collect();
    let mut index = 0;
    while index < chars.len() {
        match chars[index] {
            '.' => index += 1,
            '[' => {
                index += 1;
                let start = index;
                while index < chars.len() && chars[index] != ']' {
                    index += 1;
                }
                let value: String = chars[start..index].iter().collect();
                tokens.push(PathToken::Index(value));
                if index < chars.len() {
                    index += 1;
                }
            }
            _ => {
                let start = index;
                while index < chars.len() && chars[index] != '.' && chars[index] != '[' {
                    index += 1;
                }
                let name: String = chars[start..index].iter().collect();
                if !name.is_empty() {
                    tokens.push(PathToken::Field(name));
                }
            }
        }
    }
    tokens
}

fn add_used_by_group(
    ui: &mut Ui<Msg>,
    scroll: Handle<ScrollBox>,
    project: &Project,
    refs: &RefIndex,
    target: &RecordRef,
    group_y: i32,
) -> i32 {
    let sites = refs.refs_to(&target.table, &target.key);
    let group = ui.add(
        scroll,
        GroupBox::new("Used by")
            .anchors(Anchors::LEFT | Anchors::RIGHT)
            .bounds(GROUP_X, group_y, GROUP_WIDTH, 48),
    );
    let mut offset = TOP_PAD;
    if sites.is_empty() {
        ui.add(
            group,
            Label::new("(not referenced)").bounds(FIELD_X, offset + 3, 300, 14),
        );
        offset += 24;
    } else {
        for site in sites {
            let icon_table = match &site.source {
                Source::Record { table, .. } => table.as_str(),
                Source::Attached { table, .. } => table.as_str(),
                Source::Map { .. } => "maps",
                Source::Quest { .. } => "quests",
            };
            ui.add(
                group,
                LinkLabel::new(format_source_site(project, site))
                    .image(eostudio::table_icons::table_icon(icon_table))
                    .bounds(FIELD_X, offset + 1, 10, 15)
                    .on_click(Msg::Editor(EditorMsg::OpenSource {
                        source: site.source.clone(),
                    })),
            );
            offset += 22;
        }
    }
    let height = offset + 6;
    ui[group].set_bounds(GROUP_X, group_y, GROUP_WIDTH, height);
    group_y + height + 8
}

/// Updates every bound widget from the current project model.
pub fn refresh_record_editor(
    ui: &mut Ui<Msg>,
    editor: &RecordEditor,
    project: &Project,
    thumbs: Option<&ThumbService>,
) {
    for (path, binding) in &editor.fields {
        refresh_binding(ui, &editor.target, project, path, binding, thumbs);
    }
    for grid in editor.grids.values() {
        refresh_grid(ui, &editor.target, project, grid, thumbs);
    }
    if let Some(preview) = &editor.preview {
        preview::refresh_preview(
            ui,
            &editor.target.table,
            &editor.target.key,
            preview,
            project,
        );
    }
}

/// Updates only one field widget.
pub fn refresh_field(
    ui: &mut Ui<Msg>,
    editor: &RecordEditor,
    project: &Project,
    path: &FieldPath,
    thumbs: Option<&ThumbService>,
) {
    if let Some(binding) = editor.fields.get(path) {
        refresh_binding(ui, &editor.target, project, path, binding, thumbs);
    }
    if let Some(preview) = &editor.preview {
        preview::refresh_preview(
            ui,
            &editor.target.table,
            &editor.target.key,
            preview,
            project,
        );
    }
}

/// Updates only one list grid, plus any outer grid or nested child grids
/// whose display depends on it.
pub fn refresh_grid_field(
    ui: &mut Ui<Msg>,
    editor: &RecordEditor,
    project: &Project,
    path: &FieldPath,
    thumbs: Option<&ThumbService>,
) {
    let parent_outer = editor
        .grids
        .get(path)
        .and_then(|grid| grid.parent.as_ref())
        .map(|parent| parent.outer_path.clone());
    if let Some(grid) = editor.grids.get(path) {
        refresh_grid(ui, &editor.target, project, grid, thumbs);
    }
    if let Some(outer) = parent_outer
        && let Some(grid) = editor.grids.get(&outer)
    {
        refresh_grid(ui, &editor.target, project, grid, thumbs);
    }
    let nested: Vec<FieldPath> = editor
        .grids
        .iter()
        .filter(|(_, grid)| {
            grid.parent
                .as_ref()
                .is_some_and(|parent| parent.outer_path == *path)
        })
        .map(|(nested_path, _)| nested_path.clone())
        .collect();
    for nested_path in nested {
        if let Some(grid) = editor.grids.get(&nested_path) {
            refresh_grid(ui, &editor.target, project, grid, thumbs);
        }
    }
}

/// Moves the selected outer row of every nested list under `outer_path`,
/// updating the shared row cell and the nested grid's current path key.
pub fn select_nested_row(editor: &mut RecordEditor, outer_path: &FieldPath, row: usize) {
    let keys: Vec<FieldPath> = editor.grids.keys().cloned().collect();
    for key in keys {
        let Some(binding) = editor.grids.get(&key) else {
            continue;
        };
        let Some(parent) = binding.parent.clone() else {
            continue;
        };
        if parent.outer_path != *outer_path {
            continue;
        }
        parent.row.set(row);
        let new_path = nested_list_path(outer_path, &parent.field_name, row);
        if new_path == key {
            continue;
        }
        if let Some(mut binding) = editor.grids.remove(&key) {
            binding.path = new_path.clone();
            editor.grids.insert(new_path, binding);
        }
    }
}

/// Reads every outer grid's current caret row and makes its nested grids
/// follow it. Call after programmatic selection changes and undo/redo.
pub fn sync_nested_selection(ui: &mut Ui<Msg>, editor: &mut RecordEditor) {
    let outers: Vec<(FieldPath, usize)> = editor
        .grids
        .iter()
        .filter(|(_, grid)| grid.parent.is_none())
        .map(|(path, grid)| {
            let row = ui[grid.grid]
                .caret()
                .map(|(row, _)| row)
                .unwrap_or(usize::MAX);
            (path.clone(), row)
        })
        .collect();
    for (path, row) in outers {
        select_nested_row(editor, &path, row);
    }
}

/// The current full path of a nested list grid for resolving its row buttons.
pub fn nested_grid_path(
    editor: &RecordEditor,
    outer_path: &FieldPath,
    field_name: &str,
) -> Option<FieldPath> {
    editor
        .grids
        .values()
        .find(|grid| {
            grid.parent.as_ref().is_some_and(|parent| {
                parent.row.get() != usize::MAX
                    && parent.outer_path == *outer_path
                    && parent.field_name == field_name
            })
        })
        .map(|grid| grid.path.clone())
}

/// Updates grid cell images whose thumbnail just finished decoding.
pub fn apply_grid_thumb_ready(
    ui: &mut Ui<Msg>,
    editor: &RecordEditor,
    key: &ThumbKey,
    image: &bevel::Image,
) {
    for grid in editor.grids.values() {
        let icons = grid.cell_icons.borrow();
        for (row, cells) in icons.iter().enumerate() {
            for (col, cell) in cells.iter().enumerate() {
                if cell.as_ref() == Some(key) {
                    ui[grid.grid].set_cell_image(row, col, Some(image.clone()));
                }
            }
        }
    }
}

/// Focuses the form widget for `path`, for "Go to" navigation from the Problems panel.
///
/// A path inside a list grid (`drops[0].drops[2].rate`) focuses the grid and selects the
/// list row named in the path. Returns whether a widget was focused.
pub fn focus_field(ui: &mut Ui<Msg>, editor: &RecordEditor, path: &FieldPath) -> bool {
    if let Some(binding) = editor.fields.get(path) {
        focus_binding(ui, editor.scroll, binding);
        return true;
    }
    let text = path.as_str();
    let mut best: Option<(&FieldPath, &GridBinding)> = None;
    for (grid_path, grid) in &editor.grids {
        let matches = text == grid_path.as_str()
            || text
                .strip_prefix(grid_path.as_str())
                .is_some_and(|rest| rest.starts_with('[') || rest.starts_with('.'));
        if matches
            && best.is_none_or(|(best_path, _)| grid_path.as_str().len() > best_path.as_str().len())
        {
            best = Some((grid_path, grid));
        }
    }
    let Some((grid_path, grid)) = best else {
        return false;
    };
    ui.focus(grid.grid);
    let rest = &text[grid_path.as_str().len()..];
    if let Some(rest) = rest.strip_prefix('[')
        && let Some((index, _)) = rest.split_once(']')
        && let Ok(row) = index.parse::<usize>()
    {
        ui[grid.grid].select(Some((row, 0)));
    }
    true
}

/// Focuses the first field of the record form and scrolls it into view.
pub fn focus_first_field(ui: &mut Ui<Msg>, editor: &RecordEditor) -> bool {
    for path in &editor.field_order {
        if let Some(binding) = editor.fields.get(path) {
            focus_binding(ui, editor.scroll, binding);
            return true;
        }
    }
    false
}

fn focus_binding(ui: &mut Ui<Msg>, scroll: Handle<ScrollBox>, binding: &FieldBinding) {
    match binding {
        FieldBinding::IntSpin { widget } => focus_and_reveal(ui, scroll, *widget),
        FieldBinding::IntEdit { widget } => focus_and_reveal(ui, scroll, *widget),
        FieldBinding::Str { widget } => focus_and_reveal(ui, scroll, *widget),
        FieldBinding::Bool { widget } => focus_and_reveal(ui, scroll, *widget),
        FieldBinding::Enum { widget, .. } => focus_and_reveal(ui, scroll, *widget),
        FieldBinding::Ref { field } => focus_and_reveal(ui, scroll, field.focus),
    }
}

/// Focuses a widget inside the record form's scroll box and scrolls it into view.
pub fn focus_and_reveal<W: Widget<Msg>>(
    ui: &mut Ui<Msg>,
    scroll: Handle<ScrollBox>,
    widget: Handle<W>,
) {
    let before = ui[scroll].position();
    ui.focus(widget);
    // bevel scrolls a focused child into view itself when its layout is current; only
    // apply the app-side fallback when it did not move the scroll box.
    if ui[scroll].position() == before {
        ensure_widget_visible(ui, scroll, widget);
    }
}

const FOCUS_MARGIN: i32 = 8;

/// How far a viewport must scroll to reveal `target` with `margin` pixels of room.
/// Returns `None` when the target is already fully visible.
fn reveal_delta(viewport: Rect, target: Rect, margin: i32) -> Option<Point> {
    let left = viewport.x + margin;
    let right = viewport.right() - margin;
    let top = viewport.y + margin;
    let bottom = viewport.bottom() - margin;
    let mut dx = 0;
    let mut dy = 0;
    if target.x < left {
        dx = target.x - left;
    } else if target.right() > right {
        dx = target.right() - right;
    }
    if target.y < top {
        dy = target.y - top;
    } else if target.bottom() > bottom {
        dy = target.bottom() - bottom;
    }
    (dx != 0 || dy != 0).then_some(Point::new(dx, dy))
}

/// Scrolls the record form's `scroll` box just enough to show `widget` (with a small margin),
/// as VCL's `AutoScrollInView` does for programmatic focus changes.
pub fn ensure_widget_visible<W: Widget<Msg>>(
    ui: &mut Ui<Msg>,
    scroll: Handle<ScrollBox>,
    widget: Handle<W>,
) {
    let (Some(viewport), Some(target)) = (ui.widget_rect(scroll), ui.widget_rect(widget)) else {
        return;
    };
    let Some(delta) = reveal_delta(viewport, target, FOCUS_MARGIN) else {
        return;
    };
    let position = ui[scroll].position();
    ui[scroll].scroll_to(Point::new(
        (position.x + delta.x).max(0),
        (position.y + delta.y).max(0),
    ));
}

fn refresh_binding(
    ui: &mut Ui<Msg>,
    target: &RecordRef,
    project: &Project,
    path: &FieldPath,
    binding: &FieldBinding,
    thumbs: Option<&ThumbService>,
) {
    match binding {
        FieldBinding::IntSpin { widget } => {
            if let Ok(Value::Int(number)) = edit::value_at(project, target, path) {
                let min = i64::from(ui[*widget].min());
                let max = i64::from(ui[*widget].max());
                let clamped = number.clamp(min, max) as i32;
                ui[*widget].set_value(clamped);
            }
        }
        FieldBinding::IntEdit { widget } => {
            if let Ok(value) = edit::value_at(project, target, path)
                && let Value::Int(number) = value
            {
                let text = number.to_string();
                if ui[*widget].text() != text {
                    ui[*widget].set_text(text);
                }
            }
        }
        FieldBinding::Str { widget } => {
            if let Ok(Value::Str(text)) = edit::value_at(project, target, path)
                && ui[*widget].text() != text
            {
                ui[*widget].set_text(text);
            }
        }
        FieldBinding::Bool { widget } => {
            if let Ok(Value::Bool(checked)) = edit::value_at(project, target, path)
                && ui[*widget].is_checked() != checked
            {
                ui[*widget].set_checked(checked);
            }
        }
        FieldBinding::Enum {
            widget,
            schema_table,
            enum_name,
        } => {
            let variants = project
                .schema(schema_table)
                .and_then(|schema| schema.enum_def(enum_name))
                .map(|definition| definition.values.keys().cloned().collect::<Vec<_>>())
                .unwrap_or_default();
            let value = edit::value_at(project, target, path).ok();
            let (items, selected) = enum_items(&variants, value.as_ref());
            ui[*widget].set_items(items);
            ui[*widget].select(selected);
        }
        FieldBinding::Ref { field } => {
            ref_field::refresh_ref_field(ui, field, target, project, path, thumbs);
        }
    }
}

fn outer_row_caption(
    project: &Project,
    target: &RecordRef,
    parent: &NestedListBinding,
    row: usize,
) -> String {
    let Some(field) = &parent.outer_caption_field else {
        return format!("row {}", row + 1);
    };
    let path = parent.outer_path.index(row).field(&field.name);
    if let Ok(Some(info)) = edit::reference_info(project, target, &path) {
        return format_ref_value(project, info.table.as_deref(), &info.value).0;
    }
    match edit::value_at(project, target, &path) {
        Ok(Value::Str(text)) if !text.is_empty() => text,
        _ => format!("row {}", row + 1),
    }
}

fn refresh_grid(
    ui: &mut Ui<Msg>,
    target: &RecordRef,
    project: &Project,
    grid: &GridBinding,
    thumbs: Option<&ThumbService>,
) {
    let rows = if let Some(parent) = &grid.parent {
        let row = parent.row.get();
        let enabled = row != usize::MAX;
        for button in [parent.add, parent.remove, parent.up, parent.down] {
            ui[button].set_enabled(enabled);
        }
        if row == usize::MAX {
            ui[parent.label].set_caption(format!("{} of (no row selected)", parent.list_label));
            ui[grid.grid].set_cells(Vec::<Vec<String>>::new());
            *grid.cell_icons.borrow_mut() = Vec::new();
            return;
        }
        let caption = outer_row_caption(project, target, parent, row);
        ui[parent.label].set_caption(format!("{} of {caption}", parent.list_label));
        match edit::value_at(project, target, &grid.path) {
            Ok(Value::List(rows)) => rows,
            _ => Vec::new(),
        }
    } else {
        match edit::value_at(project, target, &grid.path) {
            Ok(Value::List(rows)) => rows,
            _ => Vec::new(),
        }
    };
    let schema = project.schema(&grid.schema_table);
    let mut cells: Vec<Vec<String>> = Vec::with_capacity(rows.len());
    let mut icons: Vec<Vec<Option<ThumbKey>>> = Vec::with_capacity(rows.len());
    let mut images: Vec<Vec<Option<bevel::Image>>> = Vec::with_capacity(rows.len());
    let mut errors: Vec<Vec<bool>> = Vec::with_capacity(rows.len());
    for row in &rows {
        let mut row_text = Vec::with_capacity(grid.columns.len());
        let mut row_icons = Vec::with_capacity(grid.columns.len());
        let mut row_images = Vec::with_capacity(grid.columns.len());
        let mut row_errors = Vec::with_capacity(grid.columns.len());
        for column in &grid.columns {
            let text;
            let mut icon_key = None;
            let mut image = None;
            let mut error = false;
            if let Some(field) = &column.field
                && let Value::Struct(record) = row
            {
                let value = record.get(&field.name);
                let target_table = if column.reference {
                    schema.and_then(|schema| {
                        edit::field_reference_table(field, &grid.item_fields, schema, record)
                    })
                } else {
                    None
                };
                if column.reference {
                    let cell = grid_ref_cell(project, target_table.as_deref(), value, thumbs);
                    text = cell.text;
                    icon_key = cell.icon_key;
                    image = cell.image;
                    error = cell.error;
                } else {
                    text = format_grid_value(project, &column.ty, false, None, value, schema);
                }
            } else if column.field.is_none() {
                text = format_grid_value(project, &column.ty, false, None, Some(row), schema);
            } else {
                text = String::new();
            }
            row_text.push(text);
            row_icons.push(icon_key);
            row_images.push(image);
            row_errors.push(error);
        }
        cells.push(row_text);
        icons.push(row_icons);
        images.push(row_images);
        errors.push(row_errors);
    }
    ui[grid.grid].set_cells(cells);
    for (row, row_images) in images.iter().enumerate() {
        for (col, image) in row_images.iter().enumerate() {
            if let Some(image) = image {
                ui[grid.grid].set_cell_image(row, col, Some(image.clone()));
            }
        }
    }
    for (row, row_errors) in errors.iter().enumerate() {
        for (col, error) in row_errors.iter().enumerate() {
            if *error {
                ui[grid.grid].set_cell_color(row, col, Some(TextColor::Role(ColorRole::ErrorText)));
            }
        }
    }
    *grid.cell_icons.borrow_mut() = icons;
}

struct GridRefCell {
    text: String,
    icon_key: Option<ThumbKey>,
    image: Option<bevel::Image>,
    error: bool,
}

fn grid_ref_cell(
    project: &Project,
    table: Option<&str>,
    value: Option<&Value>,
    thumbs: Option<&ThumbService>,
) -> GridRefCell {
    let fallback = table_icon(table.unwrap_or(""));
    let value = value.cloned().unwrap_or(Value::Ref(RefValue::None));
    let mut icon_key = None;
    let (text, error) = match &value {
        Value::Ref(RefValue::Key(key)) => match table {
            Some(table) => {
                if let Some(record) = project
                    .tables
                    .get(table)
                    .and_then(|records| records.get(key))
                {
                    icon_key = record_icon(project, table, record).map(|mut icon| {
                        icon.size = eostudio::thumbs::ThumbSize::Small16;
                        icon
                    });
                    (record_display_name(project, table, key), false)
                } else if (table == "maps" || table == "quests")
                    && record_exists(project, table, key)
                {
                    (record_display_name(project, table, key), false)
                } else {
                    (format!("missing: {}", key.as_str()), true)
                }
            }
            None => (format!("unresolved: {}", key.as_str()), true),
        },
        Value::Ref(RefValue::Dangling(id)) => (format!("dangling #{id}"), true),
        Value::Ref(RefValue::None) | Value::Int(0) => ("(none)".to_owned(), false),
        Value::Int(number) => (format!("id {number}"), true),
        _ => ("(none)".to_owned(), false),
    };
    let image = match (&icon_key, thumbs) {
        (Some(key), Some(service)) => service
            .request(key.clone())
            .unwrap_or_else(|| fallback.clone()),
        _ => fallback,
    };
    GridRefCell {
        text,
        icon_key,
        image: Some(image),
        error,
    }
}

fn format_grid_value(
    project: &Project,
    ty: &FieldType,
    reference: bool,
    target_table: Option<&str>,
    value: Option<&Value>,
    schema: Option<&Schema>,
) -> String {
    let Some(value) = value else {
        return String::new();
    };
    if reference {
        return format_ref_value(project, target_table, value).0;
    }
    match (ty, value) {
        (FieldType::Int { .. }, Value::Int(number)) => number.to_string(),
        (FieldType::String { .. }, Value::Str(text)) => text.clone(),
        (FieldType::Bool, Value::Bool(checked)) => {
            if *checked {
                "true".to_owned()
            } else {
                "false".to_owned()
            }
        }
        (FieldType::Enum { name }, Value::Enum(variant)) => {
            let known = schema
                .and_then(|schema| schema.enum_def(name))
                .is_some_and(|definition| definition.value(variant).is_some());
            if known {
                variant.clone()
            } else {
                format!("Unknown ({variant})")
            }
        }
        (FieldType::Enum { .. }, Value::Int(number)) => format!("Unknown ({number})"),
        (FieldType::List { .. }, Value::List(items)) => format!("{} item(s)", items.len()),
        (FieldType::Struct(_), Value::Struct(_)) => "{...}".to_owned(),
        (_, Value::Enum(variant)) => variant.clone(),
        (_, Value::Int(number)) => number.to_string(),
        (_, Value::Str(text)) => text.clone(),
        (_, Value::Bool(checked)) => {
            if *checked {
                "true".to_owned()
            } else {
                "false".to_owned()
            }
        }
        _ => String::new(),
    }
}

fn format_ref_value(project: &Project, table: Option<&str>, value: &Value) -> (String, bool, bool) {
    match value {
        Value::Ref(RefValue::None) => ("(none)".to_owned(), false, false),
        Value::Ref(RefValue::Dangling(id)) => (format!("dangling id {id}"), true, false),
        Value::Ref(RefValue::Key(key)) => {
            let Some(table) = table else {
                return (format!("unresolved: {key}"), true, false);
            };
            if record_exists(project, table, key) {
                (record_display_name(project, table, key), false, true)
            } else {
                (format!("missing: {key}"), true, false)
            }
        }
        Value::Int(0) => ("(none)".to_owned(), false, false),
        Value::Int(number) => (format!("id {number}"), false, false),
        _ => ("(none)".to_owned(), false, false),
    }
}

fn record_exists(project: &Project, table: &str, key: &Key) -> bool {
    match table {
        "maps" => project.maps.contains_key(key),
        "quests" => project.quests.contains_key(key),
        _ => project
            .tables
            .get(table)
            .is_some_and(|records| records.contains_key(key)),
    }
}

fn record_display_name(project: &Project, table: &str, key: &Key) -> String {
    match table {
        "maps" => project
            .maps
            .get(key)
            .map(|map| map.header.name.trim().to_owned())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| key.to_string()),
        "quests" => project
            .quests
            .get(key)
            .map(|_| key.to_string())
            .unwrap_or_else(|| key.to_string()),
        _ => {
            let schema = project.schema(table);
            let record = project
                .tables
                .get(table)
                .and_then(|records| records.get(key));
            if let (Some(schema), Some(record)) = (schema, record)
                && let Some(field) = schema.fields.iter().find(|field| field.role(&Role::Name))
                && let Some(Value::Str(name)) = record.get(&field.name)
                && !name.is_empty()
            {
                return name.clone();
            }
            key.to_string()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eostudio_core::index::MapSite;
    use eostudio_core::keys::Key;
    use eostudio_core::map::{MapGraphicLayer, MapHeader, ProjectMap};
    use eostudio_core::project::{QuestDialect, QuestSource, blank_record};

    fn key(name: &str) -> Key {
        Key::new(name).expect("valid key")
    }

    fn named_record(project: &Project, table: &str, name: &str) -> Record {
        let schema = project.schema(table).expect("schema");
        let mut record = blank_record(schema);
        record.insert("name".to_owned(), Value::Str(name.to_owned()));
        record
    }

    fn empty_map(name: &str) -> ProjectMap {
        ProjectMap {
            header: MapHeader {
                rid: [0, 0],
                name: name.to_owned(),
                map_type: 0,
                timed_effect: 0,
                music_id: 0,
                music_control: 0,
                ambient_sound_id: 0,
                width: 10,
                height: 10,
                fill_tile: 0,
                map_available: true,
                can_scroll: true,
                relog_x: 0,
                relog_y: 0,
                reserved_header_byte: 0,
            },
            npcs: Vec::new(),
            legacy_door_keys: Vec::new(),
            items: Vec::new(),
            tile_spec_rows: Vec::new(),
            warp_rows: Vec::new(),
            graphic_layers: std::array::from_fn(|_| MapGraphicLayer { rows: Vec::new() }),
            signs: Vec::new(),
        }
    }

    fn test_project() -> Project {
        let mut project = Project::from_preset("0.3.x", "Format", "0.3.x").expect("preset");
        let npc = named_record(&project, "npcs", "Christmas Doll");
        project.insert_record("npcs", key("christmas_doll"), npc);
        let item = named_record(&project, "items", "Bow");
        project.insert_record("items", key("bow"), item);
        let shop = named_record(&project, "shops", "Smith");
        project.insert_record("shops", key("smith"), shop);
        project.insert_map(key("aeven"), empty_map("Aeven"));
        project.insert_quest(
            key("tutorial"),
            QuestSource {
                dialect: QuestDialect::Original,
                text: String::new(),
            },
        );
        project
    }

    #[test]
    fn used_by_formats_attached_record_with_one_based_list_position() {
        let project = test_project();
        let site = RefSite {
            source: Source::Attached {
                owner_table: "npcs".to_owned(),
                owner_key: key("christmas_doll"),
                table: "drops".to_owned(),
                index: 0,
            },
            path: FieldPath::new("drops[0].item_id"),
        };
        assert_eq!(
            format_source_site(&project, &site),
            "Christmas Doll \u{2014} Drops #1 Item"
        );
    }

    #[test]
    fn used_by_formats_scalar_and_nested_schema_labels() {
        let project = test_project();
        let scalar = RefSite {
            source: Source::Record {
                table: "items".to_owned(),
                key: key("bow"),
            },
            path: FieldPath::new("class_requirement"),
        };
        assert_eq!(
            format_source_site(&project, &scalar),
            "Bow \u{2014} Class requirement"
        );
        let nested = RefSite {
            source: Source::Record {
                table: "shops".to_owned(),
                key: key("smith"),
            },
            path: FieldPath::new("crafts[0].ingredients[2].item_id"),
        };
        assert_eq!(
            format_source_site(&project, &nested),
            "Smith \u{2014} Crafts #1 Ingredients #3 Ingredient"
        );
    }

    #[test]
    fn used_by_formats_map_sites_with_map_name() {
        let project = test_project();
        let spawn = RefSite {
            source: Source::Map {
                key: key("aeven"),
                site: MapSite::Spawn { index: 0 },
            },
            path: FieldPath::new("spawns[0].npc"),
        };
        assert_eq!(
            format_source_site(&project, &spawn),
            "Aeven \u{2014} NPC spawn #1"
        );
        let warp = RefSite {
            source: Source::Map {
                key: key("aeven"),
                site: MapSite::Warp { x: 12, y: 3 },
            },
            path: FieldPath::new("warps[12,3].to.map"),
        };
        assert_eq!(
            format_source_site(&project, &warp),
            "Aeven \u{2014} Warp at (12, 3)"
        );
        let chest = RefSite {
            source: Source::Map {
                key: key("aeven"),
                site: MapSite::Chest { index: 4 },
            },
            path: FieldPath::new("chests[4].item"),
        };
        assert_eq!(
            format_source_site(&project, &chest),
            "Aeven \u{2014} Chest item #5"
        );
    }

    #[test]
    fn used_by_falls_back_to_quest_key_and_humanised_path() {
        let project = test_project();
        let empty = RefSite {
            source: Source::Quest {
                key: key("tutorial"),
            },
            path: FieldPath::new(""),
        };
        assert_eq!(
            format_source_site(&project, &empty),
            "tutorial \u{2014} Quest reference"
        );
        let path = RefSite {
            source: Source::Quest {
                key: key("tutorial"),
            },
            path: FieldPath::new("reward.item"),
        };
        assert_eq!(
            format_source_site(&project, &path),
            "tutorial \u{2014} Reward Item"
        );
    }

    #[test]
    fn reveal_delta_scrolls_minimally_to_show_a_widget() {
        let viewport = Rect::new(10, 20, 300, 200);
        let visible = Rect::new(30, 40, 100, 20);
        assert_eq!(reveal_delta(viewport, visible, 8), None);
        let below = Rect::new(30, 230, 100, 20);
        assert_eq!(reveal_delta(viewport, below, 8), Some(Point::new(0, 38)));
        let above = Rect::new(30, 2, 100, 10);
        assert_eq!(reveal_delta(viewport, above, 8), Some(Point::new(0, -26)));
        let right = Rect::new(290, 40, 60, 20);
        assert_eq!(reveal_delta(viewport, right, 8), Some(Point::new(48, 0)));
        let left = Rect::new(0, 40, 20, 20);
        assert_eq!(reveal_delta(viewport, left, 8), Some(Point::new(-18, 0)));
    }

    #[test]
    fn grid_ref_cell_marks_missing_and_dangling_references() {
        let project = test_project();
        let missing = grid_ref_cell(
            &project,
            Some("items"),
            Some(&Value::Ref(RefValue::Key(key("ghost")))),
            None,
        );
        assert_eq!(missing.text, "missing: ghost");
        assert!(
            missing.error,
            "missing reference cells use the error colour"
        );
        let dangling = grid_ref_cell(
            &project,
            Some("items"),
            Some(&Value::Ref(RefValue::Dangling(42))),
            None,
        );
        assert_eq!(dangling.text, "dangling #42");
        assert!(
            dangling.error,
            "dangling reference cells use the error colour"
        );
    }
}
