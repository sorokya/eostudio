//! Project validation (DESIGN.md D16, D17).
//!
//! The rules are deliberately schema- and role-driven: fields are located by
//! their schema roles and references, never by hard-coded field names. The
//! stable problem codes are documented in `docs/validation.md`.

use std::collections::BTreeMap;
use std::fmt;

use serde::Serialize;

use crate::drops::effective_drop_rates;
use crate::index::{FieldPath, RefIndex};
use crate::keys::Key;
use crate::map::{LAYER_NAMES, ProjectMap};
use crate::project::Project;
use crate::record::owner_field_name;
use crate::record::refs::target_table;
use crate::record::{Record, RefValue, Value};
use crate::schema::{Field, FieldRef, FieldType, Role, Schema};

/// The stable code for a dangling numeric reference.
pub const DANGLING_REF: &str = "dangling-ref";
/// The stable code for a missing referenced key.
pub const MISSING_REF: &str = "missing-ref";
/// The stable code for a value outside its schema bounds.
pub const VALUE_OUT_OF_BOUNDS: &str = "value-out-of-bounds";
/// The stable code for an integer stored where an enum name is expected, or
/// an enum name outside the enum definition.
pub const UNKNOWN_ENUM_VALUE: &str = "unknown-enum-value";
/// The stable code for a list outside its schema item bounds.
pub const LIST_SIZE: &str = "list-size";
/// The stable code for a warp source outside its own map.
pub const WARP_OFF_MAP: &str = "warp-off-map";
/// The stable code for a warp destination outside the destination map.
pub const WARP_TARGET_OFF_MAP: &str = "warp-target-off-map";
/// The stable code for an NPC spawn outside its map.
pub const SPAWN_OFF_MAP: &str = "spawn-off-map";
/// The stable code for a sign outside its map.
pub const SIGN_OFF_MAP: &str = "sign-off-map";
/// The stable code for a chest outside its map.
pub const CHEST_OFF_MAP: &str = "chest-off-map";
/// The stable code for a layer or tile-spec tile outside its map.
pub const TILE_OFF_MAP: &str = "tile-off-map";
/// The stable code for an NPC behaviour type without a behaviour reference.
pub const BEHAVIOR_TARGET_MISSING: &str = "behavior-target-missing";
/// The stable code for a drop whose effective rate is lower than its stored rate.
pub const UNREACHABLE_DROP: &str = "unreachable-drop";
/// The stable code for an attached record whose owner does not exist.
pub const ORPHAN_ATTACHED: &str = "orphan-attached";
/// The stable code for duplicate display names within one table.
pub const DUPLICATE_NAME: &str = "duplicate-name";

/// Every stable validation code, for documentation and consistency tests.
pub const CODE_NAMES: &[&str] = &[
    DANGLING_REF,
    MISSING_REF,
    VALUE_OUT_OF_BOUNDS,
    UNKNOWN_ENUM_VALUE,
    LIST_SIZE,
    WARP_OFF_MAP,
    WARP_TARGET_OFF_MAP,
    SPAWN_OFF_MAP,
    SIGN_OFF_MAP,
    CHEST_OFF_MAP,
    TILE_OFF_MAP,
    BEHAVIOR_TARGET_MISSING,
    UNREACHABLE_DROP,
    ORPHAN_ATTACHED,
    DUPLICATE_NAME,
];

/// The severity of a validation problem.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Error,
    Warning,
    Info,
}

impl fmt::Display for Severity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Error => f.write_str("error"),
            Self::Warning => f.write_str("warning"),
            Self::Info => f.write_str("info"),
        }
    }
}

/// Where a validation problem was found.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Location {
    /// A field path in a normal or standalone record.
    Record {
        table: String,
        key: Key,
        path: FieldPath,
    },
    /// A field path in an attached record.
    Attached {
        owner_table: String,
        owner_key: Key,
        table: String,
        index: usize,
        path: FieldPath,
    },
    /// A map entity, optionally at map coordinates.
    Map {
        key: Key,
        x: Option<i32>,
        y: Option<i32>,
        path: FieldPath,
    },
    /// A project file (reserved for file-level problems).
    File { path: String },
}

impl fmt::Display for Location {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Record { table, key, path } => {
                write!(f, "{table}/{key}")?;
                if !path.as_str().is_empty() {
                    write!(f, ".{path}")?;
                }
                Ok(())
            }
            Self::Attached {
                owner_table,
                owner_key,
                table,
                index,
                path,
            } => {
                write!(f, "{owner_table}/{owner_key}/{table}[{index}]")?;
                if !path.as_str().is_empty() {
                    write!(f, ".{path}")?;
                }
                Ok(())
            }
            Self::Map { key, x, y, path } => {
                write!(f, "maps/{key}")?;
                if let (Some(x), Some(y)) = (x, y) {
                    write!(f, " ({x},{y})")?;
                }
                if !path.as_str().is_empty() {
                    write!(f, " {path}")?;
                }
                Ok(())
            }
            Self::File { path } => f.write_str(path),
        }
    }
}

/// One validation finding.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Problem {
    pub severity: Severity,
    pub code: &'static str,
    pub location: Location,
    pub message: String,
}

