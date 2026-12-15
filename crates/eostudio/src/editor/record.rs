//! The generated record form (M3 A4).
//!
//! A record schema drives a scrolling column of group boxes. Each field gets a
//! widget by value type: spin/text edit for ints, edit with max length for
//! strings, check box for bools, combo for enums, a read-only reference stub
//! with a "Go to" button for refs, and a grid with row buttons for list of
//! structs. Reserved fields are hidden. Attached tables (drops, talk) follow as
//! their own groups, and a "Used by" group lists reverse references.

use std::collections::BTreeMap;

use bevel::{
    Alignment, Anchors, Button, Canvas, CheckBox, Color, ComboBox, ComboStyle, Edit, Grid,
    GridColumn, GridEdit, GroupBox, Handle, Label, Point, ScrollBox, SpinEdit, Ui,
};
use eostudio_core::edit::{self, FieldPath, RecordRef, ReferenceInfo};
use eostudio_core::index::{RefIndex, RefSite, Source};
use eostudio_core::keys::Key;
use eostudio_core::project::Project;
use eostudio_core::record::{Record, RefValue, Value};
use eostudio_core::schema::{Field, FieldType, Role, Schema};

use crate::documents::DocKey;
use crate::msg::{EditorMsg, Msg};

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
        canvas: Handle<Canvas<Msg>>,
        button: Handle<Button<Msg>>,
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

/// The grid bound to one list field.
#[derive(Debug, Clone)]
pub struct GridBinding {
    pub grid: Handle<Grid<Msg>>,
    pub path: FieldPath,
    pub schema_table: String,
    pub item_fields: Vec<Field>,
    pub columns: Vec<GridColumnSpec>,
}

