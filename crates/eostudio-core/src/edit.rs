//! Edit commands and the per-document undo stack (DESIGN.md §3.2, D18).
//!
//! Every user edit is a [`Command`] with a stable field path (for example
//! `drops[0].drops[2].item_id`). Applying or reverting a command mutates the
//! project in memory, keeps the [`RefIndex`] up to date incrementally and marks
//! the owning record dirty. New values are checked against the schema before
//! they are applied so the UI can refuse invalid input with a readable reason.

use std::fmt;

use thiserror::Error;

use crate::formulas::FormulaField;
pub use crate::index::FieldPath;
use crate::index::RefIndex;
use crate::keys::Key;
use crate::project::Project;
use crate::record::refs::target_table;
use crate::record::{Record, RefValue, Value};
use crate::schema::{Field, FieldType, Schema};

/// A record addressed by its table and stable key.
///
/// For an attached table edit (for example `drops` owned by an NPC) `table` and
/// `key` identify the owning normal record; the path starts with the attached
/// table name and record index, such as `drops[0].drops[2].item_id`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RecordRef {
    pub table: String,
    pub key: Key,
}

impl RecordRef {
    pub fn new(table: impl Into<String>, key: Key) -> Self {
        Self {
            table: table.into(),
            key,
        }
    }
}

impl fmt::Display for RecordRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.table, self.key)
    }
}

/// One undoable edit.
#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    /// Replace the value at `path`. `old` is stored for revert/coalescing.
    SetValue {
        target: RecordRef,
        path: FieldPath,
        old: Value,
        new: Value,
    },
    /// Insert `value` into the list at `path` at `index`.
    InsertListItem {
        target: RecordRef,
        path: FieldPath,
        index: usize,
        value: Value,
    },
    /// Remove the list element at `index`; `value` is kept for revert.
    RemoveListItem {
        target: RecordRef,
        path: FieldPath,
        index: usize,
        value: Value,
    },
    /// Move a list element from `from` to the final position `to`.
    MoveListItem {
        target: RecordRef,
        path: FieldPath,
        from: usize,
        to: usize,
    },
    /// Replace one formula expression in `formulas.toml`.
    SetFormula {
        field: FormulaField,
        old: String,
        new: String,
    },
    /// Rename a graphics library in the project manifest (`[gfx.names]`).
    SetGfxName {
        number: u32,
        old: Option<String>,
        new: Option<String>,
    },
    /// A group of commands applied in order and reverted in reverse.
    Composite(Vec<Command>),
}

impl Command {
    /// The record this command primarily belongs to.
    pub fn target(&self) -> Option<&RecordRef> {
        match self {
            Self::SetValue { target, .. }
            | Self::InsertListItem { target, .. }
            | Self::RemoveListItem { target, .. }
            | Self::MoveListItem { target, .. } => Some(target),
            Self::SetFormula { .. } => None,
            Self::SetGfxName { .. } => None,
            Self::Composite(commands) => commands.iter().find_map(Self::target),
        }
    }

    /// Validates the command against the project's schema before applying.
    pub fn validate(&self, project: &Project) -> Result<(), EditError> {
        match self {
            Self::SetValue {
                target, path, new, ..
            } => validate_value(project, target, path, new),
            Self::InsertListItem {
                target,
                path,
                index,
                value,
            } => {
                let resolved = resolve_path(project, target, path)?;
                let FieldType::List {
                    item,
                    min_items: _,
                    max_items,
                } = resolved.ty
                else {
                    return Err(EditError::NotAList {
                        path: path.to_string(),
                    });
                };
                let Value::List(items) = resolved.value else {
                    return Err(EditError::NotAList {
                        path: path.to_string(),
                    });
                };
                if *index > items.len() {
                    return Err(EditError::IndexOutOfRange {
                        index: *index,
                        len: items.len(),
                    });
                }
                let new_len = items.len() + 1;
                if new_len > *max_items as usize {
                    return Err(EditError::InvalidValue {
                        path: path.to_string(),
                        reason: format!(
                            "list is full: {new_len} item(s) exceeds the maximum of {max_items}"
                        ),
                    });
                }
                validate_type(resolved.schema, item, value, path)
            }
            Self::RemoveListItem {
                target,
                path,
                index,
                ..
            } => {
                let resolved = resolve_path(project, target, path)?;
                let FieldType::List {
                    item: _,
                    min_items,
                    max_items: _,
                } = resolved.ty
                else {
                    return Err(EditError::NotAList {
                        path: path.to_string(),
                    });
                };
                let Value::List(items) = resolved.value else {
                    return Err(EditError::NotAList {
                        path: path.to_string(),
                    });
                };
                if *index >= items.len() {
                    return Err(EditError::IndexOutOfRange {
                        index: *index,
                        len: items.len(),
                    });
                }
                let new_len = items.len() - 1;
                if new_len < *min_items as usize {
                    return Err(EditError::InvalidValue {
                        path: path.to_string(),
                        reason: format!(
                            "list needs at least {min_items} item(s); removing one leaves {new_len}"
                        ),
                    });
                }
                Ok(())
            }
            Self::MoveListItem {
                target,
                path,
                from,
                to,
            } => {
                let resolved = resolve_path(project, target, path)?;
                if !matches!(resolved.ty, FieldType::List { .. }) {
                    return Err(EditError::NotAList {
                        path: path.to_string(),
                    });
                }
                let Value::List(items) = resolved.value else {
                    return Err(EditError::NotAList {
                        path: path.to_string(),
                    });
                };
                if *from >= items.len() {
                    return Err(EditError::IndexOutOfRange {
                        index: *from,
                        len: items.len(),
                    });
                }
                if *to >= items.len() {
                    return Err(EditError::IndexOutOfRange {
                        index: *to,
                        len: items.len(),
                    });
                }
                Ok(())
            }
            Self::SetFormula { field, .. } => {
                if project.formulas.get(field).is_some() {
                    Ok(())
                } else {
                    Err(EditError::InvalidValue {
                        path: field.to_string(),
                        reason: "unknown formula".to_owned(),
                    })
                }
            }
            Self::SetGfxName { .. } => Ok(()),
            Self::Composite(commands) => {
                for command in commands {
                    command.validate(project)?;
                }
                Ok(())
            }
        }
    }

    /// Applies the command to `project`, updating `refs` incrementally.
    pub fn apply(&self, project: &mut Project, refs: &mut RefIndex) -> Result<(), EditError> {
        match self {
            Self::SetValue {
                target, path, new, ..
            } => mutate(project, refs, target, path, Mutation::Set(new)),
            Self::InsertListItem {
                target,
                path,
                index,
                value,
            } => mutate(
                project,
                refs,
                target,
                path,
                Mutation::Insert {
                    index: *index,
                    value,
                },
            ),
            Self::RemoveListItem {
                target,
                path,
                index,
                ..
            } => mutate(
                project,
                refs,
                target,
                path,
                Mutation::Remove { index: *index },
            ),
            Self::MoveListItem {
                target,
                path,
                from,
                to,
            } => mutate(
                project,
                refs,
                target,
                path,
                Mutation::Move {
                    from: *from,
                    to: *to,
                },
            ),
            Self::SetFormula { field, new, .. } => {
                if project.set_formula(field, new.clone()).is_some() {
                    Ok(())
                } else {
                    Err(EditError::InvalidValue {
                        path: field.to_string(),
                        reason: "unknown formula".to_owned(),
                    })
                }
            }
            Self::SetGfxName { number, new, .. } => {
                project.set_gfx_name(*number, new.as_deref());
                Ok(())
            }
            Self::Composite(commands) => {
                for (index, command) in commands.iter().enumerate() {
                    if let Err(error) = command.apply(project, refs) {
                        for previous in commands[..index].iter().rev() {
                            let _ = previous.revert(project, refs);
                        }
                        return Err(error);
                    }
                }
                Ok(())
            }
        }
    }

