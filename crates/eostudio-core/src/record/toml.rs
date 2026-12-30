//! Canonical record TOML: stable, diff-friendly serialisation driven by a schema.
//!
//! # Format
//!
//! Top-level fields are written in schema order, one `name = value` per line.
//! All fields are written, including `reserved` ones. Enums are written as
//! their variant name (or as an integer when the value is not in the enum
//! table). References are `""` for no reference, a quoted key for a resolved
//! reference, or an integer for a dangling id. Lists of structs are arrays of
//! inline tables with one element per line; other lists stay inline. Attached
//! tables (schemas whose `attach_to` names this table) follow as `[<table>]`
//! sections; an attached record omits its owner field because the containing
//! record supplies it. Load with [`record_from_toml_with_owner`] to fill that
//! field from the owning record's key; the standalone record form still writes
//! and reads the owner field normally.
//!
//! The emitter is hand-written so the layout is byte-stable; every emitted
//! document is still valid TOML and is parsed with the `toml` crate on load.

use std::fmt;

use ::toml::Value as TomlValue;

use crate::keys::Key;
use crate::schema::{DefaultValue, Field, FieldRef, FieldType, Role, Schema};

use super::refs::target_table;
use super::value::{Record, RefValue, Value};

/// The attached records loaded from a record TOML document, grouped by table.
pub type AttachedRecords = Vec<(String, Vec<Record>)>;

/// The result of loading a record and its attached tables.
pub type LoadedRecord = (Record, AttachedRecords);

/// The result of loading a record with its non-fatal warnings.
pub type LoadedRecordWithWarnings = (Record, AttachedRecords, Vec<RecordTomlWarning>);

/// A validation error loading canonical record TOML.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordTomlError {
    pub line: Option<u32>,
    pub column: Option<u32>,
    pub path: String,
    pub kind: RecordTomlErrorKind,
}

impl RecordTomlError {
    /// The 1-based line number when it could be determined.
    pub fn line(&self) -> Option<u32> {
        self.line
    }

    /// The 1-based column number when it could be determined.
    pub fn column(&self) -> Option<u32> {
        self.column
    }

    /// The field path, e.g. `trades[0].item_id`.
    pub fn path(&self) -> &str {
        &self.path
    }
}

impl fmt::Display for RecordTomlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let (Some(line), Some(column)) = (self.line, self.column) {
            write!(f, "line {line}, column {column}: ")?;
        }
        write!(f, "{}", self.kind)?;
        if !self.path.is_empty() {
            write!(f, " (at {})", self.path)?;
        }
        Ok(())
    }
}

impl std::error::Error for RecordTomlError {}

/// The kind of validation error in a record TOML document.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RecordTomlErrorKind {
    #[error("TOML parse error: {message}")]
    Toml { message: String },
    #[error("unknown field `{field}`")]
    UnknownField { field: String },
    #[error("expected {expected}, found {found}")]
    WrongType { expected: String, found: String },
    #[error("value {value} outside {min}..={max}")]
    OutOfRange { value: i64, min: i64, max: i64 },
    #[error("`{name}` is not a value of enum `{enum_name}`")]
    UnknownEnumName { name: String, enum_name: String },
    #[error("invalid reference key: {message}")]
    InvalidKey { message: String },
    #[error("list has {length} item(s), outside {min}..={max}")]
    ListLength { length: usize, min: u32, max: u32 },
    #[error("invalid value: {message}")]
    InvalidValue { message: String },
}

/// A warning raised while loading a record; the field was filled with its schema default.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordTomlWarning {
    pub path: String,
    pub kind: RecordTomlWarningKind,
}

impl fmt::Display for RecordTomlWarning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.kind)?;
        if !self.path.is_empty() {
            write!(f, " (at {})", self.path)?;
        }
        Ok(())
    }
}

/// The kind of non-fatal warning raised while loading record TOML.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RecordTomlWarningKind {
    #[error("missing field `{field}`; using the schema default")]
    MissingField { field: String },
}

/// Returns the field of an attached schema that links it to its owning record.
///
/// This is the attachment's declared `owner_field`, falling back to a field
/// with the `owner` role.
pub fn owner_field_name(schema: &Schema) -> Option<&str> {
    if let Some(attachment) = &schema.attach_to {
        return Some(attachment.owner_field.as_str());
    }
    schema
        .fields
        .iter()
        .find(|field| field.role(&Role::Owner))
        .map(|field| field.name.as_str())
}

/// Serialises one record and its attached records to canonical TOML.
pub fn record_to_toml(
    schema: &Schema,
    record: &Record,
    attached: &[(&Schema, &[Record])],
) -> String {
    let mut out = String::new();
    emit_record_lines(&mut out, &schema.fields, schema, record, "", None);
    for (attached_schema, records) in attached {
        if records.is_empty() {
            continue;
        }
        let skip = owner_field_name(attached_schema);
        for attached_record in *records {
            if !out.is_empty() {
                out.push('\n');
            }
            if records.len() == 1 {
                out.push_str(&format!("[{}]\n", emit_key(&attached_schema.table)));
            } else {
                out.push_str(&format!("[[{}]]\n", emit_key(&attached_schema.table)));
            }
            emit_record_lines(
                &mut out,
                &attached_schema.fields,
                attached_schema,
                attached_record,
                "",
                skip,
            );
        }
    }
    out
}

/// Converts a raw decoded record to a TOML table for manifest pub metadata
/// (the trailing `eof` record that is kept out of the project model).
pub fn record_to_toml_table(record: &Record) -> ::toml::Table {
    let mut table = ::toml::Table::new();
    for (name, value) in record {
        if let Some(value) = value_to_toml(value) {
            table.insert(name.clone(), value);
        }
    }
    table
}

