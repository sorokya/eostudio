//! Side-by-side comparison of two records of one table (or two maps).
//!
//! The compare rows are built with the same semantic diff the Git panel uses
//! (`eostudio_git::semantic_file_diff`) and then expanded through the schema:
//! every field is shown under its schema group and label, nested lists are
//! compared row by row, and differing rows are marked. Copying a value or a
//! whole group applies normal undoable project commands.

use std::collections::BTreeSet;

use bevel::{
    Align, Bevel, Button, Canvas, CheckBox, Column, Handle, Label, ListItem, ListView,
    ListViewStyle, Panel, Point, Ui,
};
use eostudio_core::edit::{self, Command, FieldPath, RecordRef};
use eostudio_core::keys::Key;
use eostudio_core::project::Project;
use eostudio_core::record::toml::record_to_toml;
use eostudio_core::record::{Record, Value};
use eostudio_core::schema::{Field, FieldRef, FieldType, Role, Schema};
use eostudio_git::{FileChange, semantic_file_diff};

use crate::app::App;
use crate::documents::DocKey;
use crate::editor::record::{format_grid_value, format_ref_value, format_value_with_unit};
use crate::msg::{CompareCopyAction, CompareMsg, CompareSide, Msg};
use crate::shell::status;

/// One comparable row shown in the compare list.
#[derive(Debug, Clone)]
pub struct CompareRow {
    pub id: String,
    pub group: String,
    pub label: String,
    pub depth: usize,
    pub left: String,
    pub right: String,
    pub left_value: Option<Value>,
    pub right_value: Option<Value>,
    pub differs: bool,
    pub copy: CompareCopy,
}

/// How a row's value is written to the other side.
#[derive(Debug, Clone)]
pub enum CompareCopy {
    /// A top-level schema field, written as a whole value (scalars and lists).
    RecordField { field: String },
    /// One row of a schema list field (`list_field` is a path such as `trades`
    /// or `crafts[0].ingredients`).
    RecordRow { list_field: String, index: usize },
    /// One attached-table record (drops, talk).
    AttachedRow {
        table: String,
        index: usize,
        fields: Vec<String>,
    },
    /// One map header property.
    MapHeader { path: String },
}

/// The widgets and model of one Compare document.
#[derive(Debug)]
pub struct CompareDoc {
    pub table: String,
    pub left_key: Key,
    pub right_key: Key,
    pub left_name: String,
    pub right_name: String,
    pub only_differences: bool,
    pub list: Handle<ListView<Msg>>,
    pub only_check: Handle<CheckBox<Msg>>,
    pub summary: Handle<Label>,
    pub copy_to_right: Handle<Button<Msg>>,
    pub copy_to_left: Handle<Button<Msg>>,
    pub group_to_right: Handle<Button<Msg>>,
    pub group_to_left: Handle<Button<Msg>>,
    pub rows: Vec<CompareRow>,
    /// Rows currently shown in the list (indices into `rows`).
    pub visible: Vec<usize>,
    /// Group headings and row counts currently shown.
    pub groups: Vec<(String, usize)>,
    pub selected_id: Option<String>,
    width: i32,
}

fn ordered_fields(schema: &Schema) -> Vec<&Field> {
    let mut fields: Vec<(usize, &Field)> = schema.fields.iter().enumerate().collect();
    fields.sort_by_key(|(index, field)| (field.hints.order.unwrap_or(i64::MAX), *index));
    fields.into_iter().map(|(_, field)| field).collect()
}

fn field_visible(field: &Field, attached_owner: bool) -> bool {
    !field.reserved && !field.role(&Role::Id) && !(attached_owner && field.role(&Role::Owner))
}

fn group_caption(field: &Field) -> String {
    field
        .hints
        .group
        .clone()
        .filter(|group| !group.trim().is_empty())
        .unwrap_or_else(|| "General".to_owned())
}

fn format_field_value(
    project: &Project,
    schema: &Schema,
    record: &Record,
    field: &Field,
    value: &Value,
) -> String {
    let presentation = field.presentation_for(record);
    if matches!(value, Value::Ref(_))
        || field.reference.is_some()
        || presentation.reference.is_some()
    {
        let target =
            edit::field_reference_table(field, &schema.fields, schema, record).or_else(|| {
                match presentation.reference.as_ref() {
                    Some(FieldRef::Table(table)) => Some(table.clone()),
                    _ => None,
                }
            });
        let quest_behavior =
            eostudio_core::quest::is_quest_behavior(field.roles_for(record), target.as_deref());
        return format_ref_value(project, target.as_deref(), value, quest_behavior).0;
    }
    if let Some(label) = crate::display::field_enum_label(schema, field, value) {
        return label;
    }
    if presentation.widget.as_deref() == Some("choice")
        && !presentation.labels.is_empty()
        && let Value::Int(number) = value
        && let Ok(index) = usize::try_from(*number)
        && let Some(label) = presentation.labels.get(index)
    {
        return format_value_with_unit(
            &crate::display::field_label(field),
            label.clone(),
            presentation.unit.as_deref(),
        );
    }
    if presentation.widget.as_deref() == Some("checkbox") {
        let checked = match value {
            Value::Int(number) => *number != 0,
            Value::Bool(flag) => *flag,
            _ => false,
        };
        return if checked { "Yes" } else { "No" }.to_owned();
    }
    if let Value::List(items) = value {
        return format!(
            "{} {}",
            items.len(),
            if items.len() == 1 { "entry" } else { "entries" }
        );
    }
    if let Value::Struct(inner) = value {
        return summarize_record(project, schema, &schema.fields, inner);
    }
    let text = format_grid_value(
        project,
        &field.ty,
        false,
        None,
        Some(value),
        Some(schema),
        false,
    );
    format_value_with_unit(
        &crate::display::field_label(field),
        text,
        presentation.unit.as_deref(),
    )
}