    /// Reverts the command on `project`, updating `refs` incrementally.
    pub fn revert(&self, project: &mut Project, refs: &mut RefIndex) -> Result<(), EditError> {
        match self {
            Self::SetValue {
                target,
                path,
                old,
                new: _,
            } => mutate(project, refs, target, path, Mutation::Set(old)),
            Self::InsertListItem {
                target,
                path,
                index,
                ..
            } => mutate(
                project,
                refs,
                target,
                path,
                Mutation::Remove { index: *index },
            ),
            Self::RemoveListItem {
                target,
                path,
                index,
                value,
            } => mutate(
                project,
                refs,
                target,
                path,
                Mutation::Insert {
                    index: *index,
                    value,
                },
            ),
            Self::MoveListItem {
                target,
                path,
                from,
                to,
            } => mutate(
                project,
                refs,
                target,
                path,
                Mutation::Move {
                    from: *to,
                    to: *from,
                },
            ),
            Self::SetFormula { field, old, .. } => {
                if project.set_formula(field, old.clone()).is_some() {
                    Ok(())
                } else {
                    Err(EditError::InvalidValue {
                        path: field.to_string(),
                        reason: "unknown formula".to_owned(),
                    })
                }
            }
            Self::SetGfxName { number, old, .. } => {
                project.set_gfx_name(*number, old.as_deref());
                Ok(())
            }
            Self::Composite(commands) => {
                for (index, command) in commands.iter().rev().enumerate() {
                    if let Err(error) = command.revert(project, refs) {
                        // Best-effort: re-apply the commands already reverted.
                        let done = commands.len() - 1 - index;
                        for next in &commands[done + 1..] {
                            let _ = next.apply(project, refs);
                        }
                        return Err(error);
                    }
                }
                Ok(())
            }
        }
    }
}

/// Errors from resolving paths, validating values and applying commands.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum EditError {
    #[error("invalid field path `{path}`: {reason}")]
    BadPath { path: String, reason: String },
    #[error("unknown table `{0}`")]
    UnknownTable(String),
    #[error("record `{table}/{key}` does not exist")]
    MissingRecord { table: String, key: Key },
    #[error("field `{field}` does not exist in `{table}`")]
    UnknownField { table: String, field: String },
    #[error("value `{path}` does not exist")]
    MissingPath { path: String },
    #[error("`{path}` is not a list")]
    NotAList { path: String },
    #[error("index {index} is out of range for a list of {len} item(s)")]
    IndexOutOfRange { index: usize, len: usize },
    #[error("invalid value at `{path}`: {reason}")]
    InvalidValue { path: String, reason: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Step {
    Field(String),
    Index(usize),
}

fn parse_steps(path: &FieldPath) -> Result<Vec<Step>, EditError> {
    let source = path.as_str();
    if source.is_empty() {
        return Err(EditError::BadPath {
            path: source.to_owned(),
            reason: "path is empty".to_owned(),
        });
    }
    let bytes = source.as_bytes();
    let mut steps = Vec::new();
    let mut i = 0usize;
    let mut expect_field = true;
    while i < bytes.len() {
        if expect_field {
            let start = i;
            while i < bytes.len() && bytes[i] != b'.' && bytes[i] != b'[' {
                i += 1;
            }
            if i == start {
                return Err(EditError::BadPath {
                    path: source.to_owned(),
                    reason: format!("expected a field name at byte {i}"),
                });
            }
            steps.push(Step::Field(source[start..i].to_owned()));
            expect_field = false;
        } else if bytes[i] == b'[' {
            i += 1;
            let start = i;
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
            }
            if i == start || i >= bytes.len() || bytes[i] != b']' {
                return Err(EditError::BadPath {
                    path: source.to_owned(),
                    reason: format!("expected a list index at byte {start}"),
                });
            }
            let index = source[start..i]
                .parse::<usize>()
                .map_err(|_| EditError::BadPath {
                    path: source.to_owned(),
                    reason: format!("invalid list index `{}`", &source[start..i]),
                })?;
            steps.push(Step::Index(index));
            i += 1;
            expect_field = true;
            if i < bytes.len() {
                if bytes[i] == b'.' {
                    i += 1;
                    if i == bytes.len() {
                        return Err(EditError::BadPath {
                            path: source.to_owned(),
                            reason: "path ends with `.`".to_owned(),
                        });
                    }
                } else {
                    return Err(EditError::BadPath {
                        path: source.to_owned(),
                        reason: format!("unexpected byte at {i}"),
                    });
                }
            }
        } else if bytes[i] == b'.' {
            i += 1;
            if i == bytes.len() {
                return Err(EditError::BadPath {
                    path: source.to_owned(),
                    reason: "path ends with `.`".to_owned(),
                });
            }
            expect_field = true;
        } else {
            return Err(EditError::BadPath {
                path: source.to_owned(),
                reason: format!("unexpected byte at {i}"),
            });
        }
    }
    Ok(steps)
}

struct RefScope<'a> {
    record: &'a Record,
    fields: &'a [Field],
    field: &'a Field,
}

struct Resolved<'a> {
    schema: &'a Schema,
    ty: &'a FieldType,
    value: &'a Value,
    reference: Option<RefScope<'a>>,
}

fn resolve_in_record<'a>(
    schema: &'a Schema,
    record: &'a Record,
    fields: &'a [Field],
    steps: &[Step],
) -> Result<Resolved<'a>, EditError> {
    let Some(Step::Field(name)) = steps.first() else {
        return Err(EditError::BadPath {
            path: format!("{}.", schema.table),
            reason: "expected a field name".to_owned(),
        });
    };
    let field = fields
        .iter()
        .find(|field| field.name == *name)
        .ok_or_else(|| EditError::UnknownField {
            table: schema.table.clone(),
            field: name.clone(),
        })?;
    let value = record
        .get(name)
        .ok_or_else(|| EditError::MissingPath { path: name.clone() })?;
    if steps.len() == 1 {
        return Ok(Resolved {
            schema,
            ty: &field.ty,
            value,
            reference: Some(RefScope {
                record,
                fields,
                field,
            }),
        });
    }
    resolve_in_value(schema, &field.ty, value, &steps[1..])
}

