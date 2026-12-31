//! Tolerant reading and migration of raw record values stored in the project
//! manifest (the trailing `eof` pub metadata, DESIGN.md §4.6).
//!
//! Unlike canonical record TOML, stored metadata may come from an older
//! project whose schema has since changed: fields can be missing, renamed or
//! removed, and values can no longer fit their field. Export uses
//! [`stored_record_from_table`] to fill missing fields with defaults, ignore
//! unknown entries and replace values that no longer fit with the field
//! default (reporting each replacement). Schema edits use
//! [`migrate_stored_table`] to update the stored metadata like every project
//! record.

use std::collections::BTreeMap;

use toml::Value as TomlValue;

use crate::schema::{DefaultValue, EnumDef, Field, FieldType, Schema};
use crate::text::encode_cp1252;

use super::value::{Record, Value};

/// One stored field value that no longer fits the schema and was replaced by
/// its default on export.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredValueLoss {
    /// Dotted field path (lists use `[index]`, for example `trades[0].item_id`).
    pub path: String,
    /// The raw stored TOML value, in short readable form.
    pub old: String,
    /// Why the value did not fit.
    pub detail: String,
    /// The default value written instead.
    pub new: String,
}

/// Converts a stored manifest record table to a raw codec record.
///
/// Missing fields receive their schema default. Unknown entries are ignored
/// (the caller keeps the original table untouched). A present value that does
/// not fit its field's type, limits or enum receives the field default and
/// produces a [`StoredValueLoss`] naming the path.
pub fn stored_record_from_table(
    table: &toml::Table,
    schema: &Schema,
) -> (Record, Vec<StoredValueLoss>) {
    let mut losses = Vec::new();
    let mut record = Record::new();
    for field in &schema.fields {
        let raw = table.get(&field.name);
        let value = stored_field_value(raw, field, &field.name.clone(), schema, &mut losses);
        record.insert(field.name.clone(), value);
    }
    (record, losses)
}

/// A raw default record with references as numeric ids, ready for the codec.
pub fn raw_default_record(schema: &Schema) -> Record {
    let mut record = Record::new();
    for field in &schema.fields {
        record.insert(field.name.clone(), default_value_for_field(field, schema));
    }
    record
}

fn stored_field_value(
    raw: Option<&TomlValue>,
    field: &Field,
    path: &str,
    schema: &Schema,
    losses: &mut Vec<StoredValueLoss>,
) -> Value {
    match raw {
        None => default_value_for_field(field, schema),
        Some(raw) => stored_typed_value(raw, &field.ty, path, Some(field), schema, losses),
    }
}

fn stored_typed_value(
    raw: &TomlValue,
    ty: &FieldType,
    path: &str,
    field: Option<&Field>,
    schema: &Schema,
    losses: &mut Vec<StoredValueLoss>,
) -> Value {
    let default = field
        .map(|field| default_value_for_field(field, schema))
        .unwrap_or_else(|| default_value_for_type(ty, schema));
    match ty {
        FieldType::Struct(subfields) => {
            let TomlValue::Table(table) = raw else {
                push_loss(losses, path, raw, &default, "expected a table");
                return default;
            };
            let mut record = Record::new();
            for sub in subfields {
                let sub_path = join_path(path, &sub.name);
                let value =
                    stored_field_value(table.get(&sub.name), sub, &sub_path, schema, losses);
                record.insert(sub.name.clone(), value);
            }
            Value::Struct(record)
        }
        FieldType::List {
            item,
            min_items,
            max_items,
        } => {
            let TomlValue::Array(values) = raw else {
                push_loss(losses, path, raw, &default, "expected an array");
                return default;
            };
            if values.len() < *min_items as usize || values.len() > *max_items as usize {
                push_loss(
                    losses,
                    path,
                    raw,
                    &default,
                    &format!(
                        "list has {} item(s), outside {min_items}..={max_items}",
                        values.len()
                    ),
                );
                return default;
            }
            let mut converted = Vec::with_capacity(values.len());
            for (index, value) in values.iter().enumerate() {
                let child_path = format!("{path}[{index}]");
                converted.push(stored_typed_value(
                    value,
                    item,
                    &child_path,
                    None,
                    schema,
                    losses,
                ));
            }
            Value::List(converted)
        }
        _ => match parse_fit(raw, ty, schema) {
            Ok(value) => value,
            Err(detail) => {
                push_loss(losses, path, raw, &default, &detail);
                default
            }
        },
    }
}