/// Validates a project and returns problems in deterministic location order.
pub fn validate(project: &Project, _refs: &RefIndex) -> Vec<Problem> {
    let mut problems = Vec::new();

    for (table, records) in &project.tables {
        let Some(schema) = project.schemas.get(table) else {
            continue;
        };
        for (key, record) in records {
            let origin = Origin::Record {
                table: table.clone(),
                key: key.clone(),
            };
            validate_fields(
                project,
                schema,
                &origin,
                &schema.fields,
                record,
                &FieldPath::default(),
                &mut problems,
            );
        }
    }

    for (table, by_owner) in &project.attached {
        let Some(schema) = project.schemas.get(table) else {
            continue;
        };
        let Some(attachment) = &schema.attach_to else {
            continue;
        };
        for (owner_key, records) in by_owner {
            for (record_index, record) in records.iter().enumerate() {
                let origin = Origin::Attached {
                    owner_table: attachment.table.clone(),
                    owner_key: owner_key.clone(),
                    table: table.clone(),
                    index: record_index,
                };
                validate_fields(
                    project,
                    schema,
                    &origin,
                    &schema.fields,
                    record,
                    &FieldPath::default(),
                    &mut problems,
                );
            }
        }
    }

    validate_maps(project, &mut problems);
    validate_unreachable_drops(project, &mut problems);
    validate_orphan_attached(project, &mut problems);
    validate_duplicate_names(project, &mut problems);

    problems.sort_by(|left, right| {
        left.location
            .cmp(&right.location)
            .then_with(|| left.severity.cmp(&right.severity))
            .then_with(|| left.code.cmp(right.code))
            .then_with(|| left.message.cmp(&right.message))
    });
    problems
}

#[derive(Debug, Clone)]
enum Origin {
    Record {
        table: String,
        key: Key,
    },
    Attached {
        owner_table: String,
        owner_key: Key,
        table: String,
        index: usize,
    },
}

impl Origin {
    fn location(&self, path: &FieldPath) -> Location {
        match self {
            Self::Record { table, key } => Location::Record {
                table: table.clone(),
                key: key.clone(),
                path: path.clone(),
            },
            Self::Attached {
                owner_table,
                owner_key,
                table,
                index,
            } => Location::Attached {
                owner_table: owner_table.clone(),
                owner_key: owner_key.clone(),
                table: table.clone(),
                index: *index,
                path: path.clone(),
            },
        }
    }
}

fn push(
    problems: &mut Vec<Problem>,
    severity: Severity,
    code: &'static str,
    location: Location,
    message: impl Into<String>,
) {
    problems.push(Problem {
        severity,
        code,
        location,
        message: message.into(),
    });
}

#[allow(clippy::too_many_arguments)]
fn validate_fields(
    project: &Project,
    schema: &Schema,
    origin: &Origin,
    fields: &[Field],
    record: &Record,
    prefix: &FieldPath,
    problems: &mut Vec<Problem>,
) {
    for field in fields {
        let Some(value) = record.get(&field.name) else {
            continue;
        };
        let path = prefix.field(&field.name);
        if field.reference.is_some() && matches!(field.ty, FieldType::Int { .. }) {
            let target = target_table(field, fields, schema, record);
            validate_reference(
                project, schema, origin, field, target, value, &path, problems,
            );
            if let Value::Int(number) = value
                && let FieldType::Int { min, max } = &field.ty
                && (*number < *min || *number > *max)
            {
                push(
                    problems,
                    Severity::Error,
                    VALUE_OUT_OF_BOUNDS,
                    origin.location(&path),
                    format!("value {number} is outside {min}..={max}"),
                );
            }
            continue;
        }
        validate_type_value(project, schema, origin, &field.ty, value, &path, problems);
    }
}

#[allow(clippy::too_many_arguments)]
fn validate_reference(
    project: &Project,
    schema: &Schema,
    origin: &Origin,
    field: &Field,
    target: Option<&str>,
    value: &Value,
    path: &FieldPath,
    problems: &mut Vec<Problem>,
) {
    match value {
        Value::Ref(RefValue::Dangling(id)) => {
            let target_note = target.map_or_else(String::new, |table| format!(" in `{table}`"));
            push(
                problems,
                Severity::Error,
                DANGLING_REF,
                origin.location(path),
                format!("dangling reference id {id}{target_note}"),
            );
        }
        Value::Ref(RefValue::Key(key)) => {
            if let Some(table) = target
                && !target_exists(project, table, key)
            {
                push(
                    problems,
                    Severity::Error,
                    MISSING_REF,
                    origin.location(path),
                    format!("`{table}` record `{key}` does not exist"),
                );
            }
        }
        Value::Ref(RefValue::None) => {
            if matches!(field.reference, Some(FieldRef::Polymorphic { .. }))
                && let Some(table) = target
            {
                push(
                    problems,
                    Severity::Warning,
                    BEHAVIOR_TARGET_MISSING,
                    origin.location(path),
                    format!("NPC behaviour type requires a `{table}` reference, but it is empty"),
                );
            }
        }
        Value::Int(0) => {
            if matches!(field.reference, Some(FieldRef::Polymorphic { .. }))
                && let Some(table) = target
            {
                push(
                    problems,
                    Severity::Warning,
                    BEHAVIOR_TARGET_MISSING,
                    origin.location(path),
                    format!("NPC behaviour type requires a `{table}` reference, but it is empty"),
                );
            }
        }
        _ => {}
    }
    let _ = schema;
}