fn resolve_in_value<'a>(
    schema: &'a Schema,
    ty: &'a FieldType,
    value: &'a Value,
    steps: &[Step],
) -> Result<Resolved<'a>, EditError> {
    if steps.is_empty() {
        return Ok(Resolved {
            schema,
            ty,
            value,
            reference: None,
        });
    }
    match (ty, &steps[0]) {
        (FieldType::List { item, .. }, Step::Index(index)) => {
            let Value::List(items) = value else {
                return Err(EditError::NotAList {
                    path: String::new(),
                });
            };
            let element = items.get(*index).ok_or(EditError::IndexOutOfRange {
                index: *index,
                len: items.len(),
            })?;
            resolve_in_value(schema, item, element, &steps[1..])
        }
        (FieldType::Struct(subfields), Step::Field(_)) => {
            let Value::Struct(record) = value else {
                return Err(EditError::BadPath {
                    path: String::new(),
                    reason: "expected a struct value".to_owned(),
                });
            };
            resolve_in_record(schema, record, subfields, steps)
        }
        _ => Err(EditError::BadPath {
            path: String::new(),
            reason: "path does not match the field type".to_owned(),
        }),
    }
}

fn attached_root<'a, 'b>(
    project: &'a Project,
    target: &RecordRef,
    steps: &'b [Step],
) -> Option<(&'a Schema, &'a str, usize, &'b [Step])> {
    let Some(Step::Field(first)) = steps.first() else {
        return None;
    };
    let schema = project.schema(first)?;
    let attachment = schema.attach_to.as_ref()?;
    if attachment.table != target.table {
        return None;
    }
    let Some(Step::Index(index)) = steps.get(1) else {
        return None;
    };
    Some((schema, schema.table.as_str(), *index, &steps[2..]))
}

fn resolve_path<'a>(
    project: &'a Project,
    target: &RecordRef,
    path: &FieldPath,
) -> Result<Resolved<'a>, EditError> {
    let steps = parse_steps(path)?;
    if let Some((schema, attached_table, index, rest)) = attached_root(project, target, &steps) {
        if rest.is_empty() {
            return Err(EditError::BadPath {
                path: path.to_string(),
                reason: "a path inside an attached table must name a field".to_owned(),
            });
        }
        let record = project
            .attached
            .get(attached_table)
            .and_then(|owners| owners.get(&target.key))
            .and_then(|records| records.get(index))
            .ok_or_else(|| EditError::MissingRecord {
                table: format!("{attached_table}[{index}]"),
                key: target.key.clone(),
            })?;
        return resolve_in_record(schema, record, &schema.fields, rest);
    }
    let schema = project
        .schema(&target.table)
        .ok_or_else(|| EditError::UnknownTable(target.table.clone()))?;
    let record = project
        .tables
        .get(&target.table)
        .and_then(|records| records.get(&target.key))
        .ok_or_else(|| EditError::MissingRecord {
            table: target.table.clone(),
            key: target.key.clone(),
        })?;
    resolve_in_record(schema, record, &schema.fields, &steps)
}

/// The schema type at a record field path, for the form engine.
pub struct TypeInfo<'a> {
    pub schema: &'a Schema,
    pub ty: &'a FieldType,
    pub reference: Option<&'a Field>,
}

/// Resolves the schema type at `path`.
pub fn type_at<'a>(
    project: &'a Project,
    target: &RecordRef,
    path: &FieldPath,
) -> Result<TypeInfo<'a>, EditError> {
    let resolved = resolve_path(project, target, path)?;
    Ok(TypeInfo {
        schema: resolved.schema,
        ty: resolved.ty,
        reference: resolved.reference.map(|scope| scope.field),
    })
}

/// Reads a clone of the value at `path`.
pub fn value_at(
    project: &Project,
    target: &RecordRef,
    path: &FieldPath,
) -> Result<Value, EditError> {
    resolve_path(project, target, path).map(|resolved| resolved.value.clone())
}

/// The reference target table and current value of a reference field.
pub struct ReferenceInfo {
    /// The resolved target table, or `None` for a polymorphic reference whose
    /// discriminator maps to no table.
    pub table: Option<String>,
    pub value: Value,
}

/// Returns reference information when `path` names a reference field.
pub fn reference_info(
    project: &Project,
    target: &RecordRef,
    path: &FieldPath,
) -> Result<Option<ReferenceInfo>, EditError> {
    let resolved = resolve_path(project, target, path)?;
    let Some(scope) = resolved.reference else {
        return Ok(None);
    };
    if scope.field.reference.is_none() {
        return Ok(None);
    }
    let table =
        target_table(scope.field, scope.fields, resolved.schema, scope.record).map(str::to_owned);
    Ok(Some(ReferenceInfo {
        table,
        value: resolved.value.clone(),
    }))
}

/// Resolves the target table of a reference field in its containing record.
pub fn field_reference_table(
    field: &Field,
    scope_fields: &[Field],
    schema: &Schema,
    record: &Record,
) -> Option<String> {
    target_table(field, scope_fields, schema, record).map(str::to_owned)
}

/// Checks `value` against the schema type and reference metadata at `path`.
pub fn validate_value(
    project: &Project,
    target: &RecordRef,
    path: &FieldPath,
    value: &Value,
) -> Result<(), EditError> {
    let resolved = resolve_path(project, target, path)?;
    if let Some(scope) = resolved.reference
        && scope.field.reference.is_some()
        && matches!(resolved.ty, FieldType::Int { .. })
    {
        return validate_reference_value(resolved.schema, resolved.ty, value, path.as_str());
    }
    validate_type(resolved.schema, resolved.ty, value, path)
}

fn validate_reference_value(
    schema: &Schema,
    ty: &FieldType,
    value: &Value,
    path: &str,
) -> Result<(), EditError> {
    match value {
        Value::Ref(RefValue::None) | Value::Ref(RefValue::Key(_)) => Ok(()),
        Value::Ref(RefValue::Dangling(id)) => {
            if let FieldType::Int { min, max } = ty {
                let (capacity_min, capacity_max) =
                    schema.int_storage_capacity(path).unwrap_or((*min, *max));
                let number = i64::from(*id);
                if number < capacity_min || number > capacity_max {
                    return Err(EditError::InvalidValue {
                        path: path.to_owned(),
                        reason: format!(
                            "reference id {number} is outside the encoding capacity \
                             {capacity_min}..={capacity_max}"
                        ),
                    });
                }
            }
            Ok(())
        }
        Value::Int(number) => {
            if let FieldType::Int { min, max } = ty {
                let (capacity_min, capacity_max) =
                    schema.int_storage_capacity(path).unwrap_or((*min, *max));
                if *number < capacity_min || *number > capacity_max {
                    return Err(EditError::InvalidValue {
                        path: path.to_owned(),
                        reason: format!(
                            "value {number} is outside the encoding capacity \
                             {capacity_min}..={capacity_max}"
                        ),
                    });
                }
            }
            Ok(())
        }
        _ => Err(EditError::InvalidValue {
            path: path.to_owned(),
            reason: "expected a reference".to_owned(),
        }),
    }
}