fn value_to_toml(value: &Value) -> Option<TomlValue> {
    match value {
        Value::Int(number) => Some(TomlValue::Integer(*number)),
        Value::Str(text) => Some(TomlValue::String(text.clone())),
        Value::Bool(flag) => Some(TomlValue::Boolean(*flag)),
        Value::Enum(variant) => Some(TomlValue::String(variant.clone())),
        Value::List(values) => Some(TomlValue::Array(
            values.iter().filter_map(value_to_toml).collect(),
        )),
        Value::Struct(record) => Some(TomlValue::Table(record_to_toml_table(record))),
        Value::Ref(RefValue::None) => Some(TomlValue::Integer(0)),
        Value::Ref(RefValue::Dangling(id)) => Some(TomlValue::Integer(i64::from(*id))),
        Value::Ref(RefValue::Key(_)) => None,
    }
}

/// Converts a manifest TOML table back to a raw decoded record using the
/// schema's field types (so enum strings and numeric reference ids recover
/// the exact values the codec encodes).
pub fn record_from_toml_table(table: &::toml::Table, schema: &Schema) -> Result<Record, String> {
    record_from_toml_table_fields(table, &schema.fields, schema, "")
}

fn record_from_toml_table_fields(
    table: &::toml::Table,
    fields: &[Field],
    schema: &Schema,
    prefix: &str,
) -> Result<Record, String> {
    let mut record = Record::new();
    for field in fields {
        let path = join_path(prefix, &field.name);
        let Some(raw) = table.get(&field.name) else {
            return Err(format!("missing field `{path}`"));
        };
        let value = toml_to_typed_value(raw, &field.ty, schema, &path)?;
        record.insert(field.name.clone(), value);
    }
    Ok(record)
}

fn toml_to_typed_value(
    raw: &TomlValue,
    ty: &FieldType,
    schema: &Schema,
    path: &str,
) -> Result<Value, String> {
    match ty {
        FieldType::Int { .. } => raw
            .as_integer()
            .map(Value::Int)
            .ok_or_else(|| format!("field `{path}` expected an integer")),
        FieldType::String { .. } => raw
            .as_str()
            .map(|text| Value::Str(text.to_owned()))
            .ok_or_else(|| format!("field `{path}` expected a string")),
        FieldType::Bool => raw
            .as_bool()
            .map(Value::Bool)
            .ok_or_else(|| format!("field `{path}` expected a boolean")),
        FieldType::Enum { name } => match raw {
            TomlValue::String(variant) => Ok(Value::Enum(variant.clone())),
            TomlValue::Integer(number) => schema
                .enum_def(name)
                .and_then(|definition| definition.variant(*number))
                .map(|variant| Value::Enum(variant.to_owned()))
                .ok_or_else(|| format!("field `{path}` has unknown enum value {number}")),
            _ => Err(format!("field `{path}` expected an enum value")),
        },
        FieldType::List { item, .. } => {
            let values = raw
                .as_array()
                .ok_or_else(|| format!("field `{path}` expected an array"))?;
            let mut converted = Vec::with_capacity(values.len());
            for (index, value) in values.iter().enumerate() {
                let element_path = join_index(path, index);
                converted.push(toml_to_typed_value(value, item, schema, &element_path)?);
            }
            Ok(Value::List(converted))
        }
        FieldType::Struct(subfields) => {
            let table = raw
                .as_table()
                .ok_or_else(|| format!("field `{path}` expected a table"))?;
            Ok(Value::Struct(record_from_toml_table_fields(
                table, subfields, schema, path,
            )?))
        }
    }
}

/// Loads one record and its attached tables from canonical TOML.
///
/// Missing fields are filled with their schema defaults. Use
/// [`record_from_toml_with_owner`] when the record has attached sections, so
/// their omitted owner field can be filled from the owning record's key, and
/// [`record_from_toml_with_warnings`] to receive missing-field warnings.
pub fn record_from_toml(
    schema: &Schema,
    text: &str,
    attached_schemas: &[&Schema],
) -> Result<LoadedRecord, RecordTomlError> {
    let (record, attached, _warnings) =
        record_from_toml_with_warnings(schema, text, attached_schemas)?;
    Ok((record, attached))
}

/// Like [`record_from_toml`], filling attached records' owner field from the
/// owning record's key.
pub fn record_from_toml_with_owner(
    schema: &Schema,
    owner_key: &Key,
    text: &str,
    attached_schemas: &[&Schema],
) -> Result<LoadedRecord, RecordTomlError> {
    let (record, attached, _warnings) =
        record_from_toml_inner(schema, Some(owner_key), text, attached_schemas)?;
    Ok((record, attached))
}

/// Like [`record_from_toml`], also returning warnings for missing fields.
pub fn record_from_toml_with_warnings(
    schema: &Schema,
    text: &str,
    attached_schemas: &[&Schema],
) -> Result<LoadedRecordWithWarnings, RecordTomlError> {
    record_from_toml_inner(schema, None, text, attached_schemas)
}

/// Like [`record_from_toml_with_owner`], also returning warnings for missing fields.
pub fn record_from_toml_with_owner_and_warnings(
    schema: &Schema,
    owner_key: &Key,
    text: &str,
    attached_schemas: &[&Schema],
) -> Result<LoadedRecordWithWarnings, RecordTomlError> {
    record_from_toml_inner(schema, Some(owner_key), text, attached_schemas)
}