fn push_loss(
    losses: &mut Vec<StoredValueLoss>,
    path: &str,
    raw: &TomlValue,
    default: &Value,
    detail: &str,
) {
    losses.push(StoredValueLoss {
        path: path.to_owned(),
        old: format_toml_value(raw),
        detail: detail.to_owned(),
        new: value_to_toml(default)
            .map(|value| format_toml_value(&value))
            .unwrap_or_default(),
    });
}

fn parse_fit(raw: &TomlValue, ty: &FieldType, schema: &Schema) -> Result<Value, String> {
    match ty {
        FieldType::Int { min, max } => {
            let Some(number) = raw.as_integer() else {
                return Err(format!("expected an integer, found {}", raw.type_str()));
            };
            if number < *min || number > *max {
                return Err(format!("value {number} is outside {min}..={max}"));
            }
            Ok(Value::Int(number))
        }
        FieldType::String { max_length } => {
            let Some(text) = raw.as_str() else {
                return Err(format!("expected a string, found {}", raw.type_str()));
            };
            let bytes = encode_cp1252(text).map_err(|error| error.to_string())?;
            if bytes.len() > *max_length as usize {
                return Err(format!(
                    "string is {} bytes, longer than maximum {max_length}",
                    bytes.len()
                ));
            }
            Ok(Value::Str(text.to_owned()))
        }
        FieldType::Bool => {
            let Some(flag) = raw.as_bool() else {
                return Err(format!("expected a boolean, found {}", raw.type_str()));
            };
            Ok(Value::Bool(flag))
        }
        FieldType::Enum { name } => {
            let Some(definition) = schema.enum_def(name) else {
                return Err(format!("unknown enum `{name}`"));
            };
            match raw {
                TomlValue::String(label) => {
                    if definition.values.contains_key(label) {
                        Ok(Value::Enum(label.clone()))
                    } else {
                        Err(format!("`{label}` is not a value of enum `{name}`"))
                    }
                }
                TomlValue::Integer(number) => definition
                    .variant(*number)
                    .map(|label| Value::Enum(label.to_owned()))
                    .ok_or_else(|| format!("unknown value {number} for enum `{name}`")),
                other => Err(format!(
                    "expected an enum value, found {}",
                    other.type_str()
                )),
            }
        }
        FieldType::List {
            min_items,
            max_items,
            ..
        } => Err(format!(
            "expected a list of {min_items}..={max_items} items, found {}",
            raw.type_str()
        )),
        FieldType::Struct(_) => Err(format!("expected a table, found {}", raw.type_str())),
    }
}

/// The default value for one schema field, with references kept numeric.
pub(crate) fn default_value_for_field(field: &Field, schema: &Schema) -> Value {
    match &field.default {
        Some(default) => value_from_default(default, &field.ty, schema),
        None => default_value_for_type(&field.ty, schema),
    }
}

fn default_value_for_type(ty: &FieldType, schema: &Schema) -> Value {
    match ty {
        FieldType::Int { min, max } => {
            if *min <= 0 && 0 <= *max {
                Value::Int(0)
            } else {
                Value::Int(*min)
            }
        }
        FieldType::String { .. } => Value::Str(String::new()),
        FieldType::Bool => Value::Bool(false),
        FieldType::Enum { name } => {
            let label = schema
                .enum_def(name)
                .and_then(|definition| definition.values.keys().next().cloned())
                .unwrap_or_default();
            Value::Enum(label)
        }
        FieldType::List {
            item,
            min_items,
            max_items,
        } => {
            let count = (*min_items).min(*max_items);
            let mut values = Vec::with_capacity(count as usize);
            for _ in 0..count {
                values.push(default_value_for_type(item, schema));
            }
            Value::List(values)
        }
        FieldType::Struct(fields) => {
            let mut record = Record::new();
            for field in fields {
                record.insert(field.name.clone(), default_value_for_field(field, schema));
            }
            Value::Struct(record)
        }
    }
}