fn validate_type(
    schema: &Schema,
    ty: &FieldType,
    value: &Value,
    path: &FieldPath,
) -> Result<(), EditError> {
    match ty {
        FieldType::Int { min, max } => match value {
            Value::Int(number) => {
                let (capacity_min, capacity_max) = schema
                    .int_storage_capacity(path.as_str())
                    .unwrap_or((*min, *max));
                if *number < capacity_min || *number > capacity_max {
                    Err(EditError::InvalidValue {
                        path: path.to_string(),
                        reason: format!(
                            "value {number} is outside the encoding capacity \
                             {capacity_min}..={capacity_max}"
                        ),
                    })
                } else {
                    Ok(())
                }
            }
            _ => Err(EditError::InvalidValue {
                path: path.to_string(),
                reason: "expected a whole number".to_owned(),
            }),
        },
        FieldType::String { max_length } => match value {
            Value::Str(text) => {
                if text.len() > *max_length as usize {
                    Err(EditError::InvalidValue {
                        path: path.to_string(),
                        reason: format!(
                            "text is {} bytes, over the maximum {max_length}",
                            text.len()
                        ),
                    })
                } else {
                    Ok(())
                }
            }
            _ => Err(EditError::InvalidValue {
                path: path.to_string(),
                reason: "expected text".to_owned(),
            }),
        },
        FieldType::Bool => match value {
            Value::Bool(_) => Ok(()),
            _ => Err(EditError::InvalidValue {
                path: path.to_string(),
                reason: "expected true or false".to_owned(),
            }),
        },
        FieldType::Enum { name } => match value {
            Value::Enum(variant) => {
                let known = schema
                    .enum_def(name)
                    .is_some_and(|definition| definition.value(variant).is_some());
                if known {
                    Ok(())
                } else {
                    Err(EditError::InvalidValue {
                        path: path.to_string(),
                        reason: format!("`{variant}` is not a value of enum `{name}`"),
                    })
                }
            }
            Value::Int(number) => Err(EditError::InvalidValue {
                path: path.to_string(),
                reason: format!("unknown enum value {number} for `{name}`"),
            }),
            _ => Err(EditError::InvalidValue {
                path: path.to_string(),
                reason: format!("expected a value of enum `{name}`"),
            }),
        },
        FieldType::List {
            item,
            min_items,
            max_items,
        } => match value {
            Value::List(values) => {
                if values.len() < *min_items as usize || values.len() > *max_items as usize {
                    return Err(EditError::InvalidValue {
                        path: path.to_string(),
                        reason: format!(
                            "list has {} item(s), allowed {min_items}..={max_items}",
                            values.len()
                        ),
                    });
                }
                for (index, element) in values.iter().enumerate() {
                    let element_path = path.index(index);
                    validate_type(schema, item, element, &element_path)?;
                }
                Ok(())
            }
            _ => Err(EditError::InvalidValue {
                path: path.to_string(),
                reason: "expected a list".to_owned(),
            }),
        },
        FieldType::Struct(fields) => match value {
            Value::Struct(record) => {
                for field in fields {
                    let Some(field_value) = record.get(&field.name) else {
                        return Err(EditError::InvalidValue {
                            path: path.to_string(),
                            reason: format!("missing field `{}`", field.name),
                        });
                    };
                    let field_path = path.field(&field.name);
                    validate_field_value(schema, field, field_value, &field_path)?;
                }
                Ok(())
            }
            _ => Err(EditError::InvalidValue {
                path: path.to_string(),
                reason: "expected a record".to_owned(),
            }),
        },
    }
}

fn validate_field_value(
    schema: &Schema,
    field: &Field,
    value: &Value,
    path: &FieldPath,
) -> Result<(), EditError> {
    if field.reference.is_some() && matches!(field.ty, FieldType::Int { .. }) {
        return validate_reference_value(schema, &field.ty, value, path.as_str());
    }
    validate_type(schema, &field.ty, value, path)
}

/// The default value for a bare field type, as used when inserting list rows.
pub fn default_value_for_type(schema: &Schema, ty: &FieldType) -> Value {
    crate::record::toml::type_default(ty, schema)
}

/// The default value of a new element of the list field at `path`.
pub fn default_list_item(
    project: &Project,
    target: &RecordRef,
    path: &FieldPath,
) -> Result<Value, EditError> {
    let info = type_at(project, target, path)?;
    let FieldType::List { item, .. } = info.ty else {
        return Err(EditError::NotAList {
            path: path.to_string(),
        });
    };
    Ok(default_value_for_type(info.schema, item))
}

enum Mutation<'a> {
    Set(&'a Value),
    Insert { index: usize, value: &'a Value },
    Remove { index: usize },
    Move { from: usize, to: usize },
}

enum Location {
    Record,
    Attached { table: String, record_index: usize },
}

fn locate_for_mutation(
    project: &Project,
    target: &RecordRef,
    steps: &[Step],
) -> Result<(Schema, Location, Vec<Step>), EditError> {
    let owner_schema = project
        .schema(&target.table)
        .ok_or_else(|| EditError::UnknownTable(target.table.clone()))?;
    if let Some((schema, attached_table, index, rest)) = attached_root(project, target, steps) {
        if rest.is_empty() {
            return Err(EditError::BadPath {
                path: String::new(),
                reason: "a path inside an attached table must name a field".to_owned(),
            });
        }
        let schema = schema.clone();
        let attached_table = attached_table.to_owned();
        let rest = rest.to_vec();
        return Ok((
            schema,
            Location::Attached {
                table: attached_table,
                record_index: index,
            },
            rest,
        ));
    }
    Ok((owner_schema.clone(), Location::Record, steps.to_vec()))
}

fn mutate(
    project: &mut Project,
    refs: &mut RefIndex,
    target: &RecordRef,
    path: &FieldPath,
    mutation: Mutation<'_>,
) -> Result<(), EditError> {
    let steps = parse_steps(path)?;
    let (schema, location, rest) = locate_for_mutation(project, target, &steps)?;
    match location {
        Location::Record => {
            let old = project
                .tables
                .get(&target.table)
                .and_then(|records| records.get(&target.key))
                .cloned()
                .ok_or_else(|| EditError::MissingRecord {
                    table: target.table.clone(),
                    key: target.key.clone(),
                })?;
            let mut new = old.clone();
            apply_mutation(&mut new, &schema, &rest, &mutation)?;
            project.insert_record(&target.table, target.key.clone(), new.clone());
            refs.update_record(&target.table, &target.key, Some(&old), Some(&new));
        }
        Location::Attached {
            table: attached_table,
            record_index,
        } => {
            let old_list = project
                .attached
                .get(&attached_table)
                .and_then(|owners| owners.get(&target.key))
                .cloned()
                .unwrap_or_default();
            if record_index >= old_list.len() {
                return Err(EditError::MissingRecord {
                    table: format!("{attached_table}[{record_index}]"),
                    key: target.key.clone(),
                });
            }
            let mut new_list = old_list.clone();
            apply_mutation(&mut new_list[record_index], &schema, &rest, &mutation)?;
            project.set_attached(&attached_table, &target.key, new_list.clone());
            refs.update_attached(&attached_table, &target.key, &old_list, &new_list);
        }
    }
    Ok(())
}

fn apply_mutation(
    record: &mut Record,
    schema: &Schema,
    steps: &[Step],
    mutation: &Mutation<'_>,
) -> Result<(), EditError> {
    match mutation {
        Mutation::Set(value) => {
            let slot = record_value_mut(record, &schema.fields, steps)?;
            *slot = (*value).clone();
            Ok(())
        }
        Mutation::Insert { index, value } => {
            let slot = record_value_mut(record, &schema.fields, steps)?;
            let Value::List(items) = slot else {
                return Err(EditError::NotAList {
                    path: String::new(),
                });
            };
            if *index > items.len() {
                return Err(EditError::IndexOutOfRange {
                    index: *index,
                    len: items.len(),
                });
            }
            items.insert(*index, (*value).clone());
            Ok(())
        }
        Mutation::Remove { index } => {
            let slot = record_value_mut(record, &schema.fields, steps)?;
            let Value::List(items) = slot else {
                return Err(EditError::NotAList {
                    path: String::new(),
                });
            };
            if *index >= items.len() {
                return Err(EditError::IndexOutOfRange {
                    index: *index,
                    len: items.len(),
                });
            }
            items.remove(*index);
            Ok(())
        }
        Mutation::Move { from, to } => {
            let slot = record_value_mut(record, &schema.fields, steps)?;
            let Value::List(items) = slot else {
                return Err(EditError::NotAList {
                    path: String::new(),
                });
            };
            if *from >= items.len() {
                return Err(EditError::IndexOutOfRange {
                    index: *from,
                    len: items.len(),
                });
            }
            if *to >= items.len() {
                return Err(EditError::IndexOutOfRange {
                    index: *to,
                    len: items.len(),
                });
            }
            let value = items.remove(*from);
            items.insert(*to, value);
            Ok(())
        }
    }
}

fn record_value_mut<'a>(
    record: &'a mut Record,
    fields: &[Field],
    steps: &[Step],
) -> Result<&'a mut Value, EditError> {
    let Some(Step::Field(name)) = steps.first() else {
        return Err(EditError::BadPath {
            path: String::new(),
            reason: "expected a field name".to_owned(),
        });
    };
    let field = fields
        .iter()
        .find(|field| field.name == *name)
        .ok_or_else(|| EditError::UnknownField {
            table: String::new(),
            field: name.clone(),
        })?;
    let value = record
        .get_mut(name)
        .ok_or_else(|| EditError::MissingPath { path: name.clone() })?;
    value_mut(value, &field.ty, &steps[1..])
}