fn record_from_toml_inner(
    schema: &Schema,
    owner_key: Option<&Key>,
    text: &str,
    attached_schemas: &[&Schema],
) -> Result<LoadedRecordWithWarnings, RecordTomlError> {
    let root: ::toml::Table = ::toml::from_str(text).map_err(|error| {
        let (line, column) = error
            .span()
            .map(|span| location(text, span.start))
            .map(|(line, column)| (Some(line), Some(column)))
            .unwrap_or((None, None));
        RecordTomlError {
            line,
            column,
            path: String::new(),
            kind: RecordTomlErrorKind::Toml {
                message: error.message().to_owned(),
            },
        }
    })?;

    let mut warnings = Vec::new();
    let mut allowed: Vec<&str> = schema
        .fields
        .iter()
        .map(|field| field.name.as_str())
        .collect();
    for attached_schema in attached_schemas {
        allowed.push(attached_schema.table.as_str());
    }
    for key in root.keys() {
        if !allowed.iter().any(|name| name == key) {
            return Err(error_at(
                text,
                None,
                key,
                key.clone(),
                RecordTomlErrorKind::UnknownField { field: key.clone() },
            ));
        }
    }

    let mut record_table = root.clone();
    for attached_schema in attached_schemas {
        record_table.remove(&attached_schema.table);
    }
    let record = parse_record(
        &schema.fields,
        schema,
        &record_table,
        text,
        None,
        "",
        &mut warnings,
        None,
    )?;

    let mut attached_out = Vec::new();
    for attached_schema in attached_schemas {
        let Some(raw) = root.get(&attached_schema.table) else {
            continue;
        };
        let prefix = format!("{}.", attached_schema.table);
        let owner_field = owner_field_name(attached_schema).map(str::to_owned);
        let owner_value = owner_field.as_deref().map(|name| {
            let field = attached_schema
                .fields
                .iter()
                .find(|field| field.name == name);
            let value = if field.is_some_and(|field| field.reference.is_some()) {
                match owner_key {
                    Some(key) => Value::Ref(RefValue::Key(key.clone())),
                    None => Value::Ref(RefValue::None),
                }
            } else {
                Value::Int(0)
            };
            (name.to_owned(), value)
        });
        let records = match raw {
            TomlValue::Table(table) => {
                let (table, supplied) = attached_table(
                    table,
                    owner_key,
                    owner_field.as_deref(),
                    owner_value.as_ref(),
                );
                vec![parse_record(
                    &attached_schema.fields,
                    attached_schema,
                    &table,
                    text,
                    Some(&attached_schema.table),
                    &prefix,
                    &mut warnings,
                    supplied
                        .as_ref()
                        .map(|(name, value)| (name.as_str(), value.clone())),
                )?]
            }
            TomlValue::Array(values) => {
                let mut out = Vec::with_capacity(values.len());
                for (index, value) in values.iter().enumerate() {
                    let TomlValue::Table(table) = value else {
                        return Err(error_at(
                            text,
                            Some(&attached_schema.table),
                            &attached_schema.table,
                            format!("{}{index}", attached_schema.table),
                            RecordTomlErrorKind::WrongType {
                                expected: "table".to_owned(),
                                found: value.type_str().to_owned(),
                            },
                        ));
                    };
                    let (table, supplied) = attached_table(
                        table,
                        owner_key,
                        owner_field.as_deref(),
                        owner_value.as_ref(),
                    );
                    out.push(parse_record(
                        &attached_schema.fields,
                        attached_schema,
                        &table,
                        text,
                        Some(&attached_schema.table),
                        &format!("{}[{index}].", attached_schema.table),
                        &mut warnings,
                        supplied
                            .as_ref()
                            .map(|(name, value)| (name.as_str(), value.clone())),
                    )?);
                }
                out
            }
            other => {
                return Err(error_at(
                    text,
                    None,
                    &attached_schema.table,
                    attached_schema.table.clone(),
                    RecordTomlErrorKind::WrongType {
                        expected: "table or array of tables".to_owned(),
                        found: other.type_str().to_owned(),
                    },
                ));
            }
        };
        attached_out.push((attached_schema.table.clone(), records));
    }

    Ok((record, attached_out, warnings))
}

fn attached_table(
    table: &::toml::Table,
    owner_key: Option<&Key>,
    owner_field: Option<&str>,
    owner_value: Option<&(String, Value)>,
) -> (::toml::Table, Option<(String, Value)>) {
    let Some(field_name) = owner_field else {
        return (table.clone(), None);
    };
    if owner_key.is_some() {
        let mut table = table.clone();
        table.remove(field_name);
        return (table, owner_value.cloned());
    }
    if table.contains_key(field_name) {
        return (table.clone(), None);
    }
    let supplied = owner_value.cloned();
    let mut table = table.clone();
    table.remove(field_name);
    (table, supplied)
}

fn join_path(prefix: &str, name: &str) -> String {
    if prefix.is_empty() {
        name.to_owned()
    } else {
        format!("{prefix}{name}")
    }
}

fn join_index(prefix: &str, index: usize) -> String {
    format!("{prefix}[{index}]")
}

fn location(source: &str, offset: usize) -> (u32, u32) {
    let offset = offset.min(source.len());
    let mut line = 1_u32;
    let mut line_start = 0_usize;
    for (index, byte) in source.as_bytes()[..offset].iter().enumerate() {
        if *byte == b'\n' {
            line += 1;
            line_start = index + 1;
        }
    }
    let column = source[line_start..offset].chars().count() as u32 + 1;
    (line, column)
}

