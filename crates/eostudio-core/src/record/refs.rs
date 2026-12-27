//! Converting numeric reference ids to keys and back.

use thiserror::Error;

use crate::keys::Key;
use crate::schema::{Field, FieldRef, FieldType, Schema};

use super::value::{Record, RefValue, Value};

/// An error converting reference keys back to numeric ids.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum RefError {
    /// A key does not exist in the target table.
    #[error("field `{path}`: unknown key `{key}` in table `{table}`")]
    UnknownKey {
        path: String,
        table: String,
        key: Key,
    },
    /// A polymorphic reference's discriminant has no mapped table.
    #[error("field `{path}`: discriminatory field `{by}` has no target table for its value")]
    UnmappedPolymorphic { path: String, by: String },
    /// An id does not fit the target binary field.
    #[error("field `{path}`: id {id} does not fit the target field")]
    IdOutOfRange { path: String, id: u32 },
    /// A sign title is too long for the EO char title-length field.
    #[error("field `{path}`: title length {length} does not fit the target field")]
    SignTitleTooLong { path: String, length: usize },
}

/// Converts reference fields in a decoded record from numeric ids to keys.
///
/// Id 0 becomes [`RefValue::None`]. An id with no matching record becomes
/// [`RefValue::Dangling`]. Fields whose polymorphic `by` enum value maps to no
/// table are left as `Value::Int`.
pub fn ids_to_refs(
    record: &Record,
    schema: &Schema,
    lookup: &dyn Fn(&str, u32) -> Option<Key>,
) -> Record {
    convert_record_to_refs(record, &schema.fields, schema, lookup, "")
}

/// Converts reference fields of a record whose fields are not the schema's
/// top-level fields (for example a map entity layer record).
pub fn ids_to_refs_fields(
    record: &Record,
    fields: &[Field],
    schema: &Schema,
    lookup: &dyn Fn(&str, u32) -> Option<Key>,
) -> Record {
    convert_record_to_refs(record, fields, schema, lookup, "")
}

/// Converts reference fields in a project record from keys back to numeric ids.
///
/// Unknown keys are an error naming the field path. `Dangling` ids are written
/// back unchanged. Fields whose polymorphic `by` enum value maps to no table
/// are expected to stay as integers and are left unchanged.
pub fn refs_to_ids(
    record: &Record,
    schema: &Schema,
    lookup: &dyn Fn(&str, &Key) -> Option<u32>,
) -> Result<Record, RefError> {
    convert_record_to_ids(record, &schema.fields, schema, lookup, "")
}

/// Converts reference keys of a record whose fields are not the schema's
/// top-level fields back to numeric ids.
pub fn refs_to_ids_fields(
    record: &Record,
    fields: &[Field],
    schema: &Schema,
    lookup: &dyn Fn(&str, &Key) -> Option<u32>,
) -> Result<Record, RefError> {
    convert_record_to_ids(record, fields, schema, lookup, "")
}

fn join_path(prefix: &str, name: &str) -> String {
    if prefix.is_empty() {
        name.to_owned()
    } else {
        format!("{prefix}.{name}")
    }
}

fn join_index(prefix: &str, index: usize) -> String {
    format!("{prefix}[{index}]")
}

/// Looks up the target table of a field in this scope.
pub(crate) fn target_table<'a>(
    field: &'a Field,
    scope_fields: &[Field],
    schema: &'a Schema,
    record: &Record,
) -> Option<&'a str> {
    match field.reference.as_ref()? {
        FieldRef::Table(table) => Some(table.as_str()),
        FieldRef::Polymorphic { by, map } => {
            let by_field = scope_fields
                .iter()
                .find(|candidate| candidate.name == *by)?;
            let FieldType::Enum { name: enum_name } = &by_field.ty else {
                return None;
            };
            let value = record.get(by)?;
            let variant = match value {
                Value::Enum(variant) => variant.clone(),
                Value::Int(number) => schema
                    .enum_def(enum_name)?
                    .variant(*number)
                    .map(str::to_owned)?,
                _ => return None,
            };
            map.get(&variant).map(String::as_str)
        }
    }
}