fn value_from_default(default: &DefaultValue, ty: &FieldType, schema: &Schema) -> Value {
    match (default, ty) {
        (DefaultValue::Struct(values), FieldType::Struct(fields)) => {
            let mut record = Record::new();
            for field in fields {
                let value = match values.get(&field.name) {
                    Some(value) => value_from_default(value, &field.ty, schema),
                    None => default_value_for_field(field, schema),
                };
                record.insert(field.name.clone(), value);
            }
            Value::Struct(record)
        }
        (DefaultValue::List(values), FieldType::List { item, .. }) => Value::List(
            values
                .iter()
                .map(|value| value_from_default(value, item, schema))
                .collect(),
        ),
        (DefaultValue::Int(value), _) => Value::Int(*value),
        (DefaultValue::String(value), _) => Value::Str(value.clone()),
        (DefaultValue::Enum(value), _) => Value::Enum(value.clone()),
        (DefaultValue::Bool(value), _) => Value::Bool(*value),
        (DefaultValue::List(values), _) => Value::List(
            values
                .iter()
                .map(|value| value_from_default(value, &FieldType::Int { min: 0, max: 0 }, schema))
                .collect(),
        ),
        (DefaultValue::Struct(_), _) => Value::Struct(Record::new()),
    }
}

pub(crate) fn value_to_toml(value: &Value) -> Option<TomlValue> {
    match value {
        Value::Int(number) => Some(TomlValue::Integer(*number)),
        Value::Str(text) => Some(TomlValue::String(text.clone())),
        Value::Bool(flag) => Some(TomlValue::Boolean(*flag)),
        Value::Enum(variant) => Some(TomlValue::String(variant.clone())),
        Value::List(values) => Some(TomlValue::Array(
            values
                .iter()
                .filter_map(value_to_toml)
                .collect::<Vec<TomlValue>>(),
        )),
        Value::Struct(record) => {
            let mut table = toml::Table::new();
            for (name, value) in record {
                if let Some(value) = value_to_toml(value) {
                    table.insert(name.clone(), value);
                }
            }
            Some(TomlValue::Table(table))
        }
        Value::Ref(super::value::RefValue::None) => Some(TomlValue::Integer(0)),
        Value::Ref(super::value::RefValue::Dangling(id)) => {
            Some(TomlValue::Integer(i64::from(*id)))
        }
        Value::Ref(super::value::RefValue::Key(_)) => None,
    }
}

fn format_toml_value(value: &TomlValue) -> String {
    match value {
        TomlValue::String(text) => format!("{text:?}"),
        TomlValue::Integer(number) => number.to_string(),
        TomlValue::Float(number) => number.to_string(),
        TomlValue::Boolean(flag) => flag.to_string(),
        TomlValue::Datetime(datetime) => datetime.to_string(),
        TomlValue::Array(values) => {
            let parts: Vec<String> = values.iter().map(format_toml_value).collect();
            format!("[{}]", parts.join(", "))
        }
        TomlValue::Table(table) => {
            let parts: Vec<String> = table
                .iter()
                .map(|(key, value)| format!("{key} = {}", format_toml_value(value)))
                .collect();
            format!("{{ {} }}", parts.join(", "))
        }
    }
}

fn join_path(parent: &str, name: &str) -> String {
    if parent.is_empty() {
        name.to_owned()
    } else {
        format!("{parent}.{name}")
    }
}

/// The TOML default value for a schema field.
pub(crate) fn toml_default_for_field(field: &Field, schema: &Schema) -> TomlValue {
    value_to_toml(&default_value_for_field(field, schema))
        .unwrap_or(TomlValue::String(String::new()))
}

fn toml_default_for_type(ty: &FieldType, schema: &Schema) -> TomlValue {
    value_to_toml(&default_value_for_type(ty, schema)).unwrap_or(TomlValue::String(String::new()))
}