/// Finds a key's byte offset in `source`, preferring a matching section.
fn find_key_offset(source: &str, section: Option<&str>, key: &str) -> Option<usize> {
    let mut offset = 0usize;
    let mut current_section: Option<String> = None;
    let mut fallback = None;
    for line in source.split_inclusive('\n') {
        let trimmed = line.trim_start();
        if trimmed.starts_with('[') {
            let inner = trimmed.trim_start_matches('[');
            let end = inner.find(']').unwrap_or(inner.len());
            current_section = Some(inner[..end].trim().to_owned());
        }
        if let Some(start) = find_key_in_line(line, key) {
            let absolute = offset + start;
            if section_matches(current_section.as_deref(), section) {
                return Some(absolute);
            }
            if fallback.is_none() {
                fallback = Some(absolute);
            }
        }
        offset += line.len();
    }
    fallback
}

fn section_matches(current: Option<&str>, wanted: Option<&str>) -> bool {
    match (current, wanted) {
        (None, None) => true,
        (Some(current), Some(wanted)) => current == wanted,
        _ => false,
    }
}

fn find_key_in_line(line: &str, key: &str) -> Option<usize> {
    let mut search_from = 0usize;
    while let Some(relative) = line[search_from..].find(key) {
        let start = search_from + relative;
        let end = start + key.len();
        let before_ok = start == 0 || !line[..start].chars().next_back().is_some_and(is_key_char);
        let after = &line[end..];
        let trimmed = after.trim_start();
        let after_ok = trimmed.starts_with('=') || trimmed.starts_with('.');
        if before_ok && after_ok {
            return Some(start);
        }
        search_from = end;
    }
    None
}

fn is_key_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || ch == '_' || ch == '-'
}

fn last_path_key(path: &str) -> &str {
    let without_index = path.rsplit_once('.').map_or(path, |(_, tail)| tail);
    without_index
        .split_once('[')
        .map_or(without_index, |(head, _)| head)
}