fn value_mut<'a>(
    value: &'a mut Value,
    ty: &FieldType,
    steps: &[Step],
) -> Result<&'a mut Value, EditError> {
    if steps.is_empty() {
        return Ok(value);
    }
    match (ty, &steps[0]) {
        (FieldType::List { item, .. }, Step::Index(index)) => {
            let Value::List(items) = value else {
                return Err(EditError::NotAList {
                    path: String::new(),
                });
            };
            let len = items.len();
            let element = items
                .get_mut(*index)
                .ok_or(EditError::IndexOutOfRange { index: *index, len })?;
            value_mut(element, item, &steps[1..])
        }
        (FieldType::Struct(subfields), Step::Field(name)) => {
            let Value::Struct(record) = value else {
                return Err(EditError::BadPath {
                    path: String::new(),
                    reason: "expected a struct value".to_owned(),
                });
            };
            let field = subfields
                .iter()
                .find(|field| field.name == *name)
                .ok_or_else(|| EditError::UnknownField {
                    table: String::new(),
                    field: name.clone(),
                })?;
            let inner = record
                .get_mut(name)
                .ok_or_else(|| EditError::MissingPath { path: name.clone() })?;
            value_mut(inner, &field.ty, &steps[1..])
        }
        _ => Err(EditError::BadPath {
            path: String::new(),
            reason: "path does not match the field type".to_owned(),
        }),
    }
}

/// A saved position in an [`UndoStack`], used to detect the dirty state of a document.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SavePoint {
    cursor: usize,
    fingerprint: u64,
}

#[derive(Debug, Clone)]
struct Entry {
    id: u64,
    command: Command,
    coalesce: bool,
}

/// A per-document undo/redo history.
#[derive(Debug, Clone, Default)]
pub struct UndoStack {
    entries: Vec<Entry>,
    cursor: usize,
    next_id: u64,
}

impl UndoStack {
    pub fn new() -> Self {
        Self::default()
    }

    /// Pushes an applied command onto the history.
    ///
    /// With `coalesce` set, consecutive scalar [`Command::SetValue`] edits to
    /// the same field (where the new edit starts from the previous value) merge
    /// into one undo step, as a typing burst should.
    pub fn push(&mut self, command: Command, coalesce: bool) {
        if self.cursor < self.entries.len() {
            self.entries.truncate(self.cursor);
        }
        if coalesce && self.try_coalesce(&command) {
            return;
        }
        let id = self.next_id;
        self.next_id += 1;
        self.entries.push(Entry {
            id,
            command,
            coalesce,
        });
        self.cursor = self.entries.len();
    }

    fn try_coalesce(&mut self, command: &Command) -> bool {
        if self.cursor != self.entries.len() {
            return false;
        }
        let Some(last) = self.entries.last_mut() else {
            return false;
        };
        if !last.coalesce {
            return false;
        }
        if let (
            Command::SetFormula {
                field: last_field,
                old: last_old,
                new: last_new,
            },
            Command::SetFormula { field, old, new },
        ) = (&mut last.command, command)
        {
            if last_field != field || last_new != old {
                return false;
            }
            if last_old == new {
                self.entries.pop();
                self.cursor = self.entries.len();
                return true;
            }
            *last_new = new.clone();
            let id = self.next_id;
            self.next_id += 1;
            last.id = id;
            self.cursor = self.entries.len();
            return true;
        }
        let (
            Command::SetValue {
                target: last_target,
                path: last_path,
                old: last_old,
                new: last_new,
            },
            Command::SetValue {
                target,
                path,
                old: next_old,
                new: next_new,
            },
        ) = (&mut last.command, command)
        else {
            return false;
        };
        if last_target != target
            || last_path != path
            || !is_scalar(last_new)
            || !is_scalar(next_new)
            || last_new != next_old
        {
            return false;
        }
        if last_old == next_new {
            self.entries.pop();
            self.cursor = self.entries.len();
            return true;
        }
        *last_new = next_new.clone();
        let id = self.next_id;
        self.next_id += 1;
        last.id = id;
        self.cursor = self.entries.len();
        true
    }

    pub fn can_undo(&self) -> bool {
        self.cursor > 0
    }

    pub fn can_redo(&self) -> bool {
        self.cursor < self.entries.len()
    }

    /// The command that [`Self::undo`] would revert, if any.
    pub fn undo_command(&self) -> Option<&Command> {
        self.cursor
            .checked_sub(1)
            .and_then(|index| self.entries.get(index))
            .map(|entry| &entry.command)
    }

    /// The command that [`Self::redo`] would reapply, if any.
    pub fn redo_command(&self) -> Option<&Command> {
        self.entries.get(self.cursor).map(|entry| &entry.command)
    }

    /// Reverts the most recent command. Returns whether an undo happened.
    pub fn undo(&mut self, project: &mut Project, refs: &mut RefIndex) -> Result<bool, EditError> {
        let Some(index) = self.cursor.checked_sub(1) else {
            return Ok(false);
        };
        self.entries[index].command.revert(project, refs)?;
        self.cursor = index;
        Ok(true)
    }

