//! Role-based field lookup and small record helpers shared by the EOSERV
//! table converters (DESIGN.md §4.8 D37; docs/milestones/M9.md "Shared
//! decisions").
//!
//! Mapping code never mentions vanilla field names: it asks the schema for
//! the field carrying a semantic [`Role`], or for a reference field targeting
//! a table. When the schema has no such field the converter records a
//! `missing-role` loss entry and carries on.

use std::collections::BTreeMap;

use eostudio_core::keys::Key;
use eostudio_core::record::{Record, RefValue, Value};
use eostudio_core::schema::{Field, FieldRef, FieldType, Role, Schema};

use crate::loss::{LossAction, LossEntry, LossReport};

/// The default value of one field, matching the core schema defaults.
pub fn default_field_value(schema: &Schema, field: &Field) -> Value {
    if let Some(default) = &field.default {
        return default_value(default);
    }
    default_type_value(schema, &field.ty)
}

fn default_value(default: &eostudio_core::schema::DefaultValue) -> Value {
    use eostudio_core::schema::DefaultValue;
    match default {
        DefaultValue::Int(value) => Value::Int(*value),
        DefaultValue::String(value) => Value::Str(value.clone()),
        DefaultValue::Bool(value) => Value::Bool(*value),
        DefaultValue::Enum(value) => Value::Enum(value.clone()),
        DefaultValue::List(values) => Value::List(values.iter().map(default_value).collect()),
        DefaultValue::Struct(fields) => {
            let mut record = Record::new();
            for (name, value) in fields {
                record.insert(name.clone(), default_value(value));
            }
            Value::Struct(record)
        }
    }
}

fn default_type_value(schema: &Schema, ty: &FieldType) -> Value {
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
        FieldType::Enum { name } => Value::Enum(
            schema
                .enum_def(name)
                .and_then(|definition| definition.values.keys().next().cloned())
                .unwrap_or_default(),
        ),
        FieldType::List {
            item,
            min_items,
            max_items,
        } => {
            let count = (*min_items).min(*max_items);
            Value::List(
                (0..count)
                    .map(|_| default_type_value(schema, item))
                    .collect(),
            )
        }
        FieldType::Struct(fields) => Value::Struct(default_struct(schema, fields)),
    }
}

/// Builds a default nested struct record (and turns reference defaults into
/// `RefValue::None` like the core record defaults).
pub fn default_struct(schema: &Schema, fields: &[Field]) -> Record {
    let mut record = Record::new();
    for field in fields {
        let mut value = default_field_value(schema, field);
        if field.reference.is_some() && matches!(field.ty, FieldType::Int { .. }) {
            value = match value {
                Value::Int(0) => Value::Ref(RefValue::None),
                Value::Int(id) if u32::try_from(id).is_ok_and(|value| value > 0) => {
                    Value::Ref(RefValue::Dangling(id as u32))
                }
                other => other,
            };
        }
        record.insert(field.name.clone(), value);
    }
    record
}

/// Finds the first field in `fields` with `role`.
pub fn find_role<'a>(fields: &'a [Field], role: &Role) -> Option<&'a Field> {
    fields.iter().find(|field| field.role(role))
}

/// Finds the first reference field in `fields` targeting `table`.
pub fn find_ref<'a>(fields: &'a [Field], table: &str) -> Option<&'a Field> {
    fields.iter().find(|field| {
        field.role(&Role::Ref)
            && matches!(&field.reference, Some(FieldRef::Table(target)) if target == table)
    })
}

/// The struct fields of a `list` of `struct` field.
pub fn list_struct_fields(field: &Field) -> Option<&[Field]> {
    match &field.ty {
        FieldType::List { item, .. } => match item.as_ref() {
            FieldType::Struct(fields) => Some(fields),
            _ => None,
        },
        _ => None,
    }
}

pub fn field_int(record: &Record, field: &Field) -> Option<i64> {
    match record.get(&field.name) {
        Some(Value::Int(value)) => Some(*value),
        Some(Value::Enum(label)) => label.parse().ok(),
        _ => None,
    }
}

pub fn field_str<'a>(record: &'a Record, field: &Field) -> Option<&'a str> {
    match record.get(&field.name) {
        Some(Value::Str(value)) => Some(value.as_str()),
        _ => None,
    }
}

pub fn field_list<'a>(record: &'a Record, field: &Field) -> Option<&'a [Value]> {
    match record.get(&field.name) {
        Some(Value::List(values)) => Some(values.as_slice()),
        _ => None,
    }
}

pub fn field_struct<'a>(record: &'a Record, field: &Field) -> Option<&'a Record> {
    match record.get(&field.name) {
        Some(Value::Struct(inner)) => Some(inner),
        _ => None,
    }
}