fn error_at(
    source: &str,
    section: Option<&str>,
    field_name: &str,
    path: String,
    kind: RecordTomlErrorKind,
) -> RecordTomlError {
    let key = if field_name.is_empty() {
        last_path_key(&path)
    } else {
        field_name
    };
    let offset =
        find_key_offset(source, section, key).or_else(|| find_key_offset(source, None, key));
    let (line, column) = match offset {
        Some(offset) => {
            let (line, column) = location(source, offset);
            (Some(line), Some(column))
        }
        None => (None, None),
    };
    RecordTomlError {
        line,
        column,
        path,
        kind,
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn parse_record(
    fields: &[Field],
    schema: &Schema,
    table: &::toml::Table,
    source: &str,
    section: Option<&str>,
    prefix: &str,
    warnings: &mut Vec<RecordTomlWarning>,
    supplied: Option<(&str, Value)>,
) -> Result<Record, RecordTomlError> {
    for key in table.keys() {
        if !fields.iter().any(|field| field.name == *key) {
            let path = join_path(prefix, key);
            return Err(error_at(
                source,
                section,
                key,
                path,
                RecordTomlErrorKind::UnknownField { field: key.clone() },
            ));
        }
    }

    // Canonical records spell out every stored field, so build the default
    // record lazily: only a missing field or an id-locked own-id field needs
    // it. Building it up front made every entity row in a map TOML allocate a
    // full default record (hot during project open).
    let mut defaults: Option<Record> = None;
    let mut record = Record::new();
    for field in fields {
        let path = join_path(prefix, &field.name);
        if let Some((name, value)) = &supplied
            && *name == field.name
        {
            record.insert(field.name.clone(), value.clone());
            continue;
        }
        let value = match table.get(&field.name) {
            Some(raw) => parse_field_value(
                field, fields, raw, table, schema, source, section, &path, warnings,
            )?,
            None if field.role(&Role::Id) => {
                // Own-id fields are not stored in record TOML; the id lock
                // supplies them on export.
                let defaults =
                    defaults.get_or_insert_with(|| default_record_for_fields(fields, schema));
                defaults
                    .get(&field.name)
                    .cloned()
                    .unwrap_or_else(|| base_default_for_field(field, schema))
            }
            None => {
                warnings.push(RecordTomlWarning {
                    path: path.clone(),
                    kind: RecordTomlWarningKind::MissingField {
                        field: field.name.clone(),
                    },
                });
                let defaults =
                    defaults.get_or_insert_with(|| default_record_for_fields(fields, schema));
                let base = defaults
                    .get(&field.name)
                    .cloned()
                    .unwrap_or_else(|| base_default_for_field(field, schema));
                apply_field_ref_default(field, fields, schema, table, base)
            }
        };
        record.insert(field.name.clone(), value);
    }
    Ok(record)
}

#[allow(clippy::too_many_arguments)]
fn parse_field_value(
    field: &Field,
    fields: &[Field],
    raw: &TomlValue,
    scope_table: &::toml::Table,
    schema: &Schema,
    source: &str,
    section: Option<&str>,
    path: &str,
    warnings: &mut Vec<RecordTomlWarning>,
) -> Result<Value, RecordTomlError> {
    if field.reference.is_some() {
        let target = reference_target_from_raw(field, fields, schema, scope_table);
        if let Some(table) = target {
            return parse_ref_value(&field.ty, raw, &table, schema, source, section, path);
        }
        return parse_int_value(field, raw, schema, source, section, path);
    }
    parse_type_value(
        &field.ty,
        field.element_reference.as_ref(),
        raw,
        schema,
        source,
        section,
        path,
        warnings,
    )
}

fn parse_ref_value(
    ty: &FieldType,
    raw: &TomlValue,
    _table: &str,
    schema: &Schema,
    source: &str,
    section: Option<&str>,
    path: &str,
) -> Result<Value, RecordTomlError> {
    match raw {
        TomlValue::String(text) => {
            if text.is_empty() {
                Ok(Value::Ref(RefValue::None))
            } else {
                match Key::new(text.clone()) {
                    Ok(key) => Ok(Value::Ref(RefValue::Key(key))),
                    Err(error) => Err(error_at(
                        source,
                        section,
                        last_path_key(path),
                        path.to_owned(),
                        RecordTomlErrorKind::InvalidKey {
                            message: error.to_string(),
                        },
                    )),
                }
            }
        }
        TomlValue::Integer(number) => {
            if *number == 0 {
                Ok(Value::Ref(RefValue::None))
            } else {
                if let FieldType::Int { min, max } = ty
                    && (*number < *min || *number > *max)
                {
                    let (storage_min, storage_max) =
                        schema.int_storage_capacity(path).unwrap_or((*min, *max));
                    if *number < storage_min || *number > storage_max {
                        return Err(error_at(
                            source,
                            section,
                            last_path_key(path),
                            path.to_owned(),
                            RecordTomlErrorKind::OutOfRange {
                                value: *number,
                                min: storage_min,
                                max: storage_max,
                            },
                        ));
                    }
                }
                match u32::try_from(*number) {
                    Ok(id) => Ok(Value::Ref(RefValue::Dangling(id))),
                    Err(_) => Err(error_at(
                        source,
                        section,
                        last_path_key(path),
                        path.to_owned(),
                        RecordTomlErrorKind::InvalidValue {
                            message: format!("reference id {number} does not fit u32"),
                        },
                    )),
                }
            }
        }
        other => Err(error_at(
            source,
            section,
            last_path_key(path),
            path.to_owned(),
            RecordTomlErrorKind::WrongType {
                expected: "reference (string key or integer id)".to_owned(),
                found: other.type_str().to_owned(),
            },
        )),
    }
}

fn parse_int_value(
    field: &Field,
    raw: &TomlValue,
    schema: &Schema,
    source: &str,
    section: Option<&str>,
    path: &str,
) -> Result<Value, RecordTomlError> {
    let TomlValue::Integer(number) = raw else {
        return Err(error_at(
            source,
            section,
            last_path_key(path),
            path.to_owned(),
            RecordTomlErrorKind::WrongType {
                expected: "integer".to_owned(),
                found: raw.type_str().to_owned(),
            },
        ));
    };
    if let FieldType::Int { min, max } = &field.ty
        && (*number < *min || *number > *max)
    {
        let (storage_min, storage_max) = schema.int_storage_capacity(path).unwrap_or((*min, *max));
        if *number < storage_min || *number > storage_max {
            return Err(error_at(
                source,
                section,
                last_path_key(path),
                path.to_owned(),
                RecordTomlErrorKind::OutOfRange {
                    value: *number,
                    min: storage_min,
                    max: storage_max,
                },
            ));
        }
    }
    Ok(Value::Int(*number))
}

#[allow(clippy::too_many_arguments)]
fn parse_type_value(
    ty: &FieldType,
    element_reference: Option<&FieldRef>,
    raw: &TomlValue,
    schema: &Schema,
    source: &str,
    section: Option<&str>,
    path: &str,
    warnings: &mut Vec<RecordTomlWarning>,
) -> Result<Value, RecordTomlError> {
    match ty {
        FieldType::Int { min, max } => {
            let TomlValue::Integer(number) = raw else {
                return Err(wrong_type(raw, "integer", source, section, path));
            };
            if *number < *min || *number > *max {
                let (storage_min, storage_max) =
                    schema.int_storage_capacity(path).unwrap_or((*min, *max));
                if *number < storage_min || *number > storage_max {
                    return Err(error_at(
                        source,
                        section,
                        last_path_key(path),
                        path.to_owned(),
                        RecordTomlErrorKind::OutOfRange {
                            value: *number,
                            min: storage_min,
                            max: storage_max,
                        },
                    ));
                }
            }
            Ok(Value::Int(*number))
        }
        FieldType::String { .. } => {
            let TomlValue::String(text) = raw else {
                return Err(wrong_type(raw, "string", source, section, path));
            };
            Ok(Value::Str(text.clone()))
        }
        FieldType::Bool => {
            let TomlValue::Boolean(flag) = raw else {
                return Err(wrong_type(raw, "boolean", source, section, path));
            };
            Ok(Value::Bool(*flag))
        }
        FieldType::Enum { name } => {
            let definition = schema.enum_def(name).ok_or_else(|| {
                error_at(
                    source,
                    section,
                    last_path_key(path),
                    path.to_owned(),
                    RecordTomlErrorKind::InvalidValue {
                        message: format!("unknown enum `{name}`"),
                    },
                )
            })?;
            match raw {
                TomlValue::String(text) => {
                    if definition.value(text).is_some() {
                        Ok(Value::Enum(text.clone()))
                    } else {
                        Err(error_at(
                            source,
                            section,
                            last_path_key(path),
                            path.to_owned(),
                            RecordTomlErrorKind::UnknownEnumName {
                                name: text.clone(),
                                enum_name: name.clone(),
                            },
                        ))
                    }
                }
                TomlValue::Integer(number) => match definition.variant(*number) {
                    Some(variant) => Ok(Value::Enum(variant.to_owned())),
                    None => Ok(Value::Int(*number)),
                },
                other => Err(wrong_type(
                    other,
                    "enum variant name or integer",
                    source,
                    section,
                    path,
                )),
            }
        }
        FieldType::List {
            item,
            min_items,
            max_items,
        } => {
            let TomlValue::Array(values) = raw else {
                return Err(wrong_type(raw, "array", source, section, path));
            };
            if values.len() < *min_items as usize || values.len() > *max_items as usize {
                return Err(error_at(
                    source,
                    section,
                    last_path_key(path),
                    path.to_owned(),
                    RecordTomlErrorKind::ListLength {
                        length: values.len(),
                        min: *min_items,
                        max: *max_items,
                    },
                ));
            }
            let mut out = Vec::with_capacity(values.len());
            for (index, value) in values.iter().enumerate() {
                let element_path = join_index(path, index);
                let parsed = if let Some(FieldRef::Table(table)) = element_reference
                    && matches!(item.as_ref(), FieldType::Int { .. })
                {
                    parse_ref_value(item, value, table, schema, source, section, &element_path)?
                } else {
                    parse_type_value(
                        item,
                        None,
                        value,
                        schema,
                        source,
                        section,
                        &element_path,
                        warnings,
                    )?
                };
                out.push(parsed);
            }
            Ok(Value::List(out))
        }
        FieldType::Struct(subfields) => {
            let TomlValue::Table(table) = raw else {
                return Err(wrong_type(raw, "table", source, section, path));
            };
            let prefix = format!("{path}.");
            Ok(Value::Struct(parse_record(
                subfields, schema, table, source, section, &prefix, warnings, None,
            )?))
        }
    }
}

fn wrong_type(
    raw: &TomlValue,
    expected: &str,
    source: &str,
    section: Option<&str>,
    path: &str,
) -> RecordTomlError {
    error_at(
        source,
        section,
        last_path_key(path),
        path.to_owned(),
        RecordTomlErrorKind::WrongType {
            expected: expected.to_owned(),
            found: raw.type_str().to_owned(),
        },
    )
}

fn reference_target_from_raw(
    field: &Field,
    fields: &[Field],
    schema: &Schema,
    table: &::toml::Table,
) -> Option<String> {
    match field.reference.as_ref()? {
        FieldRef::Table(target) => Some(target.clone()),
        FieldRef::Polymorphic { by, map } => {
            let by_field = fields.iter().find(|candidate| candidate.name == *by)?;
            let FieldType::Enum { name: enum_name } = &by_field.ty else {
                return None;
            };
            let definition = schema.enum_def(enum_name)?;
            let variant = match table.get(by) {
                Some(TomlValue::String(text)) if definition.value(text).is_some() => text.clone(),
                Some(TomlValue::Integer(number)) => definition.variant(*number)?.to_owned(),
                None => definition.values.keys().next()?.clone(),
                _ => return None,
            };
            map.get(&variant).cloned()
        }
    }
}

fn apply_field_ref_default(
    field: &Field,
    fields: &[Field],
    schema: &Schema,
    table: &::toml::Table,
    value: Value,
) -> Value {
    if field.reference.is_none() {
        return value;
    }
    match reference_target_from_raw(field, fields, schema, table) {
        Some(_) => match value {
            Value::Int(id) => {
                if id == 0 {
                    Value::Ref(RefValue::None)
                } else if let Ok(id) = u32::try_from(id) {
                    Value::Ref(RefValue::Dangling(id))
                } else {
                    Value::Int(id)
                }
            }
            other => other,
        },
        None => match value {
            Value::Ref(RefValue::None) => Value::Int(0),
            Value::Ref(RefValue::Dangling(id)) => Value::Int(i64::from(id)),
            other => other,
        },
    }
}

fn apply_field_ref_default_in_record(
    field: &Field,
    fields: &[Field],
    schema: &Schema,
    record: &Record,
    value: Value,
) -> Value {
    if field.reference.is_none() {
        return value;
    }
    match target_table(field, fields, schema, record) {
        Some(_) => match value {
            Value::Int(id) => {
                if id == 0 {
                    Value::Ref(RefValue::None)
                } else if let Ok(id) = u32::try_from(id) {
                    Value::Ref(RefValue::Dangling(id))
                } else {
                    Value::Int(id)
                }
            }
            other => other,
        },
        None => match value {
            Value::Ref(RefValue::None) => Value::Int(0),
            Value::Ref(RefValue::Dangling(id)) => Value::Int(i64::from(id)),
            other => other,
        },
    }
}

fn base_default_for_field(field: &Field, schema: &Schema) -> Value {
    if let Some(default) = &field.default {
        return convert_default(default);
    }
    default_for_type(&field.ty, schema)
}

/// The schema default value for one field (used for fields missing from older
/// documents, such as a newly added map header field).
pub(crate) fn field_default_value(field: &Field, schema: &Schema) -> Value {
    base_default_for_field(field, schema)
}

/// Builds the blank/default record for a schema, including default reference
/// values (`Value::Ref(RefValue::None)` for reference fields).
pub fn default_record(schema: &Schema) -> Record {
    default_record_for_fields(&schema.fields, schema)
}

pub(crate) fn default_record_for_fields(fields: &[Field], schema: &Schema) -> Record {
    let mut record = Record::new();
    for field in fields {
        record.insert(field.name.clone(), base_default_for_field(field, schema));
    }
    convert_default_record_refs(&mut record, fields, schema);
    record
}

fn convert_default_record_refs(record: &mut Record, fields: &[Field], schema: &Schema) {
    let targets: Vec<Option<String>> = fields
        .iter()
        .map(|field| {
            if field.reference.is_none() {
                None
            } else {
                let target = target_table(field, fields, schema, record).map(str::to_owned);
                Some(target.unwrap_or_default())
            }
        })
        .collect();
    for (field, target) in fields.iter().zip(targets.iter()) {
        let Some(value) = record.get(&field.name) else {
            continue;
        };
        let converted = convert_default_value_refs(
            value,
            field,
            target.as_deref().filter(|table| !table.is_empty()),
            schema,
        );
        record.insert(field.name.clone(), converted);
    }
}

fn convert_default_value_refs(
    value: &Value,
    field: &Field,
    target: Option<&str>,
    schema: &Schema,
) -> Value {
    if field.reference.is_some() && matches!(field.ty, FieldType::Int { .. }) {
        return match (target, value) {
            (Some(_), Value::Int(0)) => Value::Ref(RefValue::None),
            (Some(_), Value::Int(id)) => match u32::try_from(*id) {
                Ok(id) => Value::Ref(RefValue::Dangling(id)),
                Err(_) => Value::Int(*id),
            },
            (None, Value::Ref(RefValue::None)) => Value::Int(0),
            (None, Value::Ref(RefValue::Dangling(id))) => Value::Int(i64::from(*id)),
            _ => value.clone(),
        };
    }
    if let (FieldType::List { item, .. }, Some(FieldRef::Table(_))) =
        (&field.ty, &field.element_reference)
        && matches!(item.as_ref(), FieldType::Int { .. })
    {
        return match value {
            Value::List(values) => Value::List(
                values
                    .iter()
                    .map(|element| match element {
                        Value::Int(0) => Value::Ref(RefValue::None),
                        Value::Int(id) => match u32::try_from(*id) {
                            Ok(id) => Value::Ref(RefValue::Dangling(id)),
                            Err(_) => Value::Int(*id),
                        },
                        other => other.clone(),
                    })
                    .collect(),
            ),
            other => other.clone(),
        };
    }
    match &field.ty {
        FieldType::Struct(subfields) => match value {
            Value::Struct(inner) => {
                let mut out = inner.clone();
                convert_default_record_refs(&mut out, subfields, schema);
                Value::Struct(out)
            }
            other => other.clone(),
        },
        FieldType::List { item, .. } => match value {
            Value::List(values) => Value::List(
                values
                    .iter()
                    .map(|element| convert_default_type_refs(element, item, schema))
                    .collect(),
            ),
            other => other.clone(),
        },
        _ => value.clone(),
    }
}

fn convert_default_type_refs(value: &Value, ty: &FieldType, schema: &Schema) -> Value {
    match ty {
        FieldType::Struct(subfields) => match value {
            Value::Struct(inner) => {
                let mut out = inner.clone();
                convert_default_record_refs(&mut out, subfields, schema);
                Value::Struct(out)
            }
            other => other.clone(),
        },
        FieldType::List { item, .. } => match value {
            Value::List(values) => Value::List(
                values
                    .iter()
                    .map(|element| convert_default_type_refs(element, item, schema))
                    .collect(),
            ),
            other => other.clone(),
        },
        _ => value.clone(),
    }
}

fn convert_default(default: &DefaultValue) -> Value {
    match default {
        DefaultValue::Int(value) => Value::Int(*value),
        DefaultValue::String(value) => Value::Str(value.clone()),
        DefaultValue::Bool(value) => Value::Bool(*value),
        DefaultValue::Enum(value) => Value::Enum(value.clone()),
        DefaultValue::List(values) => Value::List(values.iter().map(convert_default).collect()),
        DefaultValue::Struct(fields) => {
            let mut record = Record::new();
            for (name, value) in fields {
                record.insert(name.clone(), convert_default(value));
            }
            Value::Struct(record)
        }
    }
}

/// The default value for a bare field type (used when inserting list rows).
pub(crate) fn type_default(ty: &FieldType, schema: &Schema) -> Value {
    default_for_type(ty, schema)
}

fn default_for_type(ty: &FieldType, schema: &Schema) -> Value {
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
            let variant = schema
                .enum_def(name)
                .and_then(|definition| definition.values.keys().next().cloned())
                .unwrap_or_default();
            Value::Enum(variant)
        }
        FieldType::List {
            item,
            min_items,
            max_items,
        } => {
            let count = (*min_items).min(*max_items);
            let mut values = Vec::with_capacity(count as usize);
            for _ in 0..count {
                values.push(default_for_type(item, schema));
            }
            Value::List(values)
        }
        FieldType::Struct(fields) => Value::Struct(default_record_for_fields(fields, schema)),
    }
}