fn convert_record_to_refs(
    record: &Record,
    fields: &[Field],
    schema: &Schema,
    lookup: &dyn Fn(&str, u32) -> Option<Key>,
    prefix: &str,
) -> Record {
    // Find the target table up front so that borrowing the record for the
    // discriminant and then mutating the copy is straightforward.
    let mut targets: Vec<Option<String>> = Vec::with_capacity(fields.len());
    for field in fields {
        let target = target_table(field, fields, schema, record).map(str::to_owned);
        targets.push(target);
    }

    let mut out = record.clone();
    for (field, target) in fields.iter().zip(targets.iter()) {
        let Some(value) = record.get(&field.name) else {
            continue;
        };
        let path = join_path(prefix, &field.name);
        let converted =
            convert_value_to_refs(value, field, target.as_deref(), schema, lookup, &path);
        out.insert(field.name.clone(), converted);
    }
    out
}

fn convert_value_to_refs(
    value: &Value,
    field: &Field,
    target: Option<&str>,
    schema: &Schema,
    lookup: &dyn Fn(&str, u32) -> Option<Key>,
    path: &str,
) -> Value {
    if let Some(table) = target
        && field.reference.is_some()
        && matches!(field.ty, FieldType::Int { .. })
    {
        return match value {
            Value::Int(id) => int_to_ref(*id, table, lookup),
            other => other.clone(),
        };
    }
    if let (FieldType::List { item, .. }, Value::List(values)) = (&field.ty, value)
        && let Some(FieldRef::Table(table)) = &field.element_reference
        && matches!(item.as_ref(), FieldType::Int { .. })
    {
        return Value::List(
            values
                .iter()
                .map(|element| match element {
                    Value::Int(id) => int_to_ref(*id, table, lookup),
                    other => other.clone(),
                })
                .collect(),
        );
    }
    match &field.ty {
        FieldType::Struct(subfields) => match value {
            Value::Struct(inner) => Value::Struct(convert_record_to_refs(
                inner, subfields, schema, lookup, path,
            )),
            other => other.clone(),
        },
        FieldType::List { item, .. } => match value {
            Value::List(values) => {
                let converted = values
                    .iter()
                    .enumerate()
                    .map(|(index, element)| {
                        let element_path = join_index(path, index);
                        convert_type_to_refs(element, item, schema, lookup, &element_path)
                    })
                    .collect();
                Value::List(converted)
            }
            other => other.clone(),
        },
        _ => value.clone(),
    }
}

fn convert_type_to_refs(
    value: &Value,
    ty: &FieldType,
    schema: &Schema,
    lookup: &dyn Fn(&str, u32) -> Option<Key>,
    path: &str,
) -> Value {
    match ty {
        FieldType::Struct(subfields) => match value {
            Value::Struct(inner) => Value::Struct(convert_record_to_refs(
                inner, subfields, schema, lookup, path,
            )),
            other => other.clone(),
        },
        FieldType::List { item, .. } => match value {
            Value::List(values) => Value::List(
                values
                    .iter()
                    .enumerate()
                    .map(|(index, element)| {
                        convert_type_to_refs(
                            element,
                            item,
                            schema,
                            lookup,
                            &join_index(path, index),
                        )
                    })
                    .collect(),
            ),
            other => other.clone(),
        },
        _ => value.clone(),
    }
}

fn int_to_ref(id: i64, table: &str, lookup: &dyn Fn(&str, u32) -> Option<Key>) -> Value {
    if id == 0 {
        return Value::Ref(RefValue::None);
    }
    let Ok(id) = u32::try_from(id) else {
        return Value::Int(id);
    };
    match lookup(table, id) {
        Some(key) => Value::Ref(RefValue::Key(key)),
        None => Value::Ref(RefValue::Dangling(id)),
    }
}