fn summarize_record(
    project: &Project,
    schema: &Schema,
    fields: &[Field],
    record: &Record,
) -> String {
    let mut parts = Vec::new();
    for field in fields {
        if !field_visible(field, false) {
            continue;
        }
        let Some(value) = record.get(&field.name) else {
            continue;
        };
        let text = match value {
            Value::Struct(inner) => {
                summarize_record(project, schema, &inner_fields(&field.ty), inner)
            }
            other => format_field_value(project, schema, record, field, other),
        };
        parts.push(format!("{}: {}", crate::display::field_label(field), text));
    }
    parts.join(", ")
}

fn inner_fields(ty: &FieldType) -> Vec<Field> {
    match ty {
        FieldType::Struct(fields) => fields.clone(),
        FieldType::List { item, .. } => inner_fields(item),
        _ => Vec::new(),
    }
}

fn element_type<'a>(ty: &'a FieldType) -> Option<&'a FieldType> {
    match ty {
        FieldType::List { item, .. } => Some(item),
        _ => None,
    }
}

fn struct_fields(ty: &FieldType) -> Option<&[Field]> {
    match ty {
        FieldType::Struct(fields) => Some(fields),
        _ => None,
    }
}

enum RowSink {
    Groups(Vec<(String, Vec<CompareRow>)>),
}

impl RowSink {
    fn new() -> Self {
        Self::Groups(Vec::new())
    }

    fn push(&mut self, group: &str, row: CompareRow) {
        let Self::Groups(groups) = self;
        if let Some((_, rows)) = groups.iter_mut().find(|(name, _)| name == group) {
            rows.push(row);
        } else {
            groups.push((group.to_owned(), vec![row]));
        }
    }

    fn finish(self) -> (Vec<CompareRow>, Vec<String>) {
        let Self::Groups(groups) = self;
        let mut rows = Vec::new();
        let mut names = Vec::new();
        for (name, mut group_rows) in groups {
            names.push(name);
            rows.append(&mut group_rows);
        }
        (rows, names)
    }
}

#[allow(clippy::too_many_arguments)]
fn add_nested_rows(
    project: &Project,
    schema: &Schema,
    ty: &FieldType,
    prefix: &str,
    group: &str,
    depth: usize,
    left_list: Option<&Vec<Value>>,
    right_list: Option<&Vec<Value>>,
    sink: &mut RowSink,
) {
    let Some(element) = element_type(ty) else {
        return;
    };
    let left_len = left_list.map_or(0, Vec::len);
    let right_len = right_list.map_or(0, Vec::len);
    let count = left_len.max(right_len);
    for index in 0..count {
        let left = left_list.and_then(|items| items.get(index));
        let right = right_list.and_then(|items| items.get(index));
        let path = format!("{prefix}[{index}]");
        let label = crate::display::field_path_label_indexed(Some(schema), &path);
        let left_display = left
            .map(|value| element_display(project, schema, element, value))
            .unwrap_or_default();
        let right_display = right
            .map(|value| element_display(project, schema, element, value))
            .unwrap_or_default();
        sink.push(
            group,
            CompareRow {
                id: format!("field:{path}"),
                group: group.to_owned(),
                label,
                depth,
                left: left_display,
                right: right_display,
                left_value: left.cloned(),
                right_value: right.cloned(),
                differs: left != right,
                copy: CompareCopy::RecordRow {
                    list_field: prefix.to_owned(),
                    index,
                },
            },
        );
        if let Some(subfields) = struct_fields(element) {
            let left_record = match left {
                Some(Value::Struct(record)) => Some(record),
                _ => None,
            };
            let right_record = match right {
                Some(Value::Struct(record)) => Some(record),
                _ => None,
            };
            for subfield in subfields {
                if !field_visible(subfield, false) {
                    continue;
                }
                let FieldType::List { .. } = &subfield.ty else {
                    continue;
                };
                let left_sub = left_record
                    .and_then(|record| record.get(&subfield.name))
                    .and_then(|value| match value {
                        Value::List(items) => Some(items),
                        _ => None,
                    });
                let right_sub = right_record
                    .and_then(|record| record.get(&subfield.name))
                    .and_then(|value| match value {
                        Value::List(items) => Some(items),
                        _ => None,
                    });
                if left_sub.is_none() && right_sub.is_none() {
                    continue;
                }
                add_nested_rows(
                    project,
                    schema,
                    &subfield.ty,
                    &format!("{path}.{}", subfield.name),
                    group,
                    depth + 1,
                    left_sub,
                    right_sub,
                    sink,
                );
            }
        }
    }
}

fn element_display(
    project: &Project,
    schema: &Schema,
    element: &FieldType,
    value: &Value,
) -> String {
    match (element, value) {
        (FieldType::Struct(fields), Value::Struct(record)) => {
            summarize_record(project, schema, fields, record)
        }
        (FieldType::Struct(fields), _) => {
            let _ = fields;
            String::new()
        }
        (FieldType::List { .. }, Value::List(items)) => format!(
            "{} {}",
            items.len(),
            if items.len() == 1 { "entry" } else { "entries" }
        ),
        (FieldType::List { item, .. }, _) => element_display(project, schema, item, value),
        _ => format_grid_value(
            project,
            element,
            false,
            None,
            Some(value),
            Some(schema),
            false,
        ),
    }
}

struct CompareData {
    rows: Vec<CompareRow>,
    left_name: String,
    right_name: String,
}