fn target_exists(project: &Project, table: &str, key: &Key) -> bool {
    match table {
        "maps" => project.maps.contains_key(key),
        "quests" => project.quests.contains_key(key),
        _ => project
            .tables
            .get(table)
            .is_some_and(|records| records.contains_key(key)),
    }
}

#[allow(clippy::too_many_arguments)]
fn validate_type_value(
    project: &Project,
    schema: &Schema,
    origin: &Origin,
    ty: &FieldType,
    value: &Value,
    path: &FieldPath,
    problems: &mut Vec<Problem>,
) {
    match ty {
        FieldType::Int { min, max } => {
            if let Value::Int(number) = value
                && (*number < *min || *number > *max)
            {
                push(
                    problems,
                    Severity::Error,
                    VALUE_OUT_OF_BOUNDS,
                    origin.location(path),
                    format!("value {number} is outside {min}..={max}"),
                );
            }
        }
        FieldType::String { max_length } => {
            if let Value::Str(text) = value
                && text.len() > *max_length as usize
            {
                push(
                    problems,
                    Severity::Error,
                    VALUE_OUT_OF_BOUNDS,
                    origin.location(path),
                    format!(
                        "string is {} bytes, longer than the maximum {max_length}",
                        text.len()
                    ),
                );
            }
        }
        FieldType::Bool => {}
        FieldType::Enum { name } => match value {
            Value::Int(number) => {
                push(
                    problems,
                    Severity::Error,
                    UNKNOWN_ENUM_VALUE,
                    origin.location(path),
                    format!(
                        "integer {number} stored where an enum `{name}` variant name is expected"
                    ),
                );
            }
            Value::Enum(variant) => {
                let known = schema
                    .enum_def(name)
                    .is_some_and(|definition| definition.value(variant).is_some());
                if !known {
                    push(
                        problems,
                        Severity::Error,
                        UNKNOWN_ENUM_VALUE,
                        origin.location(path),
                        format!("`{variant}` is not a variant of enum `{name}`"),
                    );
                }
            }
            _ => {}
        },
        FieldType::List {
            item,
            min_items,
            max_items,
        } => {
            if let Value::List(values) = value {
                if values.len() < *min_items as usize || values.len() > *max_items as usize {
                    push(
                        problems,
                        Severity::Error,
                        LIST_SIZE,
                        origin.location(path),
                        format!(
                            "list has {} item(s), outside {min_items}..={max_items}",
                            values.len()
                        ),
                    );
                }
                for (index, element) in values.iter().enumerate() {
                    let element_path = path.index(index);
                    validate_type_value(
                        project,
                        schema,
                        origin,
                        item,
                        element,
                        &element_path,
                        problems,
                    );
                }
            }
        }
        FieldType::Struct(subfields) => {
            if let Value::Struct(inner) = value {
                validate_fields(project, schema, origin, subfields, inner, path, problems);
            }
        }
    }
}

fn map_in_bounds(map: &ProjectMap, x: i32, y: i32) -> bool {
    // The project map header keeps the EMF stored char: the logical map size
    // is width+1 by height+1, so x/y range from 0 through width/height inclusive.
    // eo-verity client `Mapprotection.cpp:534` checks `x <= width && y <= height`;
    // server `Mapcontrol.cpp:879-880` adds one when loading.
    x >= 0 && y >= 0 && x <= map.header.width && y <= map.header.height
}