fn convert_record_to_ids(
    record: &Record,
    fields: &[Field],
    schema: &Schema,
    lookup: &dyn Fn(&str, &Key) -> Option<u32>,
    prefix: &str,
) -> Result<Record, RefError> {
    let mut targets: Vec<Option<String>> = Vec::with_capacity(fields.len());
    for field in fields {
        let target = target_table(field, fields, schema, record).map(str::to_owned);
        targets.push(target);
    }

    let mut out = record.clone();
    for (field, target) in fields.iter().zip(targets.iter()) {
        let Some(value) = record.get(&field.name) else {
            continue;
        };
        let path = join_path(prefix, &field.name);
        let converted =
            convert_value_to_ids(value, field, target.as_deref(), schema, lookup, &path)?;
        out.insert(field.name.clone(), converted);
    }
    Ok(out)
}

fn convert_value_to_ids(
    value: &Value,
    field: &Field,
    target: Option<&str>,
    schema: &Schema,
    lookup: &dyn Fn(&str, &Key) -> Option<u32>,
    path: &str,
) -> Result<Value, RefError> {
    if field.reference.is_some() && matches!(field.ty, FieldType::Int { .. }) {
        return match value {
            Value::Ref(RefValue::None) => Ok(Value::Int(0)),
            Value::Ref(RefValue::Dangling(id)) => Ok(Value::Int(i64::from(*id))),
            Value::Ref(RefValue::Key(key)) => {
                let Some(table) = target else {
                    let by = match field.reference.as_ref() {
                        Some(FieldRef::Polymorphic { by, .. }) => by.clone(),
                        _ => String::new(),
                    };
                    return Err(RefError::UnmappedPolymorphic {
                        path: path.to_owned(),
                        by,
                    });
                };
                match lookup(table, key) {
                    Some(id) => Ok(Value::Int(i64::from(id))),
                    None => Err(RefError::UnknownKey {
                        path: path.to_owned(),
                        table: table.to_owned(),
                        key: key.clone(),
                    }),
                }
            }
            Value::Int(id) => Ok(Value::Int(*id)),
            other => Ok(other.clone()),
        };
    }
    if let (FieldType::List { item, .. }, Value::List(values)) = (&field.ty, value)
        && let Some(FieldRef::Table(table)) = &field.element_reference
        && matches!(item.as_ref(), FieldType::Int { .. })
    {
        let mut converted = Vec::with_capacity(values.len());
        for (index, element) in values.iter().enumerate() {
            let element_path = join_index(path, index);
            let converted_value = match element {
                Value::Ref(RefValue::None) => Value::Int(0),
                Value::Ref(RefValue::Dangling(id)) => Value::Int(i64::from(*id)),
                Value::Ref(RefValue::Key(key)) => match lookup(table, key) {
                    Some(id) => Value::Int(i64::from(id)),
                    None => {
                        return Err(RefError::UnknownKey {
                            path: element_path,
                            table: table.clone(),
                            key: key.clone(),
                        });
                    }
                },
                Value::Int(id) => Value::Int(*id),
                other => other.clone(),
            };
            converted.push(converted_value);
        }
        return Ok(Value::List(converted));
    }
    match &field.ty {
        FieldType::Struct(subfields) => match value {
            Value::Struct(inner) => Ok(Value::Struct(convert_record_to_ids(
                inner, subfields, schema, lookup, path,
            )?)),
            other => Ok(other.clone()),
        },
        FieldType::List { item, .. } => match value {
            Value::List(values) => {
                let mut converted = Vec::with_capacity(values.len());
                for (index, element) in values.iter().enumerate() {
                    converted.push(convert_type_to_ids(
                        element,
                        item,
                        schema,
                        lookup,
                        &join_index(path, index),
                    )?);
                }
                Ok(Value::List(converted))
            }
            other => Ok(other.clone()),
        },
        _ => Ok(value.clone()),
    }
}