/// Clamps `value` to the field's declared integer range, reporting a
/// `value-clamped` normalisation when it moved.
#[allow(clippy::too_many_arguments)]
pub fn clamp_field_int(
    field: &Field,
    value: i64,
    file: &str,
    table: &str,
    record: &str,
    report: &mut LossReport,
) -> i64 {
    let FieldType::Int { min, max } = &field.ty else {
        return value;
    };
    if value < *min || value > *max {
        let clamped = value.clamp(*min, *max);
        report.push(
            LossEntry::new(
                "value-clamped",
                LossAction::Normalised,
                file,
                table,
                record,
                field.name.clone(),
                format!(
                    "value {value} is outside the schema field range {min}..={max}; {clamped} is used"
                ),
            )
            .old(value.to_string())
            .new_value(clamped.to_string()),
        );
        clamped
    } else {
        value
    }
}

pub fn set_field_int(
    record: &mut Record,
    field: &Field,
    value: i64,
    file: &str,
    table: &str,
    key: &str,
    report: &mut LossReport,
) {
    let value = clamp_field_int(field, value, file, table, key, report);
    record.insert(field.name.clone(), Value::Int(value));
}

pub fn set_field_str(record: &mut Record, field: &Field, value: &str) {
    let value = match &field.ty {
        FieldType::String { max_length } => {
            let max = *max_length as usize;
            if value.chars().count() > max {
                value.chars().take(max).collect()
            } else {
                value.to_owned()
            }
        }
        _ => value.to_owned(),
    };
    record.insert(field.name.clone(), Value::Str(value));
}

/// Records a missing schema role as a loss entry instead of panicking.
#[allow(clippy::too_many_arguments)]
pub fn missing_role(
    report: &mut LossReport,
    file: &str,
    table: &str,
    record: &str,
    role: &str,
    detail: &str,
) {
    report.push(LossEntry::new(
        "missing-role",
        LossAction::Dropped,
        file,
        table,
        record,
        format!("role:{role}"),
        detail,
    ));
}

/// Looks up a role; when absent records the missing-role loss entry.
#[allow(clippy::too_many_arguments)]
pub fn require_role<'a>(
    fields: &'a [Field],
    role: &Role,
    report: &mut LossReport,
    file: &str,
    table: &str,
    record: &str,
    detail: &str,
) -> Option<&'a Field> {
    match find_role(fields, role) {
        Some(field) => Some(field),
        None => {
            missing_role(report, file, table, record, &role.to_string(), detail);
            None
        }
    }
}

/// Looks up a reference field targeting `target`; when absent records the
/// missing-role loss entry.
#[allow(clippy::too_many_arguments)]
pub fn require_ref<'a>(
    fields: &'a [Field],
    target: &str,
    report: &mut LossReport,
    file: &str,
    table: &str,
    record: &str,
    detail: &str,
) -> Option<&'a Field> {
    match find_ref(fields, target) {
        Some(field) => Some(field),
        None => {
            missing_role(
                report,
                file,
                table,
                record,
                &format!("ref:{target}"),
                detail,
            );
            None
        }
    }
}

/// Resolves an id in `table` to a project key through the id lock.
pub fn lookup_key(lock: &eostudio_core::idlock::IdLock, table: &str, id: i64) -> Option<Key> {
    let id = u32::try_from(id).ok()?;
    if id == 0 {
        return None;
    }
    lock.table(table)
        .and_then(|table| table.key_of(id))
        .cloned()
}

/// Builds an id → key lookup closure from the project's lock for `ids_to_refs`.
pub fn lock_lookup(lock: &eostudio_core::idlock::IdLock) -> impl Fn(&str, u32) -> Option<Key> + '_ {
    move |table, id| {
        lock.table(table)
            .and_then(|table| table.key_of(id))
            .cloned()
    }
}

/// Numeric id of a record's field for export: follows the id lock for keys
/// and keeps dangling ids as their original number.
pub fn export_id(
    value: Option<&Value>,
    table: &str,
    lock_ids: &BTreeMap<(String, Key), u32>,
    fallback: &BTreeMap<(String, u32), Key>,
    _schema: &Schema,
    field: &Field,
) -> Option<i64> {
    let value = value?;
    match value {
        Value::Int(id) => Some(*id),
        Value::Enum(label) => label.parse().ok(),
        Value::Ref(RefValue::None) => Some(0),
        Value::Ref(RefValue::Dangling(id)) => Some(i64::from(*id)),
        Value::Ref(RefValue::Key(key)) => {
            if field.reference.is_none() {
                return key.as_str().parse().ok();
            }
            if let Some(id) = lock_ids.get(&(table.to_owned(), key.clone())) {
                return Some(i64::from(*id));
            }
            // Dangling/orphan keys have no numeric id.
            let _ = fallback;
            None
        }
        _ => None,
    }
}