fn build_record_rows(
    project: &Project,
    table: &str,
    left_key: &Key,
    right_key: &Key,
) -> Result<CompareData, String> {
    let schema = project
        .schema(table)
        .ok_or_else(|| format!("Unknown table {table}"))?;
    let left_record = project
        .tables
        .get(table)
        .and_then(|records| records.get(left_key))
        .cloned()
        .ok_or_else(|| "The left record no longer exists".to_owned())?;
    let right_record = project
        .tables
        .get(table)
        .and_then(|records| records.get(right_key))
        .cloned()
        .ok_or_else(|| "The right record no longer exists".to_owned())?;
    let left_name = crate::display::record_name(project, table, left_key);
    let right_name = crate::display::record_name(project, table, right_key);

    let attached_schemas: Vec<&Schema> = project.attached_schemas(table);
    let attached_lists = |key: &Key| -> Vec<(&Schema, Vec<Record>)> {
        attached_schemas
            .iter()
            .map(|schema| {
                let records = project
                    .attached
                    .get(&schema.table)
                    .and_then(|owners| owners.get(key))
                    .cloned()
                    .unwrap_or_default();
                (*schema, records)
            })
            .collect()
    };
    let left_attached = attached_lists(left_key);
    let right_attached = attached_lists(right_key);
    let left_pairs: Vec<(&Schema, &[Record])> = left_attached
        .iter()
        .map(|(schema, records)| (*schema, records.as_slice()))
        .collect();
    let right_pairs: Vec<(&Schema, &[Record])> = right_attached
        .iter()
        .map(|(schema, records)| (*schema, records.as_slice()))
        .collect();
    let left_toml = record_to_toml(schema, &left_record, &left_pairs);
    let right_toml = record_to_toml(schema, &right_record, &right_pairs);
    let path = format!("{table}/{}.toml", left_key.as_str());
    let semantic = semantic_file_diff(
        project,
        &path,
        Some(left_toml.as_bytes()),
        Some(right_toml.as_bytes()),
    )
    .map_err(|error| format!("Could not compare records: {error}"))?;
    let semantic_fields: BTreeSet<String> = match semantic.map(|file| file.change) {
        Some(FileChange::Record(diff)) => {
            diff.fields.into_iter().map(|field| field.field).collect()
        }
        _ => BTreeSet::new(),
    };

    let mut sink = RowSink::new();
    for field in ordered_fields(schema) {
        if !field_visible(field, false) {
            continue;
        }
        let group = group_caption(field);
        let left_value = left_record.get(&field.name).cloned();
        let right_value = right_record.get(&field.name).cloned();
        let left_text = left_value
            .as_ref()
            .map(|value| format_field_value(project, schema, &left_record, field, value))
            .unwrap_or_default();
        let right_text = right_value
            .as_ref()
            .map(|value| format_field_value(project, schema, &right_record, field, value))
            .unwrap_or_default();
        let differs = semantic_fields.contains(&field.name) || left_value != right_value;
        let group_name = group.clone();
        sink.push(
            &group,
            CompareRow {
                id: format!("field:{}", field.name),
                group: group_name,
                label: crate::display::field_label(field),
                depth: 0,
                left: left_text,
                right: right_text,
                left_value: left_value.clone(),
                right_value: right_value.clone(),
                differs,
                copy: CompareCopy::RecordField {
                    field: field.name.clone(),
                },
            },
        );
        if let FieldType::List { .. } = &field.ty {
            let left_items = match &left_value {
                Some(Value::List(items)) => Some(items),
                _ => None,
            };
            let right_items = match &right_value {
                Some(Value::List(items)) => Some(items),
                _ => None,
            };
            if left_items.is_some() || right_items.is_some() {
                add_nested_rows(
                    project,
                    schema,
                    &field.ty,
                    &field.name,
                    &group,
                    1,
                    left_items,
                    right_items,
                    &mut sink,
                );
            }
        }
    }

    for (attached_index, attached_schema) in attached_schemas.iter().enumerate() {
        let group = crate::display::table_title(&attached_schema.table);
        let left_records = &left_attached[attached_index].1;
        let right_records = &right_attached[attached_index].1;
        let count = left_records.len().max(right_records.len());
        for index in 0..count {
            let left_record = left_records.get(index);
            let right_record = right_records.get(index);
            let left_text = left_record
                .map(|record| {
                    summarize_record(project, attached_schema, &attached_schema.fields, record)
                })
                .unwrap_or_default();
            let right_text = right_record
                .map(|record| {
                    summarize_record(project, attached_schema, &attached_schema.fields, record)
                })
                .unwrap_or_default();
            let fields: Vec<String> = attached_schema
                .fields
                .iter()
                .filter(|field| field_visible(field, true))
                .map(|field| field.name.clone())
                .collect();
            sink.push(
                &group,
                CompareRow {
                    id: format!("attached:{}[{index}]", attached_schema.table),
                    group: group.clone(),
                    label: format!(
                        "{} {}",
                        crate::display::table_singular_title(&attached_schema.table),
                        index + 1
                    ),
                    depth: 0,
                    left: left_text,
                    right: right_text,
                    left_value: left_record.cloned().map(Value::Struct),
                    right_value: right_record.cloned().map(Value::Struct),
                    differs: left_record != right_record,
                    copy: CompareCopy::AttachedRow {
                        table: attached_schema.table.clone(),
                        index,
                        fields,
                    },
                },
            );
        }
    }
    let (rows, _) = sink.finish();
    Ok(CompareData {
        rows,
        left_name,
        right_name,
    })
}