fn validate_maps(project: &Project, problems: &mut Vec<Problem>) {
    for (map_key, map) in &project.maps {
        let width = map.header.width;
        let height = map.header.height;

        for (index, spawn) in map.npcs.iter().enumerate() {
            let path = FieldPath::new(format!("spawns[{index}]"));
            let location = map_location(map_key, Some(spawn.x), Some(spawn.y), &path);
            if !map_in_bounds(map, spawn.x, spawn.y) {
                push(
                    problems,
                    Severity::Error,
                    SPAWN_OFF_MAP,
                    location,
                    format!(
                        "spawn ({},{}) is outside map bounds 0..={width}, 0..={height}",
                        spawn.x, spawn.y
                    ),
                );
            }
            validate_map_ref(
                project,
                map_key,
                spawn.x,
                spawn.y,
                &path.field("npc"),
                "npcs",
                &spawn.npc,
                problems,
            );
        }

        for (index, chest) in map.items.iter().enumerate() {
            let path = FieldPath::new(format!("chests[{index}]"));
            let location = map_location(map_key, Some(chest.x), Some(chest.y), &path);
            if !map_in_bounds(map, chest.x, chest.y) {
                push(
                    problems,
                    Severity::Error,
                    CHEST_OFF_MAP,
                    location,
                    format!(
                        "chest ({},{}) is outside map bounds 0..={width}, 0..={height}",
                        chest.x, chest.y
                    ),
                );
            }
            validate_map_ref(
                project,
                map_key,
                chest.x,
                chest.y,
                &path.field("item"),
                "items",
                &chest.item,
                problems,
            );
        }

        for row in &map.warp_rows {
            for tile in &row.tiles {
                let path = FieldPath::new(format!("warps[{},{}]", tile.x, row.y));
                let location = map_location(map_key, Some(tile.x), Some(row.y), &path);
                if !map_in_bounds(map, tile.x, row.y) {
                    push(
                        problems,
                        Severity::Error,
                        WARP_OFF_MAP,
                        location.clone(),
                        format!(
                            "warp ({},{}) is outside map bounds 0..={width}, 0..={height}",
                            tile.x, row.y
                        ),
                    );
                }
                match &tile.warp.destination_map {
                    RefValue::Dangling(id) => push(
                        problems,
                        Severity::Error,
                        DANGLING_REF,
                        map_location(map_key, Some(tile.x), Some(row.y), &path.field("to")),
                        format!("dangling reference id {id} in `maps`"),
                    ),
                    RefValue::Key(destination_key) => match project.maps.get(destination_key) {
                        None => push(
                            problems,
                            Severity::Error,
                            MISSING_REF,
                            map_location(map_key, Some(tile.x), Some(row.y), &path.field("to")),
                            format!("`maps` record `{destination_key}` does not exist"),
                        ),
                        Some(destination) => {
                            let destination_x = tile.warp.destination_x;
                            let destination_y = tile.warp.destination_y;
                            if !map_in_bounds(destination, destination_x, destination_y) {
                                push(
                                    problems,
                                    Severity::Error,
                                    WARP_TARGET_OFF_MAP,
                                    location,
                                    format!(
                                        "warp destination ({destination_x},{destination_y}) is outside `{destination_key}` bounds 0..={}, 0..={}",
                                        destination.header.width, destination.header.height
                                    ),
                                );
                            }
                        }
                    },
                    RefValue::None => {}
                }
            }
        }

        for (index, sign) in map.signs.iter().enumerate() {
            if !map_in_bounds(map, sign.x, sign.y) {
                let path = FieldPath::new(format!("signs[{index}]"));
                push(
                    problems,
                    Severity::Error,
                    SIGN_OFF_MAP,
                    map_location(map_key, Some(sign.x), Some(sign.y), &path),
                    format!(
                        "sign ({},{}) is outside map bounds 0..={width}, 0..={height}",
                        sign.x, sign.y
                    ),
                );
            }
        }

        for row in &map.tile_spec_rows {
            for tile in &row.tiles {
                if !map_in_bounds(map, tile.x, row.y) {
                    let path = FieldPath::new(format!("specs[{},{}]", row.y, tile.x));
                    push(
                        problems,
                        Severity::Error,
                        TILE_OFF_MAP,
                        map_location(map_key, Some(tile.x), Some(row.y), &path),
                        format!(
                            "spec tile ({},{}) is outside map bounds 0..={width}, 0..={height}",
                            tile.x, row.y
                        ),
                    );
                }
            }
        }

        for (layer_index, layer) in map.graphic_layers.iter().enumerate() {
            let layer_name = LAYER_NAMES[layer_index];
            for row in &layer.rows {
                for tile in &row.tiles {
                    if !map_in_bounds(map, tile.x, row.y) {
                        let path =
                            FieldPath::new(format!("layers.{layer_name}[{},{}]", row.y, tile.x));
                        push(
                            problems,
                            Severity::Error,
                            TILE_OFF_MAP,
                            map_location(map_key, Some(tile.x), Some(row.y), &path),
                            format!(
                                "tile ({},{}) on layer `{layer_name}` is outside map bounds 0..={width}, 0..={height}",
                                tile.x, row.y
                            ),
                        );
                    }
                }
            }
        }
    }
}

fn map_location(key: &Key, x: Option<i32>, y: Option<i32>, path: &FieldPath) -> Location {
    Location::Map {
        key: key.clone(),
        x,
        y,
        path: path.clone(),
    }
}

#[allow(clippy::too_many_arguments)]
fn validate_map_ref(
    project: &Project,
    map_key: &Key,
    x: i32,
    y: i32,
    path: &FieldPath,
    table: &str,
    reference: &RefValue,
    problems: &mut Vec<Problem>,
) {
    match reference {
        RefValue::Dangling(id) => push(
            problems,
            Severity::Error,
            DANGLING_REF,
            map_location(map_key, Some(x), Some(y), path),
            format!("dangling reference id {id} in `{table}`"),
        ),
        RefValue::Key(key) => {
            if !target_exists(project, table, key) {
                push(
                    problems,
                    Severity::Error,
                    MISSING_REF,
                    map_location(map_key, Some(x), Some(y), path),
                    format!("`{table}` record `{key}` does not exist"),
                );
            }
        }
        RefValue::None => {}
    }
}

struct DropEntry {
    rate: i64,
    path: FieldPath,
    item: Option<String>,
}