// ---------------------------------------------------------------------------
// Emitter
// ---------------------------------------------------------------------------

fn emit_record_lines(
    out: &mut String,
    fields: &[Field],
    schema: &Schema,
    record: &Record,
    indent: &str,
    skip: Option<&str>,
) {
    let defaults = default_record_for_fields(fields, schema);
    for field in fields {
        if skip == Some(field.name.as_str()) || field.role(&Role::Id) {
            continue;
        }
        let owned;
        let value = match record.get(&field.name) {
            Some(value) => value,
            None => {
                let base = defaults
                    .get(&field.name)
                    .cloned()
                    .unwrap_or_else(|| base_default_for_field(field, schema));
                owned = apply_field_ref_default_in_record(field, fields, schema, record, base);
                &owned
            }
        };
        out.push_str(indent);
        out.push_str(&emit_key(&field.name));
        out.push_str(" = ");
        emit_field_value(out, field, value, schema, indent);
        out.push('\n');
    }
}

fn emit_field_value(out: &mut String, field: &Field, value: &Value, schema: &Schema, indent: &str) {
    if let Value::Ref(reference) = value {
        emit_ref(out, reference);
        return;
    }
    if field.reference.is_some() && matches!(field.ty, FieldType::Int { .. }) {
        match value {
            Value::Int(number) => out.push_str(&number.to_string()),
            other => emit_type_value(out, &field.ty, other, schema, true),
        }
        return;
    }
    emit_typed_field_value(out, field, value, schema, indent);
}