fn build_map_rows(
    project: &Project,
    left_key: &Key,
    right_key: &Key,
) -> Result<CompareData, String> {
    let schema = project
        .map_schema()
        .ok_or_else(|| "The project has no map schema".to_owned())?;
    let left_map = project
        .map_documents
        .get(left_key)
        .cloned()
        .ok_or_else(|| "The left map no longer exists".to_owned())?;
    let right_map = project
        .map_documents
        .get(right_key)
        .cloned()
        .ok_or_else(|| "The right map no longer exists".to_owned())?;
    let left_name = crate::display::map_name(project, left_key);
    let right_name = crate::display::map_name(project, right_key);
    let left_toml = left_map.to_toml(schema);
    let right_toml = right_map.to_toml(schema);
    let path = format!("maps/{}.toml", left_key.as_str());
    let semantic = semantic_file_diff(
        project,
        &path,
        Some(left_toml.as_bytes()),
        Some(right_toml.as_bytes()),
    )
    .map_err(|error| format!("Could not compare maps: {error}"))?;
    let semantic_fields: BTreeSet<String> = match semantic.map(|file| file.change) {
        Some(FileChange::Map(diff)) => diff.header.into_iter().map(|field| field.field).collect(),
        _ => BTreeSet::new(),
    };
    let mut sink = RowSink::new();
    for field in ordered_fields(schema) {
        if !field_visible(field, false) {
            continue;
        }
        let group = group_caption(field);
        let left_value = left_map.header.get(&field.name).cloned();
        let right_value = right_map.header.get(&field.name).cloned();
        let left_text = left_value
            .as_ref()
            .map(|value| format_field_value(project, schema, &left_map.header, field, value))
            .unwrap_or_default();
        let right_text = right_value
            .as_ref()
            .map(|value| format_field_value(project, schema, &right_map.header, field, value))
            .unwrap_or_default();
        let differs = semantic_fields.contains(&field.name) || left_value != right_value;
        let group_name = group.clone();
        sink.push(
            &group,
            CompareRow {
                id: format!("map:{}", field.name),
                group: group_name,
                label: crate::display::field_label(field),
                depth: 0,
                left: left_text,
                right: right_text,
                left_value,
                right_value,
                differs,
                copy: CompareCopy::MapHeader {
                    path: field.name.clone(),
                },
            },
        );
    }
    let (rows, _) = sink.finish();
    Ok(CompareData {
        rows,
        left_name,
        right_name,
    })
}

fn build_data(
    project: &Project,
    table: &str,
    left: &Key,
    right: &Key,
) -> Result<CompareData, String> {
    if table == "maps" {
        build_map_rows(project, left, right)
    } else {
        build_record_rows(project, table, left, right)
    }
}

impl CompareDoc {
    pub(crate) fn rebuild(&mut self, ui: &mut Ui<Msg>, project: &Project) -> Result<(), String> {
        let data = build_data(project, &self.table, &self.left_key, &self.right_key)?;
        self.left_name = data.left_name;
        self.right_name = data.right_name;
        self.rows = data.rows;
        self.refresh_list(ui);
        self.apply_width(ui, self.width);
        Ok(())
    }

    pub fn selected_row(&self, ui: &Ui<Msg>) -> Option<&CompareRow> {
        let row = ui[self.list].selection()?;
        let index = *self.visible.get(row)?;
        self.rows.get(index)
    }

    fn difference_count(&self) -> usize {
        self.rows
            .iter()
            .filter(|row| row.depth == 0 && row.differs)
            .count()
    }

    fn refresh_list(&mut self, ui: &mut Ui<Msg>) {
        self.visible = self
            .rows
            .iter()
            .enumerate()
            .filter(|(_, row)| !self.only_differences || row.differs)
            .map(|(index, _)| index)
            .collect();
        let items: Vec<ListItem> = self
            .visible
            .iter()
            .map(|&index| {
                let row = &self.rows[index];
                let indent = "    ".repeat(row.depth);
                ListItem::new(if row.differs { "Changed" } else { "" })
                    .subitem(format!("{indent}{}", row.label))
                    .subitem(row.left.clone())
                    .subitem(row.right.clone())
                    .bold(row.differs)
            })
            .collect();
        ui[self.list].set_items(items);
        let mut groups: Vec<(String, usize)> = Vec::new();
        for &index in &self.visible {
            let group = &self.rows[index].group;
            if let Some((last, count)) = groups.last_mut()
                && last == group
            {
                *count += 1;
            } else {
                groups.push((group.clone(), 1));
            }
        }
        let group_list: Vec<bevel::ListGroup> = groups
            .iter()
            .map(|(name, count)| bevel::ListGroup::new(name.clone()).items(*count))
            .collect();
        ui[self.list].set_groups(group_list);
        self.groups = groups;
        self.summary_text(ui);
        let selected_row = self
            .selected_id
            .as_ref()
            .and_then(|id| {
                self.visible
                    .iter()
                    .position(|&index| &self.rows[index].id == id)
            })
            .or_else(|| (!self.visible.is_empty()).then_some(0));
        ui[self.list].select(selected_row);
        if let Some(row) = selected_row {
            self.selected_id = self
                .visible
                .get(row)
                .map(|&index| self.rows[index].id.clone());
        } else {
            self.selected_id = None;
        }
        self.refresh_controls(ui);
    }

    fn summary_text(&self, ui: &mut Ui<Msg>) {
        let differences = self.difference_count();
        let text = if differences == 0 {
            "No differences".to_owned()
        } else if differences == 1 {
            "1 difference".to_owned()
        } else {
            format!("{differences} differences")
        };
        ui[self.summary].set_caption(text);
    }

    fn refresh_controls(&self, ui: &mut Ui<Msg>) {
        let selected = ui[self.list].selection();
        let row = selected
            .and_then(|index| self.visible.get(index))
            .and_then(|&index| self.rows.get(index));
        let (mut value_right, mut value_left, mut group_right, mut group_left) =
            (false, false, false, false);
        if let Some(row) = row {
            value_right = row.differs && row.left_value.is_some();
            value_left = row.differs && row.right_value.is_some();
            let group = &row.group;
            group_right = self.rows.iter().any(|candidate| {
                candidate.group == *group
                    && candidate.depth == 0
                    && candidate.differs
                    && candidate.left_value.is_some()
            });
            group_left = self.rows.iter().any(|candidate| {
                candidate.group == *group
                    && candidate.depth == 0
                    && candidate.differs
                    && candidate.right_value.is_some()
            });
        }
        ui[self.copy_to_right].set_enabled(value_right);
        ui[self.copy_to_left].set_enabled(value_left);
        ui[self.group_to_right].set_enabled(group_right);
        ui[self.group_to_left].set_enabled(group_left);
    }

