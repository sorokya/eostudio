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
use eostudio_core::record::{Record, RefValue, Value, owner_field_name};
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
    /// One row of a schema list field. The left and right paths differ when
    /// pairing by reference moved an element; `left_insert`/`right_insert`
    /// say where a row present on only the other side belongs.
    RecordRow {
        left_list: String,
        right_list: String,
        left_path: Option<String>,
        right_path: Option<String>,
        left_insert: usize,
        right_insert: usize,
    },
    /// One field inside a matched nested list row.
    NestedField {
        left_path: String,
        right_path: String,
        field: String,
    },
    /// One attached-table record (drops, talk).
    AttachedRow {
        table: String,
        left_index: Option<usize>,
        right_index: Option<usize>,
        left_insert: usize,
        right_insert: usize,
        fields: Vec<String>,
    },
    /// One field inside a matched attached record.
    AttachedField {
        table: String,
        left_index: usize,
        right_index: usize,
        field: String,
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

fn element_type(ty: &FieldType) -> Option<&FieldType> {
    match ty {
        FieldType::List { item, .. } => Some(item),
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

#[derive(Default)]
struct Pairing {
    pairs: Vec<(Option<usize>, Option<usize>)>,
    left_to_right: Vec<Option<usize>>,
    right_to_left: Vec<Option<usize>>,
}

fn pair_lists(left_keys: &[Option<String>], right_keys: &[Option<String>]) -> Pairing {
    let mut used = vec![false; right_keys.len()];
    let mut left_to_right = vec![None; left_keys.len()];
    for (left_index, key) in left_keys.iter().enumerate() {
        let Some(key) = key else {
            continue;
        };
        if let Some((right_index, _)) =
            right_keys
                .iter()
                .enumerate()
                .find(|(right_index, right_key)| {
                    !used[*right_index] && right_key.as_deref() == Some(key.as_str())
                })
        {
            used[right_index] = true;
            left_to_right[left_index] = Some(right_index);
        }
    }
    for (left_index, key) in left_keys.iter().enumerate() {
        if key.is_some() || left_to_right[left_index].is_some() {
            continue;
        }
        if left_index < right_keys.len() && !used[left_index] && right_keys[left_index].is_none() {
            used[left_index] = true;
            left_to_right[left_index] = Some(left_index);
        }
    }
    let mut right_to_left = vec![None; right_keys.len()];
    for (left_index, right_index) in left_to_right.iter().enumerate() {
        if let Some(right_index) = right_index {
            right_to_left[*right_index] = Some(left_index);
        }
    }
    let mut pairs = Vec::new();
    let mut cursor = 0usize;
    for (left_index, right_index) in left_to_right.iter().enumerate() {
        if let Some(right_index) = right_index {
            while cursor < *right_index {
                if right_to_left[cursor].is_none() {
                    pairs.push((None, Some(cursor)));
                }
                cursor += 1;
            }
            pairs.push((Some(left_index), Some(*right_index)));
            if *right_index >= cursor {
                cursor = *right_index + 1;
            }
        } else {
            pairs.push((Some(left_index), None));
        }
    }
    while cursor < right_keys.len() {
        if right_to_left[cursor].is_none() {
            pairs.push((None, Some(cursor)));
        }
        cursor += 1;
    }
    Pairing {
        pairs,
        left_to_right,
        right_to_left,
    }
}

fn insertion_index(
    source_index: usize,
    source_to_target: &[Option<usize>],
    target_len: usize,
) -> usize {
    let previous = (0..source_index)
        .rev()
        .find_map(|index| source_to_target.get(index).copied().flatten());
    let next = ((source_index + 1)..source_to_target.len())
        .find_map(|index| source_to_target.get(index).copied().flatten());
    match (previous, next) {
        (Some(previous), Some(next)) if previous + 1 == next => next.min(target_len),
        (None, Some(next)) => next.min(target_len),
        (_, None) => target_len,
        _ => target_len,
    }
}

fn first_reference_field(fields: &[Field]) -> Option<&Field> {
    fields
        .iter()
        .find(|field| field.reference.is_some() || field.role(&Role::Ref))
}

fn element_reference_key(
    _project: &Project,
    schema: &Schema,
    fields: &[Field],
    value: &Value,
) -> Option<String> {
    let Value::Struct(record) = value else {
        return None;
    };
    let field = first_reference_field(fields)?;
    let value = record.get(&field.name)?;
    let target = edit::field_reference_table(field, fields, schema, record);
    match value {
        Value::Ref(RefValue::None) | Value::Int(0) => None,
        Value::Ref(RefValue::Key(key)) => Some(format!("ref:{target:?}:{}", key.as_str())),
        Value::Ref(RefValue::Dangling(id)) => Some(format!("dangling:{target:?}:{id}")),
        Value::Int(number) => Some(format!("int:{target:?}:{number}")),
        other => Some(format!("other:{:?}", other)),
    }
}

fn element_reference_display(
    project: &Project,
    schema: &Schema,
    fields: &[Field],
    value: &Value,
) -> Option<String> {
    let Value::Struct(record) = value else {
        return None;
    };
    let field = first_reference_field(fields)?;
    let value = record.get(&field.name)?;
    if matches!(value, Value::Ref(RefValue::None) | Value::Int(0)) {
        return None;
    }
    Some(format_field_value(project, schema, record, field, value))
}

#[allow(clippy::too_many_arguments)]
fn add_nested_rows(
    project: &Project,
    schema: &Schema,
    ty: &FieldType,
    noun: &str,
    group: &str,
    depth: usize,
    left_list: Option<&Vec<Value>>,
    right_list: Option<&Vec<Value>>,
    left_prefix: &str,
    right_prefix: &str,
    sink: &mut RowSink,
) {
    let Some(element) = element_type(ty) else {
        return;
    };
    let left_items = left_list.map(Vec::as_slice).unwrap_or(&[]);
    let right_items = right_list.map(Vec::as_slice).unwrap_or(&[]);
    let mut left_keys = Vec::with_capacity(left_items.len());
    let mut right_keys = Vec::with_capacity(right_items.len());
    let mut struct_fields = None;
    if let FieldType::Struct(fields) = element {
        struct_fields = Some(fields.as_slice());
        for value in left_items {
            left_keys.push(element_reference_key(project, schema, fields, value));
        }
        for value in right_items {
            right_keys.push(element_reference_key(project, schema, fields, value));
        }
    } else {
        left_keys.resize(left_items.len(), None);
        right_keys.resize(right_items.len(), None);
    }
    let pairing = pair_lists(&left_keys, &right_keys);
    for (left_index, right_index) in pairing.pairs {
        let left = left_index.and_then(|index| left_items.get(index));
        let right = right_index.and_then(|index| right_items.get(index));
        let left_path = left_index.map(|index| format!("{left_prefix}[{index}]"));
        let right_path = right_index.map(|index| format!("{right_prefix}[{index}]"));
        let left_insert = right_index
            .map(|index| insertion_index(index, &pairing.right_to_left, left_items.len()))
            .unwrap_or(left_items.len());
        let right_insert = left_index
            .map(|index| insertion_index(index, &pairing.left_to_right, right_items.len()))
            .unwrap_or(right_items.len());
        let subject = left
            .and_then(|value| {
                element_reference_display(project, schema, struct_fields.unwrap_or(&[]), value)
            })
            .or_else(|| {
                right.and_then(|value| {
                    element_reference_display(project, schema, struct_fields.unwrap_or(&[]), value)
                })
            });
        let row_number = left_index.or(right_index).unwrap_or(0) + 1;
        let label = match subject {
            Some(subject) => format!("{noun}: {subject}"),
            None => format!("{noun} {row_number}"),
        };
        let differs = match (left, right) {
            (Some(left), Some(right)) => left != right,
            _ => true,
        };
        let (left_display, right_display) = if let Some(fields) = struct_fields {
            // A row present on one side only carries a readable summary in that
            // side's value column; the other side stays empty.
            let summary = |value: Option<&Value>| match value {
                Some(Value::Struct(record)) => summarize_record(project, schema, fields, record),
                _ => String::new(),
            };
            match (left.is_some(), right.is_some()) {
                (true, false) => (summary(left), String::new()),
                (false, true) => (String::new(), summary(right)),
                _ => (String::new(), String::new()),
            }
        } else {
            (
                left.map(|value| element_display(project, schema, element, value))
                    .unwrap_or_default(),
                right
                    .map(|value| element_display(project, schema, element, value))
                    .unwrap_or_default(),
            )
        };
        sink.push(
            group,
            CompareRow {
                id: format!("field:{left_prefix}:{left_index:?}:{right_index:?}"),
                group: group.to_owned(),
                label,
                depth,
                left: left_display,
                right: right_display,
                left_value: left.cloned(),
                right_value: right.cloned(),
                differs,
                copy: CompareCopy::RecordRow {
                    left_list: left_prefix.to_owned(),
                    right_list: right_prefix.to_owned(),
                    left_path: left_path.clone(),
                    right_path: right_path.clone(),
                    left_insert,
                    right_insert,
                },
            },
        );
        let (Some(left_record), Some(right_record), Some(fields)) = (
            left.and_then(|value| match value {
                Value::Struct(record) => Some(record),
                _ => None,
            }),
            right.and_then(|value| match value {
                Value::Struct(record) => Some(record),
                _ => None,
            }),
            struct_fields,
        ) else {
            continue;
        };
        let (Some(left_element_path), Some(right_element_path)) =
            (left_path.as_ref(), right_path.as_ref())
        else {
            continue;
        };
        for subfield in fields {
            if !field_visible(subfield, false) {
                continue;
            }
            if matches!(subfield.ty, FieldType::List { .. }) {
                let left_sub = left_record
                    .get(&subfield.name)
                    .and_then(|value| match value {
                        Value::List(items) => Some(items),
                        _ => None,
                    });
                let right_sub = right_record
                    .get(&subfield.name)
                    .and_then(|value| match value {
                        Value::List(items) => Some(items),
                        _ => None,
                    });
                if left_sub.is_some() || right_sub.is_some() {
                    let sub_noun =
                        crate::display::singularize_label(&crate::display::field_label(subfield));
                    add_nested_rows(
                        project,
                        schema,
                        &subfield.ty,
                        &sub_noun,
                        group,
                        depth + 1,
                        left_sub,
                        right_sub,
                        &format!("{left_element_path}.{}", subfield.name),
                        &format!("{right_element_path}.{}", subfield.name),
                        sink,
                    );
                }
                continue;
            }
            let left_value = left_record.get(&subfield.name).cloned();
            let right_value = right_record.get(&subfield.name).cloned();
            if left_value.is_none() && right_value.is_none() {
                continue;
            }
            let left_display = left_value
                .as_ref()
                .map(|value| format_field_value(project, schema, left_record, subfield, value))
                .unwrap_or_default();
            let right_display = right_value
                .as_ref()
                .map(|value| format_field_value(project, schema, right_record, subfield, value))
                .unwrap_or_default();
            sink.push(
                group,
                CompareRow {
                    id: format!(
                        "field:{left_element_path}.{}.{}",
                        subfield.name, right_element_path
                    ),
                    group: group.to_owned(),
                    label: crate::display::field_label(subfield),
                    depth: depth + 1,
                    left: left_display,
                    right: right_display,
                    left_value,
                    right_value,
                    differs: left_record.get(&subfield.name) != right_record.get(&subfield.name),
                    copy: CompareCopy::NestedField {
                        left_path: left_element_path.clone(),
                        right_path: right_element_path.clone(),
                        field: subfield.name.clone(),
                    },
                },
            );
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

#[allow(clippy::too_many_arguments)]
fn add_attached_rows(
    project: &Project,
    attached_schema: &Schema,
    group: &str,
    left_records: &[Record],
    right_records: &[Record],
    sink: &mut RowSink,
) {
    let fields: Vec<&Field> = attached_schema
        .fields
        .iter()
        .filter(|field| field_visible(field, true))
        .collect();
    let left_keys: Vec<Option<String>> = left_records
        .iter()
        .map(|record| {
            element_reference_key(
                project,
                attached_schema,
                &attached_schema.fields,
                &Value::Struct(record.clone()),
            )
        })
        .collect();
    let right_keys: Vec<Option<String>> = right_records
        .iter()
        .map(|record| {
            element_reference_key(
                project,
                attached_schema,
                &attached_schema.fields,
                &Value::Struct(record.clone()),
            )
        })
        .collect();
    let pairing = pair_lists(&left_keys, &right_keys);
    let noun = crate::display::table_singular_title(&attached_schema.table);
    for (left_index, right_index) in pairing.pairs {
        let left = left_index.and_then(|index| left_records.get(index));
        let right = right_index.and_then(|index| right_records.get(index));
        let left_insert = right_index
            .map(|index| insertion_index(index, &pairing.right_to_left, left_records.len()))
            .unwrap_or(left_records.len());
        let right_insert = left_index
            .map(|index| insertion_index(index, &pairing.left_to_right, right_records.len()))
            .unwrap_or(right_records.len());
        let subject = left
            .and_then(|record| {
                element_reference_display(
                    project,
                    attached_schema,
                    &attached_schema.fields,
                    &Value::Struct(record.clone()),
                )
            })
            .or_else(|| {
                right.and_then(|record| {
                    element_reference_display(
                        project,
                        attached_schema,
                        &attached_schema.fields,
                        &Value::Struct(record.clone()),
                    )
                })
            });
        let row_number = left_index.or(right_index).unwrap_or(0) + 1;
        let label = match subject {
            Some(subject) => format!("{noun}: {subject}"),
            None => format!("{noun} {row_number}"),
        };
        let differs = match (left, right) {
            (Some(left), Some(right)) => left != right,
            _ => true,
        };
        let visible_fields: Vec<Field> = fields.iter().map(|field| (*field).clone()).collect();
        let summary = |record: Option<&Record>| match record {
            Some(record) => summarize_record(project, attached_schema, &visible_fields, record),
            None => String::new(),
        };
        let (left_display, right_display) = match (left, right) {
            (Some(left), None) => (summary(Some(left)), String::new()),
            (None, Some(right)) => (String::new(), summary(Some(right))),
            _ => (String::new(), String::new()),
        };
        sink.push(
            group,
            CompareRow {
                id: format!(
                    "attached:{}:{left_index:?}:{right_index:?}",
                    attached_schema.table
                ),
                group: group.to_owned(),
                label,
                depth: 1,
                left: left_display,
                right: right_display,
                left_value: left.cloned().map(Value::Struct),
                right_value: right.cloned().map(Value::Struct),
                differs,
                copy: CompareCopy::AttachedRow {
                    table: attached_schema.table.clone(),
                    left_index,
                    right_index,
                    left_insert,
                    right_insert,
                    fields: fields.iter().map(|field| field.name.clone()).collect(),
                },
            },
        );
        let (Some(left_index), Some(right_index), Some(left), Some(right)) =
            (left_index, right_index, left, right)
        else {
            continue;
        };
        for field in &fields {
            let left_value = left.get(&field.name).cloned();
            let right_value = right.get(&field.name).cloned();
            if left_value.is_none() && right_value.is_none() {
                continue;
            }
            let left_display = left_value
                .as_ref()
                .map(|value| format_field_value(project, attached_schema, left, field, value))
                .unwrap_or_default();
            let right_display = right_value
                .as_ref()
                .map(|value| format_field_value(project, attached_schema, right, field, value))
                .unwrap_or_default();
            sink.push(
                group,
                CompareRow {
                    id: format!(
                        "attached:{}[{left_index}][{right_index}].{}",
                        attached_schema.table, field.name
                    ),
                    group: group.to_owned(),
                    label: crate::display::field_label(field),
                    depth: 2,
                    left: left_display,
                    right: right_display,
                    left_value,
                    right_value,
                    differs: left.get(&field.name) != right.get(&field.name),
                    copy: CompareCopy::AttachedField {
                        table: attached_schema.table.clone(),
                        left_index,
                        right_index,
                        field: field.name.clone(),
                    },
                },
            );
        }
    }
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
    let left_name = crate::display::compare_side_name(project, table, left_key);
    let right_name = crate::display::compare_side_name(project, table, right_key);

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
        let left_items = match &left_value {
            Some(Value::List(items)) => Some(items),
            _ => None,
        };
        let right_items = match &right_value {
            Some(Value::List(items)) => Some(items),
            _ => None,
        };
        let nested_structs = matches!(
            &field.ty,
            FieldType::List { item, .. } if matches!(item.as_ref(), FieldType::Struct(_))
        ) && (left_items.is_some() || right_items.is_some());
        if !nested_structs {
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
        }
        if left_items.is_some() || right_items.is_some() {
            let noun = crate::display::singularize_label(&crate::display::field_label(field));
            add_nested_rows(
                project,
                schema,
                &field.ty,
                &noun,
                &group,
                1,
                left_items,
                right_items,
                &field.name,
                &field.name,
                &mut sink,
            );
        }
    }

    for (attached_index, attached_schema) in attached_schemas.iter().enumerate() {
        let group = crate::display::table_title(&attached_schema.table);
        add_attached_rows(
            project,
            attached_schema,
            &group,
            &left_attached[attached_index].1,
            &right_attached[attached_index].1,
            &mut sink,
        );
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
    let left_name = crate::display::compare_side_name(project, "maps", left_key);
    let right_name = crate::display::compare_side_name(project, "maps", right_key);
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
            .filter(|row| {
                row.differs
                    && !matches!(
                        row.copy,
                        CompareCopy::NestedField { .. } | CompareCopy::AttachedField { .. }
                    )
            })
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
                let status = match (row.left_value.is_some(), row.right_value.is_some()) {
                    (false, true) => format!("Only in {}", self.right_name),
                    (true, false) => format!("Only in {}", self.left_name),
                    _ if row.differs => "Changed".to_owned(),
                    _ => String::new(),
                };
                ListItem::new(status)
                    .subitem(format!("{indent}{}", row.label))
                    .subitem(row.left.clone())
                    .subitem(row.right.clone())
                    .bold(!self.only_differences && row.differs)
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

    #[cfg(test)]
    pub(crate) fn summary_text_for_test(&self) -> String {
        let differences = self.difference_count();
        match differences {
            0 => "No differences".to_owned(),
            1 => "1 difference".to_owned(),
            count => format!("{count} differences"),
        }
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
        let status_needed = self
            .rows
            .iter()
            .map(|row| {
                let status = match (row.left_value.is_some(), row.right_value.is_some()) {
                    (false, true) => format!("Only in {}", self.right_name),
                    (true, false) => format!("Only in {}", self.left_name),
                    _ if row.differs => "Changed".to_owned(),
                    _ => String::new(),
                };
                ui.text_size(&status, false).width + 16
            })
            .max()
            .unwrap_or(0);
        let diff_w = (132.min(usable / 4).max(72))
            .max(status_needed)
            .min((usable / 2).max(72));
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
        Button::new("Copy Group Right")
            .enabled(false)
            .hint("Copy the selected row's whole group left to right")
            .accessible_name("Copy the selected group from left to right")
            .bounds(468, 5, 112, 22)
            .on_click(Msg::Compare(CompareMsg::Copy {
                from: CompareSide::Left,
                group: true,
            })),
    );
    let group_to_left = ui.add(
        toolbar,
        Button::new("Copy Group Left")
            .enabled(false)
            .hint("Copy the selected row's whole group right to left")
            .accessible_name("Copy the selected group from right to left")
            .bounds(586, 5, 112, 22)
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

fn side_key(doc: &CompareDoc, side: CompareSide) -> &Key {
    match side {
        CompareSide::Left => &doc.left_key,
        CompareSide::Right => &doc.right_key,
    }
}

fn value_at_path(
    project: &Project,
    table: &str,
    key: &Key,
    path: &str,
) -> Result<Option<Value>, String> {
    match edit::value_at(
        project,
        &RecordRef::new(table.to_owned(), key.clone()),
        &FieldPath::new(path.to_owned()),
    ) {
        Ok(value) => Ok(Some(value)),
        Err(_) => Ok(None),
    }
}

fn nested_field_value(
    project: &Project,
    table: &str,
    key: &Key,
    path: &str,
    field: &str,
) -> Result<Option<Value>, String> {
    let Some(value) = value_at_path(project, table, key, path)? else {
        return Ok(None);
    };
    let Value::Struct(record) = value else {
        return Ok(None);
    };
    Ok(record.get(field).cloned())
}

fn attached_record_owner_adjusted(
    project: &Project,
    doc: &CompareDoc,
    table: &str,
    target_key: &Key,
    record: &Record,
) -> Record {
    let Some(schema) = project.schema(table) else {
        return record.clone();
    };
    let mut record = record.clone();
    let Some(owner_field) = owner_field_name(schema) else {
        return record;
    };
    if !record.contains_key(owner_field) {
        return record;
    }
    let is_ref = schema
        .fields
        .iter()
        .find(|field| field.name == owner_field)
        .is_some_and(|field| field.reference.is_some());
    let value = if is_ref {
        Value::Ref(RefValue::Key(target_key.clone()))
    } else {
        Value::Int(
            project
                .lock
                .table(&doc.table)
                .and_then(|lock| lock.id_of(target_key))
                .map_or(0, i64::from),
        )
    };
    record.insert(owner_field.to_owned(), value);
    record
}

fn copy_row_command(
    project: &Project,
    doc: &CompareDoc,
    row: &CompareRow,
    from: CompareSide,
    skip_if_same: bool,
    ignore_missing: bool,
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
                .cloned();
            let Some(source) = source else {
                return if ignore_missing {
                    Ok(None)
                } else {
                    Err("The source field has no value to copy".to_owned())
                };
            };
            let target = project
                .tables
                .get(&doc.table)
                .and_then(|records| records.get(target_key))
                .and_then(|record| record.get(field))
                .cloned();
            let Some(target) = target else {
                return if ignore_missing {
                    Ok(None)
                } else {
                    Err("The target field does not exist".to_owned())
                };
            };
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
        CompareCopy::RecordRow {
            left_list,
            right_list,
            left_path,
            right_path,
            left_insert,
            right_insert,
        } => {
            let (source_path, target_path, target_list, target_insert) = match from {
                CompareSide::Left => (left_path, right_path, right_list, *right_insert),
                CompareSide::Right => (right_path, left_path, left_list, *left_insert),
            };
            let Some(source_path) = source_path else {
                return Ok(None);
            };
            let Some(source_value) = value_at_path(project, &doc.table, source_key, source_path)?
            else {
                return if ignore_missing {
                    Ok(None)
                } else {
                    Err("The source row no longer exists".to_owned())
                };
            };
            let target = RecordRef::new(doc.table.clone(), target_key.clone());
            if let Some(target_path) = target_path {
                let Some(old) = value_at_path(project, &doc.table, target_key, target_path)? else {
                    return if ignore_missing {
                        Ok(None)
                    } else {
                        Err("The target row no longer exists".to_owned())
                    };
                };
                if old == source_value {
                    return Ok(None);
                }
                Ok(Some(Command::SetValue {
                    target,
                    path: FieldPath::new(target_path.clone()),
                    old,
                    new: source_value,
                }))
            } else {
                let items = edit::value_at(project, &target, &FieldPath::new(target_list.clone()))
                    .ok()
                    .and_then(|value| match value {
                        Value::List(items) => Some(items),
                        _ => None,
                    })
                    .ok_or_else(|| "The target list no longer exists".to_owned())?;
                if target_insert > items.len() {
                    return Err("The target list is shorter than this row".to_owned());
                }
                Ok(Some(Command::InsertListItem {
                    target,
                    path: FieldPath::new(target_list.clone()),
                    index: target_insert,
                    value: source_value,
                }))
            }
        }
        CompareCopy::NestedField {
            left_path,
            right_path,
            field,
        } => {
            let (source_path, target_path) = match from {
                CompareSide::Left => (left_path, right_path),
                CompareSide::Right => (right_path, left_path),
            };
            let source = nested_field_value(project, &doc.table, source_key, source_path, field)?;
            let Some(source) = source else {
                return if ignore_missing {
                    Ok(None)
                } else {
                    Err("The source field has no value to copy".to_owned())
                };
            };
            let old = nested_field_value(project, &doc.table, target_key, target_path, field)?;
            let Some(old) = old else {
                return if ignore_missing {
                    Ok(None)
                } else {
                    Err("The target field does not exist".to_owned())
                };
            };
            if old == source {
                return Ok(None);
            }
            Ok(Some(Command::SetValue {
                target: RecordRef::new(doc.table.clone(), target_key.clone()),
                path: FieldPath::new(format!("{target_path}.{field}")),
                old,
                new: source,
            }))
        }
        CompareCopy::AttachedRow {
            table,
            left_index,
            right_index,
            left_insert,
            right_insert,
            fields,
        } => {
            let (source_index, target_index, target_insert) = match from {
                CompareSide::Left => (left_index, right_index, *right_insert),
                CompareSide::Right => (right_index, left_index, *left_insert),
            };
            let source_records = project
                .attached
                .get(table)
                .and_then(|owners| owners.get(source_key))
                .cloned()
                .unwrap_or_default();
            let Some(source_index) = source_index else {
                return Ok(None);
            };
            let Some(source_record) = source_records.get(*source_index).cloned() else {
                return if ignore_missing {
                    Ok(None)
                } else {
                    Err("The source entry no longer exists".to_owned())
                };
            };
            let target_records = project
                .attached
                .get(table)
                .and_then(|owners| owners.get(target_key))
                .cloned()
                .unwrap_or_default();
            let target = RecordRef::new(doc.table.clone(), target_key.clone());
            if let Some(target_index) = target_index {
                let Some(target_record) = target_records.get(*target_index) else {
                    return if ignore_missing {
                        Ok(None)
                    } else {
                        Err("The target has no matching entry".to_owned())
                    };
                };
                let mut commands = Vec::new();
                for field in fields {
                    let Some(source_value) = source_record.get(field) else {
                        continue;
                    };
                    let Some(old) = target_record.get(field) else {
                        continue;
                    };
                    if source_value == old {
                        continue;
                    }
                    commands.push(Command::SetValue {
                        target: target.clone(),
                        path: FieldPath::new(format!("{table}[{target_index}].{field}")),
                        old: old.clone(),
                        new: source_value.clone(),
                    });
                }
                match commands.len() {
                    0 => Ok(None),
                    1 => Ok(commands.pop()),
                    _ => Ok(Some(Command::Composite(commands))),
                }
            } else if target_records.is_empty() {
                let Some(blank) =
                    edit::default_attached_record(project, &doc.table, target_key, table)
                else {
                    return Err("The target has no matching entry".to_owned());
                };
                let mut commands = Vec::new();
                for field in fields {
                    let Some(source_value) = source_record.get(field) else {
                        continue;
                    };
                    let Some(old) = blank.get(field) else {
                        continue;
                    };
                    if old == source_value {
                        continue;
                    }
                    commands.push(Command::SetValue {
                        target: target.clone(),
                        path: FieldPath::new(format!("{table}[0].{field}")),
                        old: old.clone(),
                        new: source_value.clone(),
                    });
                }
                let command = match commands.len() {
                    0 => return Ok(None),
                    1 => commands.pop().expect("one command"),
                    _ => Command::Composite(commands),
                };
                Ok(Some(Command::WithCreatedAttached {
                    target,
                    table: table.clone(),
                    index: 0,
                    record: blank,
                    command: Box::new(command),
                }))
            } else {
                let record =
                    attached_record_owner_adjusted(project, doc, table, target_key, &source_record);
                Ok(Some(Command::InsertAttachedRecord {
                    target,
                    table: table.clone(),
                    index: target_insert.min(target_records.len()),
                    record,
                }))
            }
        }
        CompareCopy::AttachedField {
            table,
            left_index,
            right_index,
            field,
        } => {
            let (source_index, target_index) = match from {
                CompareSide::Left => (left_index, right_index),
                CompareSide::Right => (right_index, left_index),
            };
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
            let source_value = source_records
                .get(*source_index)
                .and_then(|record| record.get(field))
                .cloned();
            let Some(source_value) = source_value else {
                return if ignore_missing {
                    Ok(None)
                } else {
                    Err("The source field has no value to copy".to_owned())
                };
            };
            let target = RecordRef::new(doc.table.clone(), target_key.clone());
            let Some(target_record) = target_records.get(*target_index) else {
                return Err("The target has no matching entry".to_owned());
            };
            let Some(old) = target_record.get(field).cloned() else {
                return if ignore_missing {
                    Ok(None)
                } else {
                    Err("The target field does not exist".to_owned())
                };
            };
            if old == source_value {
                return Ok(None);
            }
            Ok(Some(Command::SetValue {
                target,
                path: FieldPath::new(format!("{table}[{target_index}].{field}")),
                old,
                new: source_value,
            }))
        }
        CompareCopy::MapHeader { path } => {
            let source = project
                .map_documents
                .get(source_key)
                .and_then(|map| map.header.get(path))
                .cloned();
            let Some(source) = source else {
                return if ignore_missing {
                    Ok(None)
                } else {
                    Err("The source property has no value to copy".to_owned())
                };
            };
            let old = project
                .map_documents
                .get(target_key)
                .and_then(|map| map.header.get(path))
                .cloned();
            let Some(old) = old else {
                return if ignore_missing {
                    Ok(None)
                } else {
                    Err("The target property does not exist".to_owned())
                };
            };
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

fn field_names_record(project: &Project, doc: &CompareDoc, field: &str) -> bool {
    project
        .schema(&doc.table)
        .and_then(|schema| schema.field(field))
        .is_some_and(|field| field.role(&Role::Name))
}

fn copy_group_command(
    project: &Project,
    doc: &CompareDoc,
    group: &str,
    from: CompareSide,
) -> Result<Option<Command>, String> {
    let mut commands = Vec::new();
    for row in &doc.rows {
        if row.group != group {
            continue;
        }
        match &row.copy {
            CompareCopy::RecordField { field } => {
                if field_names_record(project, doc, field) {
                    continue;
                }
            }
            CompareCopy::MapHeader { .. } => {}
            _ => continue,
        }
        if let Some(command) = copy_row_command(project, doc, row, from, true, true)? {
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
        self.open_compare_picker_for_document(ui, &active);
    }

    pub(crate) fn open_compare_picker_for_document(&mut self, ui: &mut Ui<Msg>, key: &DocKey) {
        match key {
            DocKey::Record { table, key } => {
                self.open_compare_picker_for(ui, table, key.clone());
            }
            DocKey::Map(key) => self.open_compare_picker_for(ui, "maps", key.clone()),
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
                    copy_row_command(&project, &doc_snapshot, &row_snapshot, from, true, false)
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
            CompareMsg::PickFromDocument(key) => {
                self.open_compare_picker_for_document(ui, &key);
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
            .find(|document| document.key == active)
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
        let group_left_to_right = !entry.group.is_empty()
            && compare.rows.iter().any(|candidate| {
                candidate.group == entry.group
                    && candidate.depth == 0
                    && candidate.differs
                    && candidate.left_value.is_some()
            });
        let group_right_to_left = !entry.group.is_empty()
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
            .find(|document| document.key == active)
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