fn convert_type_to_ids(
    value: &Value,
    ty: &FieldType,
    schema: &Schema,
    lookup: &dyn Fn(&str, &Key) -> Option<u32>,
    path: &str,
) -> Result<Value, RefError> {
    match ty {
        FieldType::Struct(subfields) => match value {
            Value::Struct(inner) => Ok(Value::Struct(convert_record_to_ids(
                inner, subfields, schema, lookup, path,
            )?)),
            other => Ok(other.clone()),
        },
        FieldType::List { item, .. } => match value {
            Value::List(values) => {
                let mut converted = Vec::with_capacity(values.len());
                for (index, element) in values.iter().enumerate() {
                    converted.push(convert_type_to_ids(
                        element,
                        item,
                        schema,
                        lookup,
                        &join_index(path, index),
                    )?);
                }
                Ok(Value::List(converted))
            }
            other => Ok(other.clone()),
        },
        _ => Ok(value.clone()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::Project;
    use crate::record::{Value, record_from_toml, record_to_toml};

    fn key(name: &str) -> Key {
        Key::new(name).unwrap()
    }

    #[test]
    fn primitive_list_element_references_convert_to_and_from_ids() {
        let project = Project::from_preset("0.3.x", "Element refs").unwrap();
        let schema = project.schema("skill_masters").unwrap();
        let mut row = Record::new();
        row.insert("skill_id".into(), Value::Int(5));
        row.insert(
            "skill_requirements".into(),
            Value::List(vec![
                Value::Int(2),
                Value::Int(0),
                Value::Int(99),
                Value::Int(0),
            ]),
        );
        let mut record = Record::new();
        record.insert("skills".into(), Value::List(vec![Value::Struct(row)]));

        let lookup = |table: &str, id: u32| (table == "spells" && id == 2).then(|| key("heal"));
        let refs = ids_to_refs(&record, schema, &lookup);
        let Value::List(rows) = &refs["skills"] else {
            panic!("skills list");
        };
        let Value::Struct(row) = &rows[0] else {
            panic!("skill row");
        };
        assert_eq!(
            row["skill_requirements"],
            Value::List(vec![
                Value::Ref(RefValue::Key(key("heal"))),
                Value::Ref(RefValue::None),
                Value::Ref(RefValue::Dangling(99)),
                Value::Ref(RefValue::None),
            ])
        );

        let heal = key("heal");
        let reverse =
            |table: &str, target: &Key| (table == "spells" && target == &heal).then_some(2);
        let numeric = refs_to_ids(&refs, schema, &reverse).unwrap();
        let Value::List(rows) = &numeric["skills"] else {
            panic!("skills list");
        };
        let Value::Struct(row) = &rows[0] else {
            panic!("skill row");
        };
        assert_eq!(
            row["skill_requirements"],
            Value::List(vec![
                Value::Int(2),
                Value::Int(0),
                Value::Int(99),
                Value::Int(0),
            ])
        );
    }

    #[test]
    fn linked_primitive_list_elements_round_trip_through_toml() {
        let project = Project::from_preset("0.3.x", "Element TOML").unwrap();
        let schema = project.schema("skill_masters").unwrap();
        let mut row = Record::new();
        row.insert(
            "skill_requirements".into(),
            Value::List(vec![
                Value::Ref(RefValue::Key(key("heal"))),
                Value::Ref(RefValue::None),
                Value::Ref(RefValue::Dangling(99)),
                Value::Ref(RefValue::Key(key("heal"))),
            ]),
        );
        let mut record = crate::record::default_record(schema);
        record.insert("skills".into(), Value::List(vec![Value::Struct(row)]));
        let text = record_to_toml(schema, &record, &[]);
        assert!(
            text.contains("skill_requirements = [\"heal\", \"\", 99, \"heal\"]"),
            "{text}"
        );
        let (loaded, _) = record_from_toml(schema, &text, &[]).expect("loaded record");
        let Value::List(rows) = &loaded["skills"] else {
            panic!("skills list");
        };
        let Value::Struct(row) = &rows[0] else {
            panic!("skill row");
        };
        assert_eq!(
            row["skill_requirements"],
            Value::List(vec![
                Value::Ref(RefValue::Key(key("heal"))),
                Value::Ref(RefValue::None),
                Value::Ref(RefValue::Dangling(99)),
                Value::Ref(RefValue::Key(key("heal"))),
            ])
        );
    }
}