    pub fn apply_width(&mut self, ui: &mut Ui<Msg>, width: i32) {
        self.width = width.max(320);
        let rows = self.visible.len() + self.groups.len();
        let usable = crate::list_style::report_usable_width(ui, self.list, self.width, rows);
        let diff_w = 72.min(usable / 5).max(48);
        let field_w = ((usable * 26) / 100).clamp(120, 300);
        let value_w = ((usable - diff_w - field_w) / 2).max(90);
        ui[self.list].set_column_width(0, diff_w);
        ui[self.list].set_column_width(1, field_w);
        ui[self.list].set_column_width(2, value_w);
        ui[self.list].set_column_width(3, value_w);
    }

    fn row_for_display(&self, display_row: usize) -> Option<&CompareRow> {
        let index = *self.visible.get(display_row)?;
        self.rows.get(index)
    }

    fn row_id_for_display(&self, display_row: usize) -> Option<String> {
        self.row_for_display(display_row).map(|row| row.id.clone())
    }
}

/// Opens a Compare document (or activates the existing one).
pub(crate) fn open_compare_document(app: &mut App, ui: &mut Ui<Msg>, key: &DocKey) {
    let DocKey::Compare { table, left, right } = key else {
        return;
    };
    if app.documents.iter().any(|document| &document.key == key) {
        if let Some(index) = app
            .documents
            .iter()
            .position(|document| &document.key == key)
        {
            let panel = app.documents[index].panel;
            ui.activate_panel(panel);
            app.focus_document(ui, key);
        }
        return;
    }
    let Some(open) = app.open.as_ref() else {
        return;
    };
    let project = open.project.clone();
    let data = match build_data(&project, table, left, right) {
        Ok(data) => data,
        Err(error) => {
            status::set_message(ui, app.status, error);
            return;
        }
    };
    let title = crate::documents::document_title(Some(project.as_ref()), key);
    let id = key.panel_id();
    let root = Panel::new().bevel_outer(Bevel::None);
    let (panel, root) =
        ui.dock_document(app.dock, bevel::DockPanel::new(title.as_str()).id(id), root);
    let toolbar = ui.add(
        root,
        Panel::new()
            .bevel_outer(Bevel::None)
            .align(Align::Top)
            .bounds(0, 0, 900, 32),
    );
    let only_check = ui.add(
        toolbar,
        CheckBox::new("Only &differences")
            .checked(true)
            .hint("Hide rows whose values match")
            .bounds(8, 5, 138, 18)
            .on_change(|checked| Msg::Compare(CompareMsg::OnlyDifferences(checked))),
    );
    let summary = ui.add(
        toolbar,
        Label::new("No differences")
            .show_accel_char(false)
            .bounds(152, 8, 130, 16),
    );
    let copy_to_right = ui.add(
        toolbar,
        Button::new("Copy Right")
            .enabled(false)
            .hint("Copy the selected value from left to right")
            .accessible_name("Copy selected value from left to right")
            .bounds(288, 5, 86, 22)
            .on_click(Msg::Compare(CompareMsg::Copy {
                from: CompareSide::Left,
                group: false,
            })),
    );
    let copy_to_left = ui.add(
        toolbar,
        Button::new("Copy Left")
            .enabled(false)
            .hint("Copy the selected value from right to left")
            .accessible_name("Copy selected value from right to left")
            .bounds(378, 5, 86, 22)
            .on_click(Msg::Compare(CompareMsg::Copy {
                from: CompareSide::Right,
                group: false,
            })),
    );
    let group_to_right = ui.add(
        toolbar,
        Button::new("Group Right")
            .enabled(false)
            .hint("Copy the selected row's whole group left to right")
            .accessible_name("Copy the selected group from left to right")
            .bounds(468, 5, 96, 22)
            .on_click(Msg::Compare(CompareMsg::Copy {
                from: CompareSide::Left,
                group: true,
            })),
    );
    let group_to_left = ui.add(
        toolbar,
        Button::new("Group Left")
            .enabled(false)
            .hint("Copy the selected row's whole group right to left")
            .accessible_name("Copy the selected group from right to left")
            .bounds(568, 5, 96, 22)
            .on_click(Msg::Compare(CompareMsg::Copy {
                from: CompareSide::Right,
                group: true,
            })),
    );
    ui.add(
        root,
        Canvas::new()
            .align(Align::Client)
            .on_resize(|size| Msg::Compare(CompareMsg::Resize(size.width))),
    );
    let list = ui.add(
        root,
        ListView::new()
            .accessible_name("Compared fields")
            .style(ListViewStyle::Report)
            .row_height(crate::list_style::TEXT_ROW_HEIGHT)
            .row_select(true)
            .hide_selection(false)
            .show_header(true)
            .align(Align::Client)
            .small_images(bevel::ImageList::new(1, 1))
            .column(Column::new("Difference").width(72))
            .column(Column::new("Field").width(170))
            .column(Column::new(data.left_name.as_str()).width(220))
            .column(Column::new(data.right_name.as_str()).width(220))
            .on_change(|row| Msg::Compare(CompareMsg::Select(row)))
            .on_context_menu(|row, point| Msg::Compare(CompareMsg::ContextMenu { row, point })),
    );
    let doc = CompareDoc {
        table: table.clone(),
        left_key: left.clone(),
        right_key: right.clone(),
        left_name: data.left_name.clone(),
        right_name: data.right_name.clone(),
        only_differences: true,
        list,
        only_check,
        summary,
        copy_to_right,
        copy_to_left,
        group_to_right,
        group_to_left,
        rows: data.rows,
        visible: Vec::new(),
        groups: Vec::new(),
        selected_id: None,
        width: 900,
    };
    let mut document = crate::documents::Document::new(key.clone(), panel, None, None, None);
    document.compare = Some(doc);
    app.documents.push(document);
    let index = app.documents.len() - 1;
    ui.activate_panel(panel);
    let project = app.open.as_ref().map(|open| open.project.clone());
    if let Some(compare) = app.documents[index].compare.as_mut() {
        compare.refresh_list(ui);
        compare.apply_width(ui, 900);
        let _ = project;
    }
    app.focus_document(ui, key);
    app.refresh_window_menu(ui);
    app.refresh_commands(ui);
    app.sync_caption(ui);
    status::set_message(
        ui,
        app.status,
        format!("Comparing {} and {}", data.left_name, data.right_name),
    );
}