/// Normalises a stored record table to a schema in place: fills missing fields
/// with defaults and replaces values that no longer fit with their default.
/// Unknown entries are kept untouched. Returns whether anything changed.
pub fn normalize_stored_table(table: &mut toml::Table, schema: &Schema) -> bool {
    normalize_stored_fields(table, &schema.fields, schema)
}

fn normalize_stored_fields(table: &mut toml::Table, fields: &[Field], schema: &Schema) -> bool {
    let mut changed = false;
    for field in fields {
        let default = toml_default_for_field(field, schema);
        match table.get_mut(&field.name) {
            Some(slot) => {
                let (valid, nested_changed) =
                    normalize_toml_value(slot, &field.ty, &default, schema);
                changed |= nested_changed;
                if !valid {
                    *slot = default;
                    changed = true;
                }
            }
            None => {
                table.insert(field.name.clone(), default);
                changed = true;
            }
        }
    }
    changed
}

/// Returns `(fits, changed)`. When `fits` is false the caller replaces the
/// value with its default.
fn normalize_toml_value(
    slot: &mut TomlValue,
    ty: &FieldType,
    _default: &TomlValue,
    schema: &Schema,
) -> (bool, bool) {
    match ty {
        FieldType::Struct(fields) => {
            let TomlValue::Table(table) = slot else {
                return (false, false);
            };
            let changed = normalize_stored_fields(table, fields, schema);
            (true, changed)
        }
        FieldType::List {
            item,
            min_items,
            max_items,
        } => {
            let TomlValue::Array(values) = slot else {
                return (false, false);
            };
            if values.len() < *min_items as usize || values.len() > *max_items as usize {
                return (false, false);
            }
            let item_default = toml_default_for_type(item, schema);
            let mut changed = false;
            for value in values.iter_mut() {
                let (valid, nested_changed) =
                    normalize_toml_value(value, item, &item_default, schema);
                changed |= nested_changed;
                if !valid {
                    *value = item_default.clone();
                    changed = true;
                }
            }
            (true, changed)
        }
        _ => (parse_fit(slot, ty, schema).is_ok(), false),
    }
}

/// Migrates a stored record table from `before` to `after`, like every project
/// record.
///
/// Fields present in both schemas keep their value (nested structs and lists
/// recurse). Removed fields are dropped and added fields get their default.
/// When `infer_renames` is true, an unmatched field in the same position of the
/// same parent is treated as renamed. Enum variant labels that were renamed
/// while keeping their numeric value are rewritten in place. Finally every
/// value is normalised to `after`, keeping unknown entries that neither
/// schema declares.
pub fn migrate_stored_table(
    table: &mut toml::Table,
    before: &Schema,
    after: &Schema,
    infer_renames: bool,
) -> bool {
    let mut changed =
        migrate_stored_fields(table, &before.fields, &after.fields, after, infer_renames);
    let renames = enum_label_renames(before, after);
    if !renames.is_empty() {
        changed |= rewrite_enum_labels(table, &after.fields, &renames);
    }
    changed |= normalize_stored_table(table, after);
    changed
}