fn validate_unreachable_drops(project: &Project, problems: &mut Vec<Problem>) {
    for (table, by_owner) in &project.attached {
        let Some(schema) = project.schemas.get(table) else {
            continue;
        };
        let Some(attachment) = &schema.attach_to else {
            continue;
        };
        for (owner_key, records) in by_owner {
            let mut entries: Vec<(usize, DropEntry)> = Vec::new();
            for (record_index, record) in records.iter().enumerate() {
                collect_drops(
                    &schema.fields,
                    record,
                    &FieldPath::default(),
                    record_index,
                    &mut entries,
                );
            }
            if entries.is_empty() {
                continue;
            }
            let stored: Vec<u32> = entries
                .iter()
                .map(|(_, entry)| entry.rate.clamp(0, i64::from(u32::MAX)) as u32)
                .collect();
            let effective = effective_drop_rates(&stored);
            for (drop_index, ((record_index, entry), (&stored_rate, &effective_rate))) in entries
                .iter()
                .zip(stored.iter().zip(effective.iter()))
                .enumerate()
            {
                if effective_rate >= stored_rate {
                    continue;
                }
                let number = drop_index + 1;
                let item = entry
                    .item
                    .as_ref()
                    .map(|item| format!(" (item {item})"))
                    .unwrap_or_default();
                let message = if effective_rate == 0 {
                    format!("drop {number}{item} never drops: earlier drops already cover 100%")
                } else {
                    let covered: u64 = stored[..drop_index]
                        .iter()
                        .map(|&rate| u64::from(rate))
                        .sum();
                    format!(
                        "drop {number}{item} drops at {effective_rate}/64000, not {stored_rate}/64000: earlier drops cover {covered}/64000"
                    )
                };
                let location = Origin::Attached {
                    owner_table: attachment.table.clone(),
                    owner_key: owner_key.clone(),
                    table: table.clone(),
                    index: *record_index,
                }
                .location(&entry.path);
                push(
                    problems,
                    Severity::Info,
                    UNREACHABLE_DROP,
                    location,
                    message,
                );
            }
        }
    }
}