fn emit_typed_field_value(
    out: &mut String,
    field: &Field,
    value: &Value,
    schema: &Schema,
    indent: &str,
) {
    match &field.ty {
        FieldType::List { item, .. } => {
            if let Value::List(values) = value {
                if values.is_empty() {
                    out.push_str("[]");
                    return;
                }
                if matches!(item.as_ref(), FieldType::Struct(_)) {
                    out.push_str("[\n");
                    for element in values {
                        out.push_str(indent);
                        out.push_str("  ");
                        emit_type_value(out, item, element, schema, true);
                        out.push_str(",\n");
                    }
                    out.push_str(indent);
                    out.push(']');
                    return;
                }
            }
            emit_type_value(out, &field.ty, value, schema, true);
        }
        _ => emit_type_value(out, &field.ty, value, schema, true),
    }
}

pub(crate) fn emit_typed_value(out: &mut String, ty: &FieldType, value: &Value, schema: &Schema) {
    emit_type_value(out, ty, value, schema, true);
}

fn emit_type_value(
    out: &mut String,
    ty: &FieldType,
    value: &Value,
    schema: &Schema,
    _inline: bool,
) {
    match ty {
        FieldType::Int { .. } => match value {
            Value::Int(number) => out.push_str(&number.to_string()),
            Value::Ref(reference) => emit_ref(out, reference),
            other => emit_scalar_fallback(out, other),
        },
        FieldType::String { .. } => match value {
            Value::Str(text) => emit_string(out, text),
            other => emit_scalar_fallback(out, other),
        },
        FieldType::Bool => match value {
            Value::Bool(flag) => out.push_str(if *flag { "true" } else { "false" }),
            other => emit_scalar_fallback(out, other),
        },
        FieldType::Enum { name } => match value {
            Value::Enum(variant) => {
                let known = schema
                    .enum_def(name)
                    .is_some_and(|definition| definition.value(variant).is_some());
                if known {
                    emit_string(out, variant);
                } else if let Ok(number) = variant.parse::<i64>() {
                    out.push_str(&number.to_string());
                } else {
                    emit_string(out, variant);
                }
            }
            Value::Int(number) => out.push_str(&number.to_string()),
            other => emit_scalar_fallback(out, other),
        },
        FieldType::List { item, .. } => match value {
            Value::List(values) => {
                if values.is_empty() {
                    out.push_str("[]");
                    return;
                }
                out.push('[');
                for (index, element) in values.iter().enumerate() {
                    if index > 0 {
                        out.push_str(", ");
                    }
                    emit_type_value(out, item, element, schema, true);
                }
                out.push(']');
            }
            other => emit_scalar_fallback(out, other),
        },
        FieldType::Struct(fields) => match value {
            Value::Struct(record) => emit_inline_struct(out, fields, schema, record),
            other => emit_scalar_fallback(out, other),
        },
    }
}