fn migrate_stored_fields(
    table: &mut toml::Table,
    before: &[Field],
    after: &[Field],
    after_schema: &Schema,
    infer_renames: bool,
) -> bool {
    let mut changed = false;
    let mut new_for_old: Vec<Option<usize>> = vec![None; before.len()];
    let mut used_new = vec![false; after.len()];
    for (old_index, old) in before.iter().enumerate() {
        if let Some(new_index) = after.iter().position(|field| field.name == old.name) {
            new_for_old[old_index] = Some(new_index);
            used_new[new_index] = true;
        }
    }
    if infer_renames {
        for (old_index, _) in before.iter().enumerate() {
            if new_for_old[old_index].is_some() {
                continue;
            }
            if after.get(old_index).is_some() && !used_new[old_index] {
                new_for_old[old_index] = Some(old_index);
                used_new[old_index] = true;
            }
        }
    }

    // Remove fields the new schema no longer declares.
    for (old_index, old) in before.iter().enumerate() {
        if new_for_old[old_index].is_none() && table.remove(&old.name).is_some() {
            changed = true;
        }
    }
    // Rename field keys, then recurse into matching struct/list fields.
    for (old_index, old) in before.iter().enumerate() {
        let Some(new_index) = new_for_old[old_index] else {
            continue;
        };
        let new = &after[new_index];
        if old.name != new.name
            && let Some(value) = table.remove(&old.name)
        {
            table.insert(new.name.clone(), value);
            changed = true;
        }
        let Some(value) = table.get_mut(&new.name) else {
            continue;
        };
        changed |= migrate_nested_value(value, &old.ty, &new.ty, after_schema, infer_renames);
    }
    // Add new fields.
    for (new_index, new) in after.iter().enumerate() {
        if used_new[new_index] {
            continue;
        }
        table.insert(new.name.clone(), toml_default_for_field(new, after_schema));
        changed = true;
    }
    changed
}

fn migrate_nested_value(
    value: &mut TomlValue,
    old_ty: &FieldType,
    new_ty: &FieldType,
    after_schema: &Schema,
    infer_renames: bool,
) -> bool {
    match (old_ty, new_ty, value) {
        (FieldType::Struct(old_fields), FieldType::Struct(new_fields), TomlValue::Table(table)) => {
            migrate_stored_fields(table, old_fields, new_fields, after_schema, infer_renames)
        }
        (
            FieldType::List { item: old_item, .. },
            FieldType::List { item: new_item, .. },
            TomlValue::Array(values),
        ) => {
            let mut changed = false;
            for value in values.iter_mut() {
                changed |=
                    migrate_nested_value(value, old_item, new_item, after_schema, infer_renames);
            }
            changed
        }
        _ => false,
    }
}

fn enum_label_renames(before: &Schema, after: &Schema) -> BTreeMap<(String, String), String> {
    let mut renames = BTreeMap::new();
    for (enum_name, old_def) in &before.enums {
        let Some(new_def) = after.enums.get(enum_name) else {
            continue;
        };
        collect_enum_renames(enum_name, old_def, new_def, &mut renames);
    }
    renames
}

fn collect_enum_renames(
    enum_name: &str,
    old_def: &EnumDef,
    new_def: &EnumDef,
    renames: &mut BTreeMap<(String, String), String>,
) {
    for (old_label, old_value) in &old_def.values {
        if new_def.values.contains_key(old_label) {
            continue;
        }
        let candidates: Vec<&String> = new_def
            .values
            .iter()
            .filter(|(new_label, new_value)| {
                *new_value == old_value && !old_def.values.contains_key(*new_label)
            })
            .map(|(label, _)| label)
            .collect();
        if let [new_label] = candidates.as_slice() {
            renames.insert(
                (enum_name.to_owned(), old_label.clone()),
                (*new_label).clone(),
            );
        }
    }
}

fn rewrite_enum_labels(
    table: &mut toml::Table,
    fields: &[Field],
    renames: &BTreeMap<(String, String), String>,
) -> bool {
    let mut changed = false;
    for field in fields {
        if let Some(value) = table.get_mut(&field.name) {
            changed |= rewrite_enum_value(value, &field.ty, renames);
        }
    }
    changed
}

fn rewrite_enum_value(
    value: &mut TomlValue,
    ty: &FieldType,
    renames: &BTreeMap<(String, String), String>,
) -> bool {
    match (ty, value) {
        (FieldType::Enum { name }, TomlValue::String(label)) => {
            if let Some(new_label) = renames.get(&(name.clone(), label.clone())) {
                *label = new_label.clone();
                true
            } else {
                false
            }
        }
        (FieldType::Struct(fields), TomlValue::Table(table)) => {
            rewrite_enum_labels(table, fields, renames)
        }
        (FieldType::List { item, .. }, TomlValue::Array(values)) => {
            let mut changed = false;
            for value in values.iter_mut() {
                changed |= rewrite_enum_value(value, item, renames);
            }
            changed
        }
        _ => false,
    }
}