/// Refreshes one open compare document after a project edit or undo.
pub(crate) fn refresh_compare_document(app: &mut App, ui: &mut Ui<Msg>, key: &DocKey) {
    let Some(open) = app.open.as_ref() else {
        return;
    };
    let project = open.project.clone();
    let Some(compare) = app
        .documents
        .iter_mut()
        .find(|document| &document.key == key)
        .and_then(|document| document.compare.as_mut())
    else {
        return;
    };
    if let Err(error) = compare.rebuild(ui, &project) {
        status::set_message(ui, app.status, error);
    }
}

fn side_key<'a>(doc: &'a CompareDoc, side: CompareSide) -> &'a Key {
    match side {
        CompareSide::Left => &doc.left_key,
        CompareSide::Right => &doc.right_key,
    }
}

fn copy_row_command(
    project: &Project,
    doc: &CompareDoc,
    row: &CompareRow,
    from: CompareSide,
    skip_if_same: bool,
) -> Result<Option<Command>, String> {
    let to = match from {
        CompareSide::Left => CompareSide::Right,
        CompareSide::Right => CompareSide::Left,
    };
    if skip_if_same && !row.differs {
        return Ok(None);
    }
    let source_key = side_key(doc, from);
    let target_key = side_key(doc, to);
    match &row.copy {
        CompareCopy::RecordField { field } => {
            let source = project
                .tables
                .get(&doc.table)
                .and_then(|records| records.get(source_key))
                .and_then(|record| record.get(field))
                .cloned()
                .ok_or_else(|| "The source field has no value to copy".to_owned())?;
            let target = project
                .tables
                .get(&doc.table)
                .and_then(|records| records.get(target_key))
                .and_then(|record| record.get(field))
                .cloned()
                .ok_or_else(|| "The target field does not exist".to_owned())?;
            if source == target {
                return Ok(None);
            }
            Ok(Some(Command::SetValue {
                target: RecordRef::new(doc.table.clone(), target_key.clone()),
                path: FieldPath::new(field.clone()),
                old: target,
                new: source,
            }))
        }
        CompareCopy::RecordRow { list_field, index } => {
            let target = RecordRef::new(doc.table.clone(), target_key.clone());
            let source_value = edit::value_at(
                project,
                &RecordRef::new(doc.table.clone(), source_key.clone()),
                &FieldPath::new(list_field.clone()),
            )
            .ok()
            .and_then(|value| match value {
                Value::List(items) => items.get(*index).cloned(),
                _ => None,
            })
            .ok_or_else(|| "The source row no longer exists".to_owned())?;
            let items = edit::value_at(project, &target, &FieldPath::new(list_field.clone()))
                .ok()
                .and_then(|value| match value {
                    Value::List(items) => Some(items),
                    _ => None,
                })
                .ok_or_else(|| "The target list no longer exists".to_owned())?;
            if *index < items.len() {
                let old = items[*index].clone();
                if old == source_value {
                    return Ok(None);
                }
                Ok(Some(Command::SetValue {
                    target,
                    path: FieldPath::new(format!("{list_field}[{index}]")),
                    old,
                    new: source_value,
                }))
            } else if *index == items.len() {
                Ok(Some(Command::InsertListItem {
                    target,
                    path: FieldPath::new(list_field.clone()),
                    index: *index,
                    value: source_value,
                }))
            } else {
                Err("The target list is shorter than this row".to_owned())
            }
        }
        CompareCopy::AttachedRow {
            table,
            index,
            fields,
        } => {
            let source_records = project
                .attached
                .get(table)
                .and_then(|owners| owners.get(source_key))
                .cloned()
                .unwrap_or_default();
            let target_records = project
                .attached
                .get(table)
                .and_then(|owners| owners.get(target_key))
                .cloned()
                .unwrap_or_default();
            let source = source_records
                .get(*index)
                .ok_or_else(|| "The source entry no longer exists".to_owned())?;
            let target = target_records
                .get(*index)
                .ok_or_else(|| "The target has no matching entry".to_owned())?;
            let mut commands = Vec::new();
            for field in fields {
                let Some(source_value) = source.get(field) else {
                    continue;
                };
                let Some(old) = target.get(field) else {
                    continue;
                };
                if source_value == old {
                    continue;
                }
                commands.push(Command::SetValue {
                    target: RecordRef::new(doc.table.clone(), target_key.clone()),
                    path: FieldPath::new(format!("{table}[{index}].{field}")),
                    old: old.clone(),
                    new: source_value.clone(),
                });
            }
            match commands.len() {
                0 => Ok(None),
                1 => Ok(commands.pop()),
                _ => Ok(Some(Command::Composite(commands))),
            }
        }
        CompareCopy::MapHeader { path } => {
            let source = project
                .map_documents
                .get(source_key)
                .and_then(|map| map.header.get(path))
                .cloned()
                .ok_or_else(|| "The source property has no value to copy".to_owned())?;
            let old = project
                .map_documents
                .get(target_key)
                .and_then(|map| map.header.get(path))
                .cloned()
                .ok_or_else(|| "The target property does not exist".to_owned())?;
            if source == old {
                return Ok(None);
            }
            Ok(Some(Command::SetMapHeader {
                map: target_key.clone(),
                path: FieldPath::new(path.clone()),
                old,
                new: source,
            }))
        }
    }
}