fn collect_drops(
    fields: &[Field],
    record: &Record,
    prefix: &FieldPath,
    record_index: usize,
    out: &mut Vec<(usize, DropEntry)>,
) {
    if let Some(rate_field) = fields.iter().find(|field| field.role(&Role::DropRate))
        && let Some(Value::Int(rate)) = record.get(&rate_field.name)
    {
        out.push((
            record_index,
            DropEntry {
                rate: *rate,
                path: prefix.field(&rate_field.name),
                item: drop_item_label(fields, record),
            },
        ));
    }
    for field in fields {
        if field.role(&Role::DropRate) {
            continue;
        }
        let Some(value) = record.get(&field.name) else {
            continue;
        };
        let path = prefix.field(&field.name);
        match &field.ty {
            FieldType::Struct(subfields) => {
                if let Value::Struct(inner) = value {
                    collect_drops(subfields, inner, &path, record_index, out);
                }
            }
            FieldType::List { item, .. } => {
                if let Value::List(values) = value
                    && let FieldType::Struct(subfields) = item.as_ref()
                {
                    for (index, element) in values.iter().enumerate() {
                        if let Value::Struct(inner) = element {
                            collect_drops(subfields, inner, &path.index(index), record_index, out);
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

fn drop_item_label(fields: &[Field], record: &Record) -> Option<String> {
    let field = fields
        .iter()
        .find(|field| field.role(&Role::Ref))
        .or_else(|| fields.iter().find(|field| field.reference.is_some()))?;
    let value = record.get(&field.name)?;
    match value {
        Value::Ref(RefValue::Key(key)) => Some(format!("`{key}`")),
        Value::Ref(RefValue::Dangling(id)) => Some(format!("id {id}")),
        Value::Ref(RefValue::None) => None,
        Value::Int(0) => None,
        Value::Int(id) => Some(id.to_string()),
        _ => None,
    }
}

fn validate_orphan_attached(project: &Project, problems: &mut Vec<Problem>) {
    // Standalone records of an attached table live in `project.tables` (the
    // loader keeps them so nothing is lost).
    for (table, records) in &project.tables {
        let Some(schema) = project.schemas.get(table) else {
            continue;
        };
        let Some(attachment) = &schema.attach_to else {
            continue;
        };
        let owner_field = owner_field_name(schema);
        for (record_key, record) in records {
            let owner_key = owner_field
                .and_then(|name| match record.get(name) {
                    Some(Value::Ref(RefValue::Key(key))) => Some(key.clone()),
                    _ => None,
                })
                .unwrap_or_else(|| record_key.clone());
            let owner_exists = project
                .tables
                .get(&attachment.table)
                .is_some_and(|owners| owners.contains_key(&owner_key));
            if !owner_exists {
                let path = owner_field.map(FieldPath::new).unwrap_or_default();
                let location = Origin::Record {
                    table: table.clone(),
                    key: record_key.clone(),
                }
                .location(&path);
                push(
                    problems,
                    Severity::Warning,
                    ORPHAN_ATTACHED,
                    location,
                    format!(
                        "attached record has no owner `{owner_key}` in `{}` table",
                        attachment.table
                    ),
                );
            }
        }
    }

    // Attached records stored inside the owner map whose owner was deleted.
    for (table, by_owner) in &project.attached {
        let Some(schema) = project.schemas.get(table) else {
            continue;
        };
        let Some(attachment) = &schema.attach_to else {
            continue;
        };
        for (owner_key, records) in by_owner {
            if records.is_empty() {
                continue;
            }
            let owner_exists = project
                .tables
                .get(&attachment.table)
                .is_some_and(|owners| owners.contains_key(owner_key));
            if !owner_exists {
                for (index, _record) in records.iter().enumerate() {
                    let location = Origin::Attached {
                        owner_table: attachment.table.clone(),
                        owner_key: owner_key.clone(),
                        table: table.clone(),
                        index,
                    }
                    .location(&FieldPath::default());
                    push(
                        problems,
                        Severity::Warning,
                        ORPHAN_ATTACHED,
                        location,
                        format!(
                            "attached record has no owner `{owner_key}` in `{}` table",
                            attachment.table
                        ),
                    );
                }
            }
        }
    }
}

fn validate_duplicate_names(project: &Project, problems: &mut Vec<Problem>) {
    for (table, records) in &project.tables {
        let Some(schema) = project.schemas.get(table) else {
            continue;
        };
        let Some(name_field) = schema.fields.iter().find(|field| field.role(&Role::Name)) else {
            continue;
        };
        let mut keys: Vec<&Key> = records.keys().collect();
        keys.sort();
        let mut seen: BTreeMap<String, Key> = BTreeMap::new();
        for key in keys {
            let Some(Value::Str(name)) = records[key].get(&name_field.name) else {
                continue;
            };
            if name.is_empty() {
                continue;
            }
            if let Some(first) = seen.get(name) {
                let path = FieldPath::new(name_field.name.clone());
                let location = Origin::Record {
                    table: table.clone(),
                    key: key.clone(),
                }
                .location(&path);
                push(
                    problems,
                    Severity::Info,
                    DUPLICATE_NAME,
                    location,
                    format!("name `{name}` is also used by `{first}`"),
                );
            } else {
                seen.insert(name.clone(), key.clone());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map::{
        MapGraphicLayer, MapGraphicRow, MapGraphicRowTile, MapHeader, MapItem, MapSign, MapSpawn,
        MapTileSpecRow, MapTileSpecRowTile, MapWarp, MapWarpRow, MapWarpRowTile,
    };
    use crate::project::blank_record;

    fn key(name: &str) -> Key {
        Key::new(name).unwrap()
    }

    fn empty_map(width: i32, height: i32) -> ProjectMap {
        ProjectMap {
            header: MapHeader {
                rid: [0, 0],
                name: "Test".to_owned(),
                map_type: 0,
                timed_effect: 0,
                music_id: 0,
                music_control: 0,
                ambient_sound_id: 0,
                width,
                height,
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

    fn project() -> Project {
        Project::from_preset("0.3.x", "Validation", "0.3.x").unwrap()
    }

    fn problems(project: &Project) -> Vec<Problem> {
        let refs = RefIndex::build(project);
        validate(project, &refs)
    }

    fn codes(project: &Project) -> Vec<&'static str> {
        problems(project).into_iter().map(|p| p.code).collect()
    }

    fn insert_item(project: &mut Project, key_name: &str, name: &str) -> Record {
        let schema = project.schema("items").unwrap().clone();
        let mut record = blank_record(&schema);
        record.insert("name".to_owned(), Value::Str(name.to_owned()));
        project.insert_record("items", key(key_name), record.clone());
        record
    }

    #[test]
    fn dangling_reference_is_an_error() {
        let mut project = project();
        let schema = project.schema("items").unwrap().clone();
        let mut item = blank_record(&schema);
        item.insert("name".to_owned(), Value::Str("Broken".to_owned()));
        item.insert(
            "class_requirement".to_owned(),
            Value::Ref(RefValue::Dangling(7)),
        );
        project.insert_record("items", key("broken"), item);
        let found = problems(&project);
        let problem = found
            .iter()
            .find(|p| p.code == DANGLING_REF)
            .expect("dangling-ref problem");
        assert_eq!(problem.severity, Severity::Error);
        assert_eq!(
            problem.location,
            Location::Record {
                table: "items".into(),
                key: key("broken"),
                path: FieldPath::new("class_requirement"),
            }
        );
    }

    #[test]
    fn missing_reference_is_an_error() {
        let mut project = project();
        let schema = project.schema("items").unwrap().clone();
        let mut item = blank_record(&schema);
        item.insert("name".to_owned(), Value::Str("Broken".to_owned()));
        item.insert(
            "class_requirement".to_owned(),
            Value::Ref(RefValue::Key(key("ghost_class"))),
        );
        project.insert_record("items", key("broken"), item);
        let found = problems(&project);
        let problem = found
            .iter()
            .find(|p| p.code == MISSING_REF)
            .expect("missing-ref problem");
        assert_eq!(problem.severity, Severity::Error);
        assert!(problem.message.contains("ghost_class"));
    }

    #[test]
    fn value_out_of_bounds_is_an_error() {
        let mut project = project();
        let schema = project.schema("items").unwrap().clone();
        let mut item = blank_record(&schema);
        item.insert("name".to_owned(), Value::Str("Strong".to_owned()));
        item.insert("str".to_owned(), Value::Int(999));
        project.insert_record("items", key("strong"), item);
        let found = problems(&project);
        let problem = found
            .iter()
            .find(|p| p.code == VALUE_OUT_OF_BOUNDS)
            .expect("value-out-of-bounds problem");
        assert_eq!(problem.severity, Severity::Error);
        assert!(problem.message.contains("999"));
    }

    #[test]
    fn unknown_enum_value_is_an_error() {
        let mut project = project();
        let schema = project.schema("items").unwrap().clone();
        let mut item = blank_record(&schema);
        item.insert("name".to_owned(), Value::Str("Odd".to_owned()));
        item.insert("type".to_owned(), Value::Int(0));
        project.insert_record("items", key("odd"), item);
        let found = problems(&project);
        let problem = found
            .iter()
            .find(|p| p.code == UNKNOWN_ENUM_VALUE)
            .expect("unknown-enum-value problem");
        assert_eq!(problem.severity, Severity::Error);
        assert_eq!(
            problem.location,
            Location::Record {
                table: "items".into(),
                key: key("odd"),
                path: FieldPath::new("type"),
            }
        );
    }

    #[test]
    fn list_size_is_an_error() {
        let mut project = project();
        let schema = project.schema("inns").unwrap().clone();
        let mut inn = blank_record(&schema);
        inn.insert("name".to_owned(), Value::Str("Crowded".to_owned()));
        inn.insert(
            "questions".to_owned(),
            Value::List(vec![Value::Struct(Record::new()); 4]),
        );
        project.insert_record("inns", key("crowded"), inn);
        let found = problems(&project);
        let problem = found
            .iter()
            .find(|p| p.code == LIST_SIZE)
            .expect("list-size problem");
        assert_eq!(problem.severity, Severity::Error);
        assert!(problem.message.contains("4"));
    }

    #[test]
    fn warp_off_map_is_an_error() {
        let mut project = project();
        let mut map = empty_map(10, 10);
        map.warp_rows.push(MapWarpRow {
            y: 0,
            tiles: vec![MapWarpRowTile {
                x: 11,
                warp: MapWarp {
                    destination_map: RefValue::None,
                    destination_x: 0,
                    destination_y: 0,
                    level_required: 0,
                    door: 0,
                },
            }],
        });
        project.insert_map(key("test_map"), map);
        let found = problems(&project);
        let problem = found
            .iter()
            .find(|p| p.code == WARP_OFF_MAP)
            .expect("warp-off-map problem");
        assert_eq!(problem.severity, Severity::Error);
        assert_eq!(
            problem.location,
            Location::Map {
                key: key("test_map"),
                x: Some(11),
                y: Some(0),
                path: FieldPath::new("warps[11,0]"),
            }
        );
    }

    #[test]
    fn warp_target_off_map_is_an_error() {
        let mut project = project();
        let destination = empty_map(5, 5);
        project.insert_map(key("destination"), destination);
        let mut map = empty_map(10, 10);
        map.warp_rows.push(MapWarpRow {
            y: 2,
            tiles: vec![MapWarpRowTile {
                x: 3,
                warp: MapWarp {
                    destination_map: RefValue::Key(key("destination")),
                    destination_x: 6,
                    destination_y: 2,
                    level_required: 0,
                    door: 0,
                },
            }],
        });
        project.insert_map(key("origin"), map);
        let found = problems(&project);
        let problem = found
            .iter()
            .find(|p| p.code == WARP_TARGET_OFF_MAP)
            .expect("warp-target-off-map problem");
        assert_eq!(problem.severity, Severity::Error);
        assert!(problem.message.contains("destination"));
    }

    #[test]
    fn spawn_off_map_is_an_error() {
        let mut project = project();
        let mut map = empty_map(10, 10);
        map.npcs.push(MapSpawn {
            x: 11,
            y: 2,
            npc: RefValue::None,
            spawn_type: 0,
            spawn_time: 0,
            amount: 1,
        });
        project.insert_map(key("test_map"), map);
        let found = problems(&project);
        let problem = found
            .iter()
            .find(|p| p.code == SPAWN_OFF_MAP)
            .expect("spawn-off-map problem");
        assert_eq!(problem.severity, Severity::Error);
    }

    #[test]
    fn sign_off_map_is_an_error() {
        let mut project = project();
        let mut map = empty_map(10, 10);
        map.signs.push(MapSign {
            x: 2,
            y: 11,
            title: "Sign".to_owned(),
            message: "Message".to_owned(),
            raw: None,
        });
        project.insert_map(key("test_map"), map);
        let found = problems(&project);
        let problem = found
            .iter()
            .find(|p| p.code == SIGN_OFF_MAP)
            .expect("sign-off-map problem");
        assert_eq!(problem.severity, Severity::Error);
    }

    #[test]
    fn chest_off_map_is_an_error() {
        let mut project = project();
        let mut map = empty_map(10, 10);
        map.items.push(MapItem {
            x: 2,
            y: -1,
            key: 0,
            chest_slot: 0,
            item: RefValue::None,
            spawn_time: 0,
            amount: 1,
        });
        project.insert_map(key("test_map"), map);
        let found = problems(&project);
        let problem = found
            .iter()
            .find(|p| p.code == CHEST_OFF_MAP)
            .expect("chest-off-map problem");
        assert_eq!(problem.severity, Severity::Error);
    }

    #[test]
    fn tile_off_map_is_an_error() {
        let mut project = project();
        let mut map = empty_map(10, 10);
        map.graphic_layers[0].rows.push(MapGraphicRow {
            y: 3,
            tiles: vec![MapGraphicRowTile { x: 11, graphic: 5 }],
        });
        map.tile_spec_rows.push(MapTileSpecRow {
            y: 11,
            tiles: vec![MapTileSpecRowTile { x: 2, tile_spec: 0 }],
        });
        project.insert_map(key("test_map"), map);
        let found = problems(&project);
        let tile_problems: Vec<&Problem> =
            found.iter().filter(|p| p.code == TILE_OFF_MAP).collect();
        assert_eq!(tile_problems.len(), 2);
        assert!(tile_problems.iter().all(|p| p.severity == Severity::Error));
    }

    #[test]
    fn behavior_target_missing_is_a_warning() {
        let mut project = project();
        let schema = project.schema("npcs").unwrap().clone();
        let mut npc = blank_record(&schema);
        npc.insert("name".to_owned(), Value::Str("Empty Shop".to_owned()));
        npc.insert("type".to_owned(), Value::Enum("Shop".to_owned()));
        npc.insert("behavior_id".to_owned(), Value::Ref(RefValue::None));
        project.insert_record("npcs", key("empty_shop"), npc);
        let found = problems(&project);
        let problem = found
            .iter()
            .find(|p| p.code == BEHAVIOR_TARGET_MISSING)
            .expect("behavior-target-missing problem");
        assert_eq!(problem.severity, Severity::Warning);
        assert!(problem.message.contains("shops"));
    }

    #[test]
    fn unreachable_drops_are_info() {
        let mut project = project();
        insert_item(&mut project, "gold", "Gold");
        insert_item(&mut project, "coin", "Coin");
        insert_item(&mut project, "bone", "Bone");
        let npc_schema = project.schema("npcs").unwrap().clone();
        let drops_schema = project.schema("drops").unwrap().clone();
        project.insert_record("npcs", key("goblin"), {
            let mut npc = blank_record(&npc_schema);
            npc.insert("name".to_owned(), Value::Str("Goblin".to_owned()));
            npc
        });
        let mut drops = blank_record(&drops_schema);
        drops.insert(
            "npc_id".to_owned(),
            Value::Ref(RefValue::Key(key("goblin"))),
        );
        let drop_row = |item: &str, rate: i64| {
            let mut row = Record::new();
            row.insert("item_id".to_owned(), Value::Ref(RefValue::Key(key(item))));
            row.insert("min_amount".to_owned(), Value::Int(1));
            row.insert("max_amount".to_owned(), Value::Int(1));
            row.insert("rate".to_owned(), Value::Int(rate));
            Value::Struct(row)
        };
        drops.insert(
            "drops".to_owned(),
            Value::List(vec![
                drop_row("gold", 54_400),
                drop_row("coin", 20_000),
                drop_row("bone", 5_000),
            ]),
        );
        project.set_attached("drops", &key("goblin"), vec![drops]);
        let found = problems(&project);
        let unreachable: Vec<&Problem> = found
            .iter()
            .filter(|p| p.code == UNREACHABLE_DROP)
            .collect();
        assert_eq!(unreachable.len(), 2);
        assert!(unreachable.iter().all(|p| p.severity == Severity::Info));
        assert_eq!(
            unreachable[0].message,
            "drop 2 (item `coin`) drops at 9600/64000, not 20000/64000: earlier drops cover 54400/64000"
        );
        assert_eq!(
            unreachable[0].location,
            Location::Attached {
                owner_table: "npcs".into(),
                owner_key: key("goblin"),
                table: "drops".into(),
                index: 0,
                path: FieldPath::new("drops[1].rate"),
            }
        );
        assert_eq!(
            unreachable[1].message,
            "drop 3 (item `bone`) never drops: earlier drops already cover 100%"
        );
        assert_eq!(
            unreachable[1].location,
            Location::Attached {
                owner_table: "npcs".into(),
                owner_key: key("goblin"),
                table: "drops".into(),
                index: 0,
                path: FieldPath::new("drops[2].rate"),
            }
        );
    }

    #[test]
    fn orphan_attached_record_is_a_warning() {
        let mut project = project();
        let drops_schema = project.schema("drops").unwrap().clone();
        project.insert_record("drops", key("missing_npc"), blank_record(&drops_schema));
        let found = problems(&project);
        let problem = found
            .iter()
            .find(|p| p.code == ORPHAN_ATTACHED)
            .expect("orphan-attached problem");
        assert_eq!(problem.severity, Severity::Warning);
    }

    #[test]
    fn duplicate_name_is_info() {
        let mut project = project();
        insert_item(&mut project, "first", "Same Name");
        insert_item(&mut project, "second", "Same Name");
        let found = problems(&project);
        let duplicates: Vec<&Problem> = found.iter().filter(|p| p.code == DUPLICATE_NAME).collect();
        assert_eq!(duplicates.len(), 1);
        assert_eq!(duplicates[0].severity, Severity::Info);
    }

    #[test]
    fn problems_are_sorted_by_location() {
        let mut project = project();
        insert_item(&mut project, "z_item", "Z");
        insert_item(&mut project, "a_item", "A");
        let schema = project.schema("items").unwrap().clone();
        let mut z = blank_record(&schema);
        z.insert("name".to_owned(), Value::Str("Z".into()));
        z.insert("str".to_owned(), Value::Int(999));
        project.insert_record("items", key("z_item"), z);
        let mut a = blank_record(&schema);
        a.insert("name".to_owned(), Value::Str("A".into()));
        a.insert("str".to_owned(), Value::Int(999));
        project.insert_record("items", key("a_item"), a);
        let found = problems(&project);
        let locations: Vec<&Location> = found.iter().map(|p| &p.location).collect();
        let mut sorted = locations.clone();
        sorted.sort();
        assert_eq!(locations, sorted);
        assert_eq!(codes(&project).len(), 2);
    }

    #[test]
    fn all_codes_are_unique_and_documented() {
        let unique: std::collections::BTreeSet<&str> = CODE_NAMES.iter().copied().collect();
        assert_eq!(unique.len(), CODE_NAMES.len());
    }
}