/// State for one open record document.
#[derive(Debug, Clone)]
pub struct RecordEditor {
    pub target: RecordRef,
    #[allow(dead_code)] // tests scroll to the top before taking a snapshot
    pub scroll: Handle<ScrollBox>,
    pub fields: BTreeMap<FieldPath, FieldBinding>,
    pub grids: BTreeMap<FieldPath, GridBinding>,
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
pub fn build_record_editor(
    ui: &mut Ui<Msg>,
    scroll: Handle<ScrollBox>,
    doc_key: &DocKey,
    target: &RecordRef,
    project: &Project,
    refs: &RefIndex,
) -> RecordEditor {
    let mut editor = RecordEditor {
        target: target.clone(),
        scroll,
        fields: BTreeMap::new(),
        grids: BTreeMap::new(),
    };
    let mut y = 8i32;

    if let Some(schema) = project.schema(&target.table) {
        let record = project
            .tables
            .get(&target.table)
            .and_then(|records| records.get(&target.key));
        if let Some(record) = record {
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
    add_used_by_group(ui, scroll, refs, target, y);

    refresh_record_editor(ui, &editor, project);
    editor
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
                let ref_path = path.clone();
                let canvas = ui.add(
                    group,
                    Canvas::new()
                        .focusable(true)
                        .bounds(INPUT_X, offset, INPUT_WIDTH - 72, 21)
                        .hint(help.clone()),
                );
                let button = ui.add(
                    group,
                    Button::new("Go to")
                        .bounds(INPUT_X + INPUT_WIDTH - 66, offset, 66, 21)
                        .hint(help.clone())
                        .on_click(Msg::Editor(EditorMsg::OpenRef {
                            doc: doc_key.clone(),
                            path: ref_path.clone(),
                        })),
                );
                if let Some(unit) = unit.clone() {
                    ui.add(
                        group,
                        Label::new(unit).bounds(INPUT_X + INPUT_WIDTH + 8, offset + 3, 90, 14),
                    );
                }
                editor
                    .fields
                    .insert(path, FieldBinding::Ref { canvas, button });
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
                    editor
                        .fields
                        .insert(path.clone(), FieldBinding::IntSpin { widget });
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
                    editor
                        .fields
                        .insert(path.clone(), FieldBinding::IntEdit { widget });
                }
                add_unit(ui, group, unit.as_deref(), offset);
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
                editor
                    .fields
                    .insert(path.clone(), FieldBinding::Str { widget });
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
                editor
                    .fields
                    .insert(path.clone(), FieldBinding::Bool { widget });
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
                editor.fields.insert(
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
    let (columns, item_fields) = match item {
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
    };

    let mut grid_builder = Grid::new()
        .header(true)
        .row_select(true)
        .row_resize(false)
        .indicator(false)
        .on_edit({
            let doc = doc_key.clone();
            let path = list_path.clone();
            move |row, col, text| {
                Msg::Editor(EditorMsg::Cell {
                    doc: doc.clone(),
                    path: path.clone(),
                    row,
                    col,
                    text,
                })
            }
        });
    for column in &columns {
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
            _ if column.reference => grid_column.read_only(),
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

    let rows = match value {
        Some(Value::List(values)) => values.len(),
        _ => 0,
    };
    let grid_height = (((rows as i32) + 1) * 24 + 2).clamp(54, 160);
    let row_height = grid_height.max(96) + 8;
    let grid = ui.add(
        group,
        grid_builder.bounds(INPUT_X, offset, GRID_WIDTH, grid_height),
    );

    let add = ui.add(
        group,
        Button::new("&Add")
            .bounds(BUTTON_X, offset, BUTTON_WIDTH, 21)
            .on_click(Msg::Editor(EditorMsg::AddRow {
                doc: doc_key.clone(),
                path: list_path.clone(),
            })),
    );
    let _ = add;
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

    editor.grids.insert(
        list_path.clone(),
        GridBinding {
            grid,
            path: list_path.clone(),
            schema_table: schema_table.to_owned(),
            item_fields,
            columns,
        },
    );
    offset + row_height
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

fn format_source_site(site: &RefSite) -> String {
    let path = &site.path;
    let location = match &site.source {
        Source::Record { table, key } => format!("{table}/{key}"),
        Source::Attached {
            owner_table,
            owner_key,
            table,
            index,
        } => format!("{owner_table}/{owner_key} {table}[{index}]"),
        Source::Map { key, .. } => format!("maps/{key}"),
        Source::Quest { key } => format!("quest {key}"),
    };
    if path.as_str().is_empty() {
        location
    } else {
        format!("{location} ({})", path.as_str())
    }
}

fn add_used_by_group(
    ui: &mut Ui<Msg>,
    scroll: Handle<ScrollBox>,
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
            ui.add(
                group,
                Button::new(format_source_site(site))
                    .bounds(FIELD_X, offset, GROUP_WIDTH - 20, 22)
                    .on_click(Msg::Editor(EditorMsg::OpenSource {
                        source: site.source.clone(),
                    })),
            );
            offset += 24;
        }
    }
    let height = offset + 6;
    ui[group].set_bounds(GROUP_X, group_y, GROUP_WIDTH, height);
    group_y + height + 8
}

/// Updates every bound widget from the current project model.
pub fn refresh_record_editor(ui: &mut Ui<Msg>, editor: &RecordEditor, project: &Project) {
    for (path, binding) in &editor.fields {
        refresh_binding(ui, &editor.target, project, path, binding);
    }
    for grid in editor.grids.values() {
        refresh_grid(ui, &editor.target, project, grid);
    }
}

/// Updates only one field widget.
pub fn refresh_field(ui: &mut Ui<Msg>, editor: &RecordEditor, project: &Project, path: &FieldPath) {
    if let Some(binding) = editor.fields.get(path) {
        refresh_binding(ui, &editor.target, project, path, binding);
    }
}

/// Updates only one list grid.
pub fn refresh_grid_field(
    ui: &mut Ui<Msg>,
    editor: &RecordEditor,
    project: &Project,
    path: &FieldPath,
) {
    if let Some(grid) = editor.grids.get(path) {
        refresh_grid(ui, &editor.target, project, grid);
    }
}

/// Focuses the form widget for `path`, for "Go to" navigation from the Problems panel.
///
/// A path inside a list grid (`drops[0].drops[2].rate`) focuses the grid and selects the
/// list row named in the path. Returns whether a widget was focused.
pub fn focus_field(ui: &mut Ui<Msg>, editor: &RecordEditor, path: &FieldPath) -> bool {
    if let Some(binding) = editor.fields.get(path) {
        match binding {
            FieldBinding::IntSpin { widget } => ui.focus(*widget),
            FieldBinding::IntEdit { widget } => ui.focus(*widget),
            FieldBinding::Str { widget } => ui.focus(*widget),
            FieldBinding::Bool { widget } => ui.focus(*widget),
            FieldBinding::Enum { widget, .. } => ui.focus(*widget),
            FieldBinding::Ref { canvas, button } => {
                if ui[*button].is_enabled() {
                    ui.focus(*button);
                } else {
                    ui.focus(*canvas);
                }
            }
        }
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

fn refresh_binding(
    ui: &mut Ui<Msg>,
    target: &RecordRef,
    project: &Project,
    path: &FieldPath,
    binding: &FieldBinding,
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
        FieldBinding::Ref { canvas, button } => {
            let info = edit::reference_info(project, target, path).ok().flatten();
            let (text, red, enabled) = match info.as_ref() {
                Some(info) => format_ref_stub(project, info),
                None => ("(none)".to_owned(), false, false),
            };
            let color = if red {
                Color::rgb(0xb02020)
            } else {
                Color::rgb(0x202020)
            };
            ui[*canvas].draw(|drawing| {
                drawing.text(Point::new(2, 3), text, color);
            });
            ui[*button].set_enabled(enabled);
        }
    }
}

fn refresh_grid(ui: &mut Ui<Msg>, target: &RecordRef, project: &Project, grid: &GridBinding) {
    let rows = match edit::value_at(project, target, &grid.path) {
        Ok(Value::List(rows)) => rows,
        _ => Vec::new(),
    };
    let schema = project.schema(&grid.schema_table);
    let cells: Vec<Vec<String>> = rows
        .iter()
        .map(|row| {
            grid.columns
                .iter()
                .map(|column| grid_cell_text(project, schema, grid, column, row))
                .collect()
        })
        .collect();
    ui[grid.grid].set_cells(cells);
}

fn grid_cell_text(
    project: &Project,
    schema: Option<&Schema>,
    grid: &GridBinding,
    column: &GridColumnSpec,
    row: &Value,
) -> String {
    if let Some(field) = &column.field {
        let Value::Struct(record) = row else {
            return String::new();
        };
        let value = record.get(&field.name);
        let target_table = if column.reference {
            schema.and_then(|schema| {
                edit::field_reference_table(field, &grid.item_fields, schema, record)
            })
        } else {
            None
        };
        format_grid_value(
            project,
            &column.ty,
            column.reference,
            target_table.as_deref(),
            value,
            schema,
        )
    } else {
        format_grid_value(project, &column.ty, false, None, Some(row), schema)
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

fn format_ref_stub(project: &Project, info: &ReferenceInfo) -> (String, bool, bool) {
    format_ref_value(project, info.table.as_deref(), &info.value)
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