    /// Reapplies the next reverted command. Returns whether a redo happened.
    pub fn redo(&mut self, project: &mut Project, refs: &mut RefIndex) -> Result<bool, EditError> {
        let Some(entry) = self.entries.get(self.cursor) else {
            return Ok(false);
        };
        entry.command.apply(project, refs)?;
        self.cursor += 1;
        Ok(true)
    }

    /// The number of undoable commands currently applied.
    pub fn cursor(&self) -> usize {
        self.cursor
    }

    /// The total number of entries including redoable ones.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Captures the current position as a save point.
    pub fn save_point(&self) -> SavePoint {
        SavePoint {
            cursor: self.cursor,
            fingerprint: self.fingerprint(self.cursor),
        }
    }

    /// Whether the current state is the same history state as `point`.
    pub fn is_clean_at(&self, point: SavePoint) -> bool {
        self.cursor == point.cursor && self.fingerprint(self.cursor) == point.fingerprint
    }

    fn fingerprint(&self, count: usize) -> u64 {
        let mut hash = 0xcbf2_9ce4_8422_2325u64;
        for entry in &self.entries[..count.min(self.entries.len())] {
            hash ^= entry.id;
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        hash
    }
}

fn is_scalar(value: &Value) -> bool {
    matches!(
        value,
        Value::Int(_) | Value::Str(_) | Value::Bool(_) | Value::Enum(_) | Value::Ref(_)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::blank_record;

    fn key(name: &str) -> Key {
        Key::new(name).unwrap()
    }

    fn record_with(schema: &Schema, fields: &[(&str, Value)]) -> Record {
        let mut record = blank_record(schema);
        for (name, value) in fields {
            record.insert((*name).to_owned(), value.clone());
        }
        record
    }

    fn setup() -> (Project, RefIndex, RecordRef, RecordRef) {
        let mut project = Project::from_preset("0.3.x", "Edit", "0.3.x").unwrap();
        let items_schema = project.schema("items").unwrap().clone();
        let npcs_schema = project.schema("npcs").unwrap().clone();
        let drops_schema = project.schema("drops").unwrap().clone();

        for index in 0..3 {
            let name = format!("item_{index}");
            let item_key = key(&name);
            let record = record_with(
                &items_schema,
                &[
                    ("name", Value::Str(format!("Item {index}"))),
                    ("type", Value::Enum("Weapon".into())),
                ],
            );
            project.insert_record("items", item_key, record);
        }

        let npc_key = key("npc");
        let npc_record = record_with(
            &npcs_schema,
            &[
                ("name", Value::Str("Test NPC".into())),
                ("hp", Value::Int(100)),
                ("type", Value::Enum("Shop".into())),
                ("behavior_id", Value::Ref(RefValue::Key(key("item_0")))),
            ],
        );
        project.insert_record("npcs", npc_key.clone(), npc_record);

        let mut drop_record = blank_record(&drops_schema);
        drop_record.insert(
            "npc_id".to_owned(),
            Value::Ref(RefValue::Key(npc_key.clone())),
        );
        let mut row = Record::new();
        row.insert(
            "item_id".to_owned(),
            Value::Ref(RefValue::Key(key("item_0"))),
        );
        row.insert("min_amount".to_owned(), Value::Int(1));
        row.insert("max_amount".to_owned(), Value::Int(2));
        row.insert("rate".to_owned(), Value::Int(100));
        let mut row2 = row.clone();
        row2.insert(
            "item_id".to_owned(),
            Value::Ref(RefValue::Key(key("item_1"))),
        );
        drop_record.insert(
            "drops".to_owned(),
            Value::List(vec![Value::Struct(row), Value::Struct(row2)]),
        );
        project.set_attached("drops", &npc_key, vec![drop_record]);

        let refs = RefIndex::build(&project);
        let target = RecordRef::new("npcs", npc_key);
        let item_target = RecordRef::new("items", key("item_0"));
        (project, refs, target, item_target)
    }

    fn assert_index_consistent(project: &Project, refs: &RefIndex) {
        assert_eq!(refs, &RefIndex::build(project));
    }

    #[test]
    fn set_value_normal_and_attached_apply_revert_and_update_index() {
        let (mut project, mut refs, npc, _item) = setup();
        let old_hp = value_at(&project, &npc, &FieldPath::new("hp")).unwrap();
        let cmd = Command::SetValue {
            target: npc.clone(),
            path: FieldPath::new("hp"),
            old: old_hp,
            new: Value::Int(250),
        };
        cmd.validate(&project).unwrap();
        cmd.apply(&mut project, &mut refs).unwrap();
        assert_eq!(
            value_at(&project, &npc, &FieldPath::new("hp")).unwrap(),
            Value::Int(250)
        );
        assert!(project.is_dirty());
        assert_index_consistent(&project, &refs);
        cmd.revert(&mut project, &mut refs).unwrap();
        assert_eq!(
            value_at(&project, &npc, &FieldPath::new("hp")).unwrap(),
            Value::Int(100)
        );
        assert_index_consistent(&project, &refs);

        // Attached list cell edit updates the owning NPC's file and the index.
        let path = FieldPath::new("drops[0].drops[0].min_amount");
        let old = value_at(&project, &npc, &path).unwrap();
        let cmd = Command::SetValue {
            target: npc.clone(),
            path: path.clone(),
            old: old.clone(),
            new: Value::Int(7),
        };
        cmd.validate(&project).unwrap();
        cmd.apply(&mut project, &mut refs).unwrap();
        assert_eq!(value_at(&project, &npc, &path).unwrap(), Value::Int(7));
        assert_index_consistent(&project, &refs);
        cmd.revert(&mut project, &mut refs).unwrap();
        assert_eq!(value_at(&project, &npc, &path).unwrap(), old);
        assert_index_consistent(&project, &refs);

        // Changing a reference updates the reverse index.
        let ref_path = FieldPath::new("drops[0].drops[0].item_id");
        let old_ref = value_at(&project, &npc, &ref_path).unwrap();
        let cmd = Command::SetValue {
            target: npc.clone(),
            path: ref_path,
            old: old_ref,
            new: Value::Ref(RefValue::Key(key("item_2"))),
        };
        cmd.validate(&project).unwrap();
        cmd.apply(&mut project, &mut refs).unwrap();
        assert_eq!(refs.refs_to("items", &key("item_2")).len(), 1);
        assert_eq!(refs.refs_to("items", &key("item_0")).len(), 0);
        assert_index_consistent(&project, &refs);
        cmd.revert(&mut project, &mut refs).unwrap();
        assert_eq!(refs.refs_to("items", &key("item_2")).len(), 0);
        assert_eq!(refs.refs_to("items", &key("item_0")).len(), 1);
        assert_index_consistent(&project, &refs);
    }

    #[test]
    fn list_commands_apply_revert_and_validate_bounds() {
        let (mut project, mut refs, npc, _item) = setup();
        let path = FieldPath::new("drops[0].drops");
        let current = value_at(&project, &npc, &path).unwrap();
        let Value::List(items) = &current else {
            panic!("drops list");
        };
        assert_eq!(items.len(), 2);
        let new_row = default_list_item(&project, &npc, &path).unwrap();
        let insert = Command::InsertListItem {
            target: npc.clone(),
            path: path.clone(),
            index: 2,
            value: new_row.clone(),
        };
        insert.validate(&project).unwrap();
        insert.apply(&mut project, &mut refs).unwrap();
        assert_eq!(value_at(&project, &npc, &path).unwrap(), {
            let mut expected = items.clone();
            expected.push(new_row);
            Value::List(expected)
        });
        insert.revert(&mut project, &mut refs).unwrap();
        assert_eq!(value_at(&project, &npc, &path).unwrap(), current);

        let removed = items[1].clone();
        let remove = Command::RemoveListItem {
            target: npc.clone(),
            path: path.clone(),
            index: 1,
            value: removed.clone(),
        };
        remove.validate(&project).unwrap();
        remove.apply(&mut project, &mut refs).unwrap();
        let after = value_at(&project, &npc, &path).unwrap();
        assert!(matches!(&after, Value::List(v) if v.len() == 1));
        remove.revert(&mut project, &mut refs).unwrap();
        assert_eq!(value_at(&project, &npc, &path).unwrap(), current);

        let move_cmd = Command::MoveListItem {
            target: npc.clone(),
            path: path.clone(),
            from: 0,
            to: 1,
        };
        move_cmd.validate(&project).unwrap();
        move_cmd.apply(&mut project, &mut refs).unwrap();
        let Value::List(moved) = value_at(&project, &npc, &path).unwrap() else {
            panic!("list");
        };
        assert_eq!(moved[0], items[1]);
        assert_eq!(moved[1], items[0]);
        assert_index_consistent(&project, &refs);
        move_cmd.revert(&mut project, &mut refs).unwrap();
        assert_eq!(value_at(&project, &npc, &path).unwrap(), current);
        assert_index_consistent(&project, &refs);

        let bad = Command::InsertListItem {
            target: npc.clone(),
            path: path.clone(),
            index: 0,
            value: Value::Int(1),
        };
        assert!(bad.validate(&project).is_err());
        let bad_index = Command::RemoveListItem {
            target: npc.clone(),
            path: path.clone(),
            index: 9,
            value: Value::Int(1),
        };
        assert!(bad_index.validate(&project).is_err());
    }

    #[test]
    fn composite_applies_and_reverts_in_reverse() {
        let (mut project, mut refs, npc, _item) = setup();
        let old_hp = value_at(&project, &npc, &FieldPath::new("hp")).unwrap();
        let drop_path = FieldPath::new("drops[0].drops[0].min_amount");
        let old_min = value_at(&project, &npc, &drop_path).unwrap();
        let command = Command::Composite(vec![
            Command::SetValue {
                target: npc.clone(),
                path: FieldPath::new("hp"),
                old: old_hp.clone(),
                new: Value::Int(300),
            },
            Command::SetValue {
                target: npc.clone(),
                path: drop_path.clone(),
                old: old_min.clone(),
                new: Value::Int(5),
            },
        ]);
        command.validate(&project).unwrap();
        command.apply(&mut project, &mut refs).unwrap();
        assert_eq!(
            value_at(&project, &npc, &FieldPath::new("hp")).unwrap(),
            Value::Int(300)
        );
        assert_eq!(value_at(&project, &npc, &drop_path).unwrap(), Value::Int(5));
        command.revert(&mut project, &mut refs).unwrap();
        assert_eq!(
            value_at(&project, &npc, &FieldPath::new("hp")).unwrap(),
            old_hp
        );
        assert_eq!(value_at(&project, &npc, &drop_path).unwrap(), old_min);
        assert_index_consistent(&project, &refs);
    }

    #[test]
    fn validation_reports_bounds_length_enum_and_list_size() {
        let (project, _refs, npc, item) = setup();
        let err =
            validate_value(&project, &npc, &FieldPath::new("hp"), &Value::Int(-1)).unwrap_err();
        assert!(err.to_string().contains("outside"), "{err}");
        let err = validate_value(
            &project,
            &npc,
            &FieldPath::new("name"),
            &Value::Str("x".repeat(253)),
        )
        .unwrap_err();
        assert!(err.to_string().contains("maximum 252"), "{err}");
        let err = validate_value(
            &project,
            &npc,
            &FieldPath::new("type"),
            &Value::Enum("NoSuchType".into()),
        )
        .unwrap_err();
        assert!(err.to_string().contains("not a value of enum"), "{err}");
        let list = FieldPath::new("drops[0].drops");
        let full = Command::InsertListItem {
            target: npc.clone(),
            path: list,
            index: 0,
            value: Value::Struct(Record::new()),
        };
        // The item value is wrong, which also reports a readable reason.
        assert!(full.validate(&project).is_err());
        // A string field max_length is checked on the item field too.
        let err = validate_value(
            &project,
            &item,
            &FieldPath::new("name"),
            &Value::Str("x".repeat(253)),
        )
        .unwrap_err();
        assert!(err.to_string().contains("maximum 252"), "{err}");
    }

    #[test]
    fn list_size_validation_on_min_max_items() {
        let mut project = Project::from_preset("0.3.x", "List", "0.3.x").unwrap();
        let schema = project.schema("skill_masters").unwrap().clone();
        assert!(schema.id_field().is_some());
        let target = RecordRef::new("skill_masters", key("trainer"));
        let record = blank_record(&schema);
        project.insert_record("skill_masters", target.key.clone(), record);
        let mut refs = RefIndex::build(&project);
        let skills = FieldPath::new("skills");
        let skill_row = default_list_item(&project, &target, &skills).unwrap();
        let insert_skill = Command::InsertListItem {
            target: target.clone(),
            path: skills,
            index: 0,
            value: skill_row,
        };
        insert_skill.validate(&project).unwrap();
        insert_skill.apply(&mut project, &mut refs).unwrap();
        let path = FieldPath::new("skills[0].skill_requirements");
        let Value::List(items) = value_at(&project, &target, &path).unwrap() else {
            panic!("list");
        };
        assert_eq!(items.len(), 4);
        let remove = Command::RemoveListItem {
            target: target.clone(),
            path: path.clone(),
            index: 0,
            value: items[0].clone(),
        };
        let err = remove.validate(&project).unwrap_err();
        assert!(err.to_string().contains("at least 4"), "{err}");
        // The list has max_items = 4 too, so a direct insert is refused for size.
        let insert = Command::InsertListItem {
            target: target.clone(),
            path: path.clone(),
            index: 4,
            value: Value::Int(1),
        };
        let err = insert.validate(&project).unwrap_err();
        assert!(err.to_string().contains("maximum of 4"), "{err}");
        assert_index_consistent(&project, &refs);
    }

    #[test]
    fn undo_redo_coalescing_and_save_points() {
        let (mut project, mut refs, npc, _item) = setup();
        let initial = project.clone();
        let mut stack = UndoStack::new();
        let saved = stack.save_point();
        assert!(stack.is_clean_at(saved));

        let mut old = value_at(&project, &npc, &FieldPath::new("name")).unwrap();
        for next in ["A", "AB", "ABC"] {
            let new = Value::Str(next.into());
            let cmd = Command::SetValue {
                target: npc.clone(),
                path: FieldPath::new("name"),
                old: old.clone(),
                new: new.clone(),
            };
            cmd.apply(&mut project, &mut refs).unwrap();
            stack.push(cmd, true);
            old = new;
        }
        assert_eq!(stack.len(), 1);
        assert_eq!(
            value_at(&project, &npc, &FieldPath::new("name")).unwrap(),
            Value::Str("ABC".into())
        );
        assert!(!stack.is_clean_at(saved));
        let after_typing = stack.save_point();

        assert!(stack.undo(&mut project, &mut refs).unwrap());
        assert_eq!(
            project.tables["npcs"][&npc.key],
            initial.tables["npcs"][&npc.key]
        );
        assert!(stack.is_clean_at(saved));
        assert!(stack.can_redo());
        assert!(stack.redo(&mut project, &mut refs).unwrap());
        assert_eq!(
            value_at(&project, &npc, &FieldPath::new("name")).unwrap(),
            Value::Str("ABC".into())
        );
        assert!(stack.is_clean_at(after_typing));

        // Non-coalesced scalar edits remain separate undo steps.
        let hp_old = Value::Int(100);
        let hp = Command::SetValue {
            target: npc.clone(),
            path: FieldPath::new("hp"),
            old: hp_old,
            new: Value::Int(101),
        };
        hp.apply(&mut project, &mut refs).unwrap();
        stack.push(hp, false);
        let hp2 = Command::SetValue {
            target: npc.clone(),
            path: FieldPath::new("hp"),
            old: Value::Int(101),
            new: Value::Int(102),
        };
        hp2.apply(&mut project, &mut refs).unwrap();
        stack.push(hp2, true);
        // Coalescing is off because the previous entry did not opt in.
        assert_eq!(stack.len(), 3);

        stack.undo(&mut project, &mut refs).unwrap();
        stack.undo(&mut project, &mut refs).unwrap();
        assert_eq!(stack.len(), 3);
        assert_eq!(
            value_at(&project, &npc, &FieldPath::new("hp")).unwrap(),
            Value::Int(100)
        );

        // Editing after an undo discards redo, and a save point at the
        // discarded branch is no longer clean.
        let branch = stack.save_point();
        stack.undo(&mut project, &mut refs).unwrap(); // undo name too
        assert!(!stack.is_clean_at(after_typing));
        let replacement = Command::SetValue {
            target: npc.clone(),
            path: FieldPath::new("hp"),
            old: Value::Int(100),
            new: Value::Int(7),
        };
        replacement.apply(&mut project, &mut refs).unwrap();
        stack.push(replacement, false);
        assert!(!stack.can_redo());
        assert!(!stack.is_clean_at(branch));
        assert_index_consistent(&project, &refs);
    }

    #[test]
    fn random_edit_undo_redo_keeps_index_in_sync() {
        let (mut project, refs, npc, _item) = setup();
        let mut refs = refs;
        let mut stack = UndoStack::new();
        let mut state = 0x9e37_79b9_7f4a_7c15u64;
        let mut next = |bound: usize| -> usize {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1);
            ((state >> 33) as usize) % bound
        };
        let items = ["item_0", "item_1", "item_2"];
        let drop_path =
            |row: usize, field: &str| FieldPath::new(format!("drops[0].drops[{row}].{field}"));

        for _ in 0..200 {
            let list_path = FieldPath::new("drops[0].drops");
            let rows = match value_at(&project, &npc, &list_path).unwrap() {
                Value::List(rows) => rows.len(),
                _ => 0,
            };
            match next(6) {
                0 => {
                    if rows > 0 {
                        let path = drop_path(next(rows), "item_id");
                        let old = value_at(&project, &npc, &path).unwrap();
                        let new = Value::Ref(RefValue::Key(key(items[next(3)])));
                        let cmd = Command::SetValue {
                            target: npc.clone(),
                            path,
                            old,
                            new,
                        };
                        cmd.validate(&project).unwrap();
                        cmd.apply(&mut project, &mut refs).unwrap();
                        stack.push(cmd, false);
                    }
                }
                1 => {
                    if rows > 0 {
                        let path = drop_path(next(rows), "min_amount");
                        let old = value_at(&project, &npc, &path).unwrap();
                        let new = Value::Int(next(50) as i64);
                        let cmd = Command::SetValue {
                            target: npc.clone(),
                            path,
                            old,
                            new,
                        };
                        cmd.validate(&project).unwrap();
                        cmd.apply(&mut project, &mut refs).unwrap();
                        stack.push(cmd, false);
                    }
                }
                2 => {
                    let path = FieldPath::new("behavior_id");
                    let old = value_at(&project, &npc, &path).unwrap();
                    let new = if next(2) == 0 {
                        Value::Ref(RefValue::None)
                    } else {
                        Value::Ref(RefValue::Key(key(items[next(3)])))
                    };
                    let cmd = Command::SetValue {
                        target: npc.clone(),
                        path,
                        old,
                        new,
                    };
                    cmd.validate(&project).unwrap();
                    cmd.apply(&mut project, &mut refs).unwrap();
                    stack.push(cmd, false);
                }
                3 => {
                    let path = FieldPath::new("drops[0].drops");
                    let current = value_at(&project, &npc, &path).unwrap();
                    let len = match &current {
                        Value::List(items) => items.len(),
                        _ => 0,
                    };
                    if len > 0 {
                        let row = next(len);
                        let Value::List(items) = current else {
                            unreachable!()
                        };
                        let cmd = Command::RemoveListItem {
                            target: npc.clone(),
                            path,
                            index: row,
                            value: items[row].clone(),
                        };
                        if cmd.validate(&project).is_ok() {
                            cmd.apply(&mut project, &mut refs).unwrap();
                            stack.push(cmd, false);
                        }
                    }
                }
                4 => {
                    let path = FieldPath::new("drops[0].drops");
                    let new_item = default_list_item(&project, &npc, &path).unwrap();
                    let current = value_at(&project, &npc, &path).unwrap();
                    let len = match &current {
                        Value::List(items) => items.len(),
                        _ => 0,
                    };
                    let cmd = Command::InsertListItem {
                        target: npc.clone(),
                        path,
                        index: next(len + 1),
                        value: new_item,
                    };
                    if cmd.validate(&project).is_ok() {
                        cmd.apply(&mut project, &mut refs).unwrap();
                        stack.push(cmd, false);
                    }
                }
                _ => {
                    if stack.can_undo() {
                        stack.undo(&mut project, &mut refs).unwrap();
                    } else if stack.can_redo() {
                        stack.redo(&mut project, &mut refs).unwrap();
                    }
                }
            }
            assert_index_consistent(&project, &refs);
        }

        while stack.can_undo() {
            stack.undo(&mut project, &mut refs).unwrap();
            assert_index_consistent(&project, &refs);
        }
        while stack.can_redo() {
            stack.redo(&mut project, &mut refs).unwrap();
            assert_index_consistent(&project, &refs);
        }
    }
}