fn emit_inline_struct(out: &mut String, fields: &[Field], schema: &Schema, record: &Record) {
    out.push('{');
    let defaults = default_record_for_fields(fields, schema);
    for (index, field) in fields.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        out.push(' ');
        out.push_str(&emit_key(&field.name));
        out.push_str(" = ");
        let owned;
        let value = match record.get(&field.name) {
            Some(value) => value,
            None => {
                let base = defaults
                    .get(&field.name)
                    .cloned()
                    .unwrap_or_else(|| base_default_for_field(field, schema));
                owned = apply_field_ref_default_in_record(field, fields, schema, record, base);
                &owned
            }
        };
        if let Value::Ref(reference) = value {
            emit_ref(out, reference);
        } else if field.reference.is_some() && matches!(field.ty, FieldType::Int { .. }) {
            match value {
                Value::Int(number) => out.push_str(&number.to_string()),
                other => emit_type_value(out, &field.ty, other, schema, true),
            }
        } else {
            emit_type_value(out, &field.ty, value, schema, true);
        }
    }
    if !fields.is_empty() {
        out.push(' ');
    }
    out.push('}');
}

fn emit_scalar_fallback(out: &mut String, value: &Value) {
    match value {
        Value::Int(number) => out.push_str(&number.to_string()),
        Value::Str(text) => emit_string(out, text),
        Value::Bool(flag) => out.push_str(if *flag { "true" } else { "false" }),
        Value::Enum(text) => emit_string(out, text),
        Value::Ref(reference) => emit_ref(out, reference),
        Value::List(_) | Value::Struct(_) => out.push_str("\"\""),
    }
}

pub(crate) fn emit_ref(out: &mut String, reference: &RefValue) {
    match reference {
        RefValue::None => out.push_str("\"\""),
        RefValue::Key(key) => emit_string(out, key.as_str()),
        RefValue::Dangling(id) => out.push_str(&id.to_string()),
    }
}

/// Emits a TOML basic string that round-trips any Rust string.
pub(crate) fn emit_string(out: &mut String, text: &str) {
    out.push('"');
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{0008}' => out.push_str("\\b"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\u{000C}' => out.push_str("\\f"),
            '\r' => out.push_str("\\r"),
            ch if (ch as u32) <= 0x1F || (0x7F..=0x9F).contains(&(ch as u32)) => {
                out.push_str(&format!("\\u{:04X}", ch as u32));
            }
            ch => out.push(ch),
        }
    }
    out.push('"');
}

/// Emits a TOML key, quoting it if it is not a bare key.
pub(crate) fn emit_key(name: &str) -> String {
    let bare = !name.is_empty()
        && name
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-');
    if bare {
        name.to_owned()
    } else {
        let mut out = String::new();
        emit_string(&mut out, name);
        out
    }
}