fn copy_group_command(
    project: &Project,
    doc: &CompareDoc,
    group: &str,
    from: CompareSide,
) -> Result<Option<Command>, String> {
    let mut commands = Vec::new();
    for row in &doc.rows {
        if row.group != group || row.depth != 0 {
            continue;
        }
        if let Some(command) = copy_row_command(project, doc, row, from, false)? {
            commands.push(command);
        }
    }
    match commands.len() {
        0 => Ok(None),
        1 => Ok(commands.pop()),
        _ => Ok(Some(Command::Composite(commands))),
    }
}

fn parse_compare_node(node_key: &str) -> Option<(String, Key)> {
    if let Some(rest) = node_key.strip_prefix("record:") {
        let (table, key) = rest.split_once(':')?;
        return Some((table.to_owned(), Key::new(key).ok()?));
    }
    if let Some(key) = node_key.strip_prefix("map:") {
        return Some(("maps".to_owned(), Key::new(key).ok()?));
    }
    None
}

impl App {
    /// Opens a comparison for two records (or maps) that exist in the project.
    pub(crate) fn open_compare_pair(
        &mut self,
        ui: &mut Ui<Msg>,
        table: &str,
        left: Key,
        right: Key,
    ) {
        let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
            return;
        };
        if left == right {
            status::set_message(ui, self.status, "Choose two different records to compare");
            return;
        }
        let key = DocKey::Compare {
            table: table.to_owned(),
            left,
            right,
        };
        let exists = crate::documents::document_key_available(&project, &key);
        if !exists {
            status::set_message(ui, self.status, "Those records no longer exist");
            return;
        }
        open_compare_document(self, ui, &key);
    }

    fn open_compare_picker_for(&mut self, ui: &mut Ui<Msg>, table: &str, left: Key) {
        if self.compare_pick.is_some() {
            return;
        }
        let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
            return;
        };
        match crate::dialogs::compare_pick::show(ui, self.form, &project, table, &left) {
            Ok(picker) => {
                self.compare_pick = Some(picker);
            }
            Err(message) => status::set_message(ui, self.status, message),
        }
    }

    pub(crate) fn open_compare_picker_for_node(&mut self, ui: &mut Ui<Msg>, node_key: &str) {
        let target = parse_compare_node(node_key);
        let Some((table, key)) = target else {
            return;
        };
        if let Some(selected) = self.selected_tree_compare_records(ui, &table)
            && selected.len() == 2
            && selected.iter().any(|candidate| candidate == &key)
        {
            let other = selected
                .iter()
                .find(|candidate| *candidate != &key)
                .cloned()
                .unwrap_or_else(|| key.clone());
            self.open_compare_pair(ui, &table, key, other);
            return;
        }
        self.open_compare_picker_for(ui, &table, key);
    }

    fn selected_tree_compare_records(&self, ui: &Ui<Msg>, table: &str) -> Option<Vec<Key>> {
        let records = self.selected_tree_records(ui);
        let same: Vec<Key> = records
            .into_iter()
            .filter(|record| record.table == table)
            .map(|record| record.key)
            .collect();
        (!same.is_empty()).then_some(same)
    }

    pub(crate) fn open_compare_picker_for_active(&mut self, ui: &mut Ui<Msg>) {
        let Some(active) = self.active_document_key(ui) else {
            status::set_message(ui, self.status, "Open a record or map to compare");
            return;
        };
        match active {
            DocKey::Record { table, key } => self.open_compare_picker_for(ui, &table, key),
            DocKey::Map(key) => self.open_compare_picker_for(ui, "maps", key),
            _ => status::set_message(ui, self.status, "Open a record or map to compare"),
        }
    }

    pub(crate) fn handle_compare_message(&mut self, ui: &mut Ui<Msg>, message: CompareMsg) {
        match message {
            CompareMsg::OnlyDifferences(checked) => {
                if let Some(compare) = self.active_compare_mut(ui) {
                    compare.only_differences = checked;
                    compare.refresh_list(ui);
                    compare.apply_width(ui, compare.width);
                }
            }
            CompareMsg::Select(row) => {
                if let Some(compare) = self.active_compare_mut(ui) {
                    compare.selected_id = row.and_then(|row| compare.row_id_for_display(row));
                    compare.refresh_controls(ui);
                }
            }
            CompareMsg::Resize(width) => {
                if let Some(compare) = self.active_compare_mut(ui) {
                    compare.apply_width(ui, width);
                }
            }
            CompareMsg::Copy { from, group } => {
                let Some(active) = self.active_document_key(ui) else {
                    return;
                };
                let (table, doc_snapshot, row_snapshot, group_name) = {
                    let Some(compare) = self
                        .documents
                        .iter()
                        .find(|document| document.key == active)
                        .and_then(|document| document.compare.as_ref())
                    else {
                        return;
                    };
                    let Some(row) = compare.selected_row(ui).cloned() else {
                        status::set_message(ui, self.status, "Select a row to copy");
                        return;
                    };
                    let group_name = row.group.clone();
                    let copy_doc = CompareDoc {
                        table: compare.table.clone(),
                        left_key: compare.left_key.clone(),
                        right_key: compare.right_key.clone(),
                        left_name: compare.left_name.clone(),
                        right_name: compare.right_name.clone(),
                        only_differences: compare.only_differences,
                        list: compare.list,
                        only_check: compare.only_check,
                        summary: compare.summary,
                        copy_to_right: compare.copy_to_right,
                        copy_to_left: compare.copy_to_left,
                        group_to_right: compare.group_to_right,
                        group_to_left: compare.group_to_left,
                        rows: compare.rows.clone(),
                        visible: compare.visible.clone(),
                        groups: compare.groups.clone(),
                        selected_id: compare.selected_id.clone(),
                        width: compare.width,
                    };
                    (compare.table.clone(), copy_doc, row, group_name)
                };
                let _ = table;
                let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
                    return;
                };
                let command = if group {
                    copy_group_command(&project, &doc_snapshot, &group_name, from)
                } else {
                    copy_row_command(&project, &doc_snapshot, &row_snapshot, from, true)
                };
                match command {
                    Ok(Some(command)) => match self.execute_project_command(ui, command) {
                        Ok(_) => {
                            let side = match from {
                                CompareSide::Left => "left to right",
                                CompareSide::Right => "right to left",
                            };
                            let what = if group {
                                format!("Copied group {group_name} {side}")
                            } else {
                                format!("Copied {} {side}", row_snapshot.label)
                            };
                            status::set_message(ui, self.status, what);
                        }
                        Err(error) => status::set_message(ui, self.status, error),
                    },
                    Ok(None) => status::set_message(ui, self.status, "Already the same"),
                    Err(error) => status::set_message(ui, self.status, error),
                }
            }
            CompareMsg::ContextMenu { row, point } => {
                self.compare_context_menu(ui, row, point);
            }
            CompareMsg::ContextAction { row, action } => {
                if let Some(active) = self.active_document_key(ui) {
                    self.select_compare_row(ui, &active, row);
                }
                match action {
                    CompareCopyAction::CopyValue(from) => {
                        self.handle_compare_message(ui, CompareMsg::Copy { from, group: false });
                    }
                    CompareCopyAction::CopyGroup(from) => {
                        self.handle_compare_message(ui, CompareMsg::Copy { from, group: true });
                    }
                }
            }
            CompareMsg::PickFromTree(node_key) => {
                self.open_compare_picker_for_node(ui, &node_key);
            }
            CompareMsg::PickFromActive => {
                self.open_compare_picker_for_active(ui);
            }
            CompareMsg::PickerFilter(text) => {
                crate::dialogs::compare_pick::filter(self, ui, &text);
            }
            CompareMsg::PickerSelect(row) => {
                crate::dialogs::compare_pick::select(self, ui, row);
            }
            CompareMsg::PickerAccept => {
                crate::dialogs::compare_pick::accept(self, ui);
            }
            CompareMsg::PickerClosed(result) => {
                crate::dialogs::compare_pick::closed(self, ui, result);
            }
        }
    }

    fn active_compare_mut(&mut self, ui: &Ui<Msg>) -> Option<&mut CompareDoc> {
        let active = self.active_document_key(ui)?;
        self.documents
            .iter_mut()
            .find(|document| document.key == active)
            .and_then(|document| document.compare.as_mut())
    }

    fn select_compare_row(&mut self, ui: &mut Ui<Msg>, key: &DocKey, row: usize) {
        let Some(compare) = self
            .documents
            .iter_mut()
            .find(|document| &document.key == key)
            .and_then(|document| document.compare.as_mut())
        else {
            return;
        };
        if row < compare.visible.len() {
            ui[compare.list].select(Some(row));
            compare.selected_id = compare.row_id_for_display(row);
            compare.refresh_controls(ui);
        }
    }

    fn compare_context_menu(&mut self, ui: &mut Ui<Msg>, row: usize, point: Point) {
        let Some(active) = self.active_document_key(ui) else {
            return;
        };
        let Some(compare) = self
            .documents
            .iter()
            .find(|document| &document.key == &active)
            .and_then(|document| document.compare.as_ref())
        else {
            return;
        };
        let Some(entry) = compare.row_for_display(row) else {
            return;
        };
        let entry = entry.clone();
        let list = compare.list;
        let left_to_right = entry.differs && entry.left_value.is_some();
        let right_to_left = entry.differs && entry.right_value.is_some();
        let group_left_to_right = entry.group != ""
            && compare.rows.iter().any(|candidate| {
                candidate.group == entry.group
                    && candidate.depth == 0
                    && candidate.differs
                    && candidate.left_value.is_some()
            });
        let group_right_to_left = entry.group != ""
            && compare.rows.iter().any(|candidate| {
                candidate.group == entry.group
                    && candidate.depth == 0
                    && candidate.differs
                    && candidate.right_value.is_some()
            });
        ui[list].select(Some(row));
        if let Some(compare) = self
            .documents
            .iter_mut()
            .find(|document| &document.key == &active)
            .and_then(|document| document.compare.as_mut())
        {
            compare.selected_id = compare.row_id_for_display(row);
            compare.refresh_controls(ui);
        }
        let menu = bevel::Menu::new()
            .item(
                bevel::MenuItem::new("Copy Value &Left to Right")
                    .enabled(left_to_right)
                    .on_click(Msg::Compare(CompareMsg::ContextAction {
                        row,
                        action: CompareCopyAction::CopyValue(CompareSide::Left),
                    })),
            )
            .item(
                bevel::MenuItem::new("Copy Value &Right to Left")
                    .enabled(right_to_left)
                    .on_click(Msg::Compare(CompareMsg::ContextAction {
                        row,
                        action: CompareCopyAction::CopyValue(CompareSide::Right),
                    })),
            )
            .separator()
            .item(
                bevel::MenuItem::new(format!("Copy Group {} Left to Right", entry.group))
                    .enabled(group_left_to_right)
                    .on_click(Msg::Compare(CompareMsg::ContextAction {
                        row,
                        action: CompareCopyAction::CopyGroup(CompareSide::Left),
                    })),
            )
            .item(
                bevel::MenuItem::new(format!("Copy Group {} Right to Left", entry.group))
                    .enabled(group_right_to_left)
                    .on_click(Msg::Compare(CompareMsg::ContextAction {
                        row,
                        action: CompareCopyAction::CopyGroup(CompareSide::Right),
                    })),
            );
        ui.popup_menu(self.form, menu, point);
    }
}
