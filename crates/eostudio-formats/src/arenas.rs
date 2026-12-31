//! Shared arena format helpers.
//!
//! Canonical arena records hold the time between rounds in 1/16-second ticks,
//! so both the original server's 1.5625-second ticks (`eo-verity
//! server/src/arenas/ArenaFile.h:48-63`) and EOSERV/REOSERV integer seconds
//! convert exactly. The formats write their own units and report rounding in
//! the loss report.

use std::collections::BTreeMap;

use eostudio_core::keys::Key;
use eostudio_core::map_model::{map_height, map_width};
use eostudio_core::project::Project;
use eostudio_core::record::{Record, RefValue, Value};
use eostudio_core::schema::{Field, FieldType, Role, Schema};

/// Schema table name for arenas.
pub const TABLE: &str = "arenas";
/// Original server arena pub file (`pub/dta001.eaf`).
pub const EAF_FILE: &str = "pub/dta001.eaf";
/// EOSERV/etheos `arenas.ini`.
pub const EOSERV_FILE: &str = "arenas.ini";
/// REOSERV `config/Arenas.ron`.
pub const REOSERV_FILE: &str = "config/Arenas.ron";

/// Canonical ticks per real second.
pub const TICKS_PER_SECOND: i64 = 16;
/// Canonical ticks per original-server second (1.5625 real seconds).
pub const TICKS_PER_EAF_SECOND: i64 = 25;
/// Largest time the EAF one-byte spawn_time field holds.
pub const EAF_MAX_SPAWN_TIME: i64 = 252;
/// Largest canonical time value (252 * 25 ticks = 393.75 seconds).
pub const MAX_TICKS: i64 = EAF_MAX_SPAWN_TIME * TICKS_PER_EAF_SECOND;
/// Largest number of places an arena file holds.
pub const MAX_PLACES: usize = 252;

/// Whether a format-owned arena file (`file` is its output path) should be
/// written: the project has at least one arena (even if every one is disabled
/// or dropped by the target), or that file was imported and must round-trip
/// even when empty. Without this, a project with no arenas built into an
/// existing server folder would overwrite its arena file with an empty one.
pub fn should_write_file(project: &Project, file: &str) -> bool {
    project
        .tables
        .get(TABLE)
        .is_some_and(|records| !records.is_empty())
        || project.manifest.file_was_imported(file)
}

/// One waiting tile and its arena tile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Place {
    pub from_x: i64,
    pub from_y: i64,
    pub to_x: i64,
    pub to_y: i64,
}

/// One arena record's numeric format fields, independent of project keys.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArenaSpec {
    pub map_id: i64,
    pub enabled: bool,
    pub time_ticks: i64,
    pub fighters: i64,
    pub places: Vec<Place>,
}

fn role_field<'a>(schema: &'a Schema, role: &Role) -> Option<&'a Field> {
    schema.fields.iter().find(|field| field.role(role))
}

fn role_field_in<'a>(fields: &'a [Field], role: &Role) -> Option<&'a Field> {
    fields.iter().find(|field| field.role(role))
}

fn value_int(record: &Record, field: Option<&Field>) -> i64 {
    match field.and_then(|field| record.get(&field.name)) {
        Some(Value::Int(value)) => *value,
        Some(Value::Bool(value)) => i64::from(*value),
        _ => 0,
    }
}

fn value_bool(record: &Record, field: Option<&Field>) -> bool {
    match field.and_then(|field| record.get(&field.name)) {
        Some(Value::Bool(value)) => *value,
        Some(Value::Int(value)) => *value != 0,
        _ => false,
    }
}

fn enabled_field(schema: &Schema) -> Option<&Field> {
    schema
        .fields
        .iter()
        .find(|field| field.name == "enabled")
        .or_else(|| {
            schema
                .fields
                .iter()
                .find(|field| matches!(field.ty, FieldType::Bool))
        })
}

/// Reads the numeric fields of one canonical arena record.
pub fn extract(schema: &Schema, record: &Record, map_id: i64) -> ArenaSpec {
    let places_field = role_field(schema, &Role::ArenaPlaces);
    let places = places_field
        .map(|field| extract_places(field, record))
        .unwrap_or_default();
    ArenaSpec {
        map_id,
        enabled: value_bool(record, enabled_field(schema)),
        time_ticks: value_int(record, role_field(schema, &Role::ArenaTime)),
        fighters: value_int(record, role_field(schema, &Role::ArenaFighters)),
        places,
    }
}

fn extract_places(field: &Field, record: &Record) -> Vec<Place> {
    let Some(Value::List(rows)) = record.get(&field.name) else {
        return Vec::new();
    };
    let FieldType::List { item, .. } = &field.ty else {
        return Vec::new();
    };
    let FieldType::Struct(fields) = item.as_ref() else {
        return Vec::new();
    };
    let from_x = role_field_in(fields, &Role::CoordX(Some("from".to_owned())));
    let from_y = role_field_in(fields, &Role::CoordY(Some("from".to_owned())));
    let to_x = role_field_in(fields, &Role::CoordX(Some("to".to_owned())));
    let to_y = role_field_in(fields, &Role::CoordY(Some("to".to_owned())));
    rows.iter()
        .filter_map(|row| match row {
            Value::Struct(place) => Some(Place {
                from_x: value_int(place, from_x),
                from_y: value_int(place, from_y),
                to_x: value_int(place, to_x),
                to_y: value_int(place, to_y),
            }),
            _ => None,
        })
        .collect()
}

/// Builds a canonical arena record for `schema`.
pub fn build_record(schema: &Schema, spec: &ArenaSpec, map_value: Value) -> Record {
    let mut record = eostudio_core::record::default_record(schema);
    if let Some(field) = role_field(schema, &Role::ArenaMap) {
        record.insert(field.name.clone(), map_value);
    }
    if let Some(field) = enabled_field(schema) {
        record.insert(field.name.clone(), Value::Bool(spec.enabled));
    }
    if let Some(field) = role_field(schema, &Role::ArenaTime) {
        record.insert(field.name.clone(), Value::Int(spec.time_ticks));
    }
    if let Some(field) = role_field(schema, &Role::ArenaFighters) {
        record.insert(field.name.clone(), Value::Int(spec.fighters));
    }
    if let Some(field) = role_field(schema, &Role::ArenaPlaces)
        && let FieldType::List { item, .. } = &field.ty
        && let FieldType::Struct(fields) = item.as_ref()
    {
        let from_x = role_field_in(fields, &Role::CoordX(Some("from".to_owned())));
        let from_y = role_field_in(fields, &Role::CoordY(Some("from".to_owned())));
        let to_x = role_field_in(fields, &Role::CoordX(Some("to".to_owned())));
        let to_y = role_field_in(fields, &Role::CoordY(Some("to".to_owned())));
        let rows = spec
            .places
            .iter()
            .map(|place| {
                let mut row = Record::new();
                if let Some(f) = from_x {
                    row.insert(f.name.clone(), Value::Int(place.from_x));
                }
                if let Some(f) = from_y {
                    row.insert(f.name.clone(), Value::Int(place.from_y));
                }
                if let Some(f) = to_x {
                    row.insert(f.name.clone(), Value::Int(place.to_x));
                }
                if let Some(f) = to_y {
                    row.insert(f.name.clone(), Value::Int(place.to_y));
                }
                Value::Struct(row)
            })
            .collect();
        record.insert(field.name.clone(), Value::List(rows));
    }
    record
}

/// Numeric map id of an arena record's map reference, if any.
pub fn arena_map_id(project: &Project, schema: &Schema, record: &Record) -> Option<i64> {
    let field = role_field(schema, &Role::ArenaMap)?;
    match record.get(&field.name)? {
        Value::Ref(RefValue::None) => None,
        Value::Ref(RefValue::Dangling(id)) => Some(i64::from(*id)),
        Value::Ref(RefValue::Key(key)) => project
            .lock
            .table("maps")
            .and_then(|lock| lock.id_of(key))
            .map(i64::from),
        Value::Int(id) => Some(*id),
        _ => None,
    }
}

/// Map reference value for a map id: the project key when that map exists,
/// otherwise the dangling id so nothing is lost.
pub fn map_ref_for_id(project: &Project, map_id: i64) -> Value {
    if map_id <= 0 {
        return Value::Ref(RefValue::None);
    }
    let Ok(id) = u32::try_from(map_id) else {
        return Value::Ref(RefValue::Dangling(0));
    };
    match project
        .lock
        .table("maps")
        .and_then(|lock| lock.key_of(id))
        .filter(|key| project.map_documents.contains_key(*key))
    {
        Some(key) => Value::Ref(RefValue::Key(key.clone())),
        None => Value::Ref(RefValue::Dangling(id)),
    }
}

/// The project map key for a numeric map id.
pub fn map_key_for_id(project: &Project, map_id: i64) -> Option<Key> {
    let id = u32::try_from(map_id).ok()?;
    project
        .lock
        .table("maps")
        .and_then(|lock| lock.key_of(id))
        .filter(|key| project.map_documents.contains_key(*key))
        .cloned()
}

/// Name text used to make an arena key from its map's name.
pub fn arena_key_name(project: &Project, map_id: i64) -> String {
    if let Some(key) = map_key_for_id(project, map_id)
        && let Some(map) = project.map_documents.get(&key)
        && let Some(schema) = project.map_schema()
    {
        let name = eostudio_core::map_model::map_display_name(&key, map, schema);
        if !name.trim().is_empty() {
            return name;
        }
        return key.as_str().to_owned();
    }
    format!("arena {map_id}")
}

/// Map dimensions `(max_x, max_y)` of an arena map id in the project.
pub fn map_bounds_for_id(project: &Project, map_id: i64) -> Option<(i32, i32)> {
    let key = map_key_for_id(project, map_id)?;
    let map = project.map_documents.get(&key)?;
    let schema = project.map_schema()?;
    Some((map_width(map, schema), map_height(map, schema)))
}

/// Whether a tile lies inside a map whose inclusive bounds are `(max_x, max_y)`.
pub fn tile_in_bounds(place: (i64, i64), bounds: (i32, i32)) -> bool {
    place.0 >= 0 && place.1 >= 0 && place.0 <= i64::from(bounds.0) && place.1 <= i64::from(bounds.1)
}

/// Rounds a non-negative integer division to nearest (halves up).
pub fn round_div(value: i64, divisor: i64) -> i64 {
    if value <= 0 || divisor <= 0 {
        return 0;
    }
    (value + divisor / 2) / divisor
}

/// Real whole seconds for a canonical time, and whether it rounded.
pub fn ticks_to_real_seconds(ticks: i64) -> (i64, bool) {
    let seconds = round_div(ticks, TICKS_PER_SECOND);
    (seconds, ticks % TICKS_PER_SECOND != 0)
}

/// Canonical ticks for whole real seconds.
pub fn real_seconds_to_ticks(seconds: i64) -> i64 {
    seconds.saturating_mul(TICKS_PER_SECOND).max(0)
}

/// Original-server spawn_time for a canonical time, and whether it rounded.
pub fn ticks_to_eaf_time(ticks: i64) -> (i64, bool) {
    let spawn = round_div(ticks, TICKS_PER_EAF_SECOND);
    (spawn, ticks % TICKS_PER_EAF_SECOND != 0)
}

/// Canonical ticks for an original-server spawn_time.
pub fn eaf_time_to_ticks(spawn: i64) -> i64 {
    spawn.saturating_mul(TICKS_PER_EAF_SECOND).max(0)
}

/// Formats canonical ticks as seconds, trimming trailing zeros (`93.75`,
/// `60`, `140.625`).
pub fn seconds_text(ticks: i64) -> String {
    let ticks = ticks.max(0);
    let whole = ticks / TICKS_PER_SECOND;
    let frac = ticks % TICKS_PER_SECOND;
    if frac == 0 {
        return whole.to_string();
    }
    // 1/16 has up to four decimal digits.
    let digits = format!("{:04}", frac * 10_000 / TICKS_PER_SECOND);
    let digits = digits.trim_end_matches('0');
    format!("{whole}.{digits}")
}

/// Parses plain seconds (`30`, `93.75`, `1.5625`) into canonical ticks,
/// rounding fractions finer than 1/16 second to the nearest tick.
pub fn parse_seconds_text(text: &str) -> Option<i64> {
    let text = text.trim();
    if text.is_empty() || text.starts_with('-') {
        return None;
    }
    let (whole, frac) = match text.split_once('.') {
        Some((whole, frac)) => (whole, frac),
        None => (text, ""),
    };
    if whole.is_empty() && frac.is_empty() {
        return None;
    }
    if !whole.bytes().all(|byte| byte.is_ascii_digit())
        || !frac.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    let whole_value: i64 = if whole.is_empty() {
        0
    } else {
        whole.parse().ok()?
    };
    let mut ticks = whole_value.checked_mul(TICKS_PER_SECOND)?;
    if !frac.is_empty() {
        // Keep a bounded number of digits (excess digits are ignored only
        // after the rounding digit).
        let take = frac.len().min(8);
        let digits = &frac[..take];
        let frac_value: i64 = digits.parse().ok()?;
        let scale = 10_i64.checked_pow(take as u32)?;
        let scaled = frac_value.checked_mul(TICKS_PER_SECOND)?;
        ticks = ticks.checked_add((scaled + scale / 2) / scale)?;
    }
    Some(ticks)
}

/// Formats canonical ticks as the original server's spawn_time alone (for
/// diagnostics).
pub fn eaf_seconds_text(ticks: i64) -> String {
    let (spawn, _) = ticks_to_eaf_time(ticks);
    seconds_text(eaf_time_to_ticks(spawn))
}

/// Clamp a time to the canonical range and return `(value, clamped)`.
pub fn clamp_ticks(ticks: i64) -> (i64, bool) {
    if ticks < 0 {
        (0, true)
    } else if ticks > MAX_TICKS {
        (MAX_TICKS, true)
    } else {
        (ticks, false)
    }
}

/// Clamps a fighters value to the canonical range.
pub fn clamp_fighters(fighters: i64) -> (i64, bool) {
    if fighters < 0 {
        (0, true)
    } else if fighters > 252 {
        (252, true)
    } else {
        (fighters, false)
    }
}

/// Clamps a tile coordinate to 0..=252.
pub fn clamp_tile(value: i64) -> (i64, bool) {
    if value < 0 {
        (0, true)
    } else if value > 252 {
        (252, true)
    } else {
        (value, false)
    }
}

/// Filters and clamps numeric arena records for the EAF file, returning the
/// records that fit and reporting every loss.
pub fn filter_eaf_records(
    project: &Project,
    schema: &Schema,
    records: Vec<(Key, Record)>,
    losses: &mut crate::loss::LossReport,
) -> Vec<Record> {
    use crate::loss::{LossAction, LossEntry};
    let map_field = role_field(schema, &Role::ArenaMap);
    let time_field = role_field(schema, &Role::ArenaTime);
    let place_list_field = role_field(schema, &Role::ArenaPlaces);
    let inner_fields = place_list_field.and_then(|field| match &field.ty {
        FieldType::List { item, .. } => match item.as_ref() {
            FieldType::Struct(fields) => Some(fields.as_slice()),
            _ => None,
        },
        _ => None,
    });
    let mut seen_maps: std::collections::BTreeSet<i64> = std::collections::BTreeSet::new();
    let mut out = Vec::with_capacity(records.len());
    for (key, mut record) in records {
        let label = key.as_str();
        let map_id = map_field
            .and_then(|field| record.get(&field.name))
            .and_then(|value| match value {
                Value::Int(id) => Some(*id),
                Value::Ref(RefValue::Dangling(id)) => Some(i64::from(*id)),
                Value::Ref(RefValue::Key(key)) => project
                    .lock
                    .table("maps")
                    .and_then(|lock| lock.id_of(key))
                    .map(i64::from),
                _ => None,
            })
            .unwrap_or(0);
        if map_id > 0 && !seen_maps.insert(map_id) {
            losses.push(LossEntry::new(
                "arena-map-twice",
                LossAction::Dropped,
                EAF_FILE,
                TABLE,
                label,
                "map",
                format!(
                    "a second arena on map {map_id} is left out of pub/dta001.eaf; the original server refuses a map named twice"
                ),
            ));
            continue;
        }
        if let Some(field) = time_field
            && let Some(Value::Int(ticks)) = record.get(&field.name).cloned()
        {
            let mut value = ticks;
            if value < 0 {
                value = 0;
            }
            let (spawn, rounded) = ticks_to_eaf_time(value);
            if spawn > EAF_MAX_SPAWN_TIME {
                losses.push(LossEntry::new(
                    "seconds-clamped",
                    LossAction::Normalised,
                    EAF_FILE,
                    TABLE,
                    label,
                    field.name.clone(),
                    format!(
                        "the time between rounds, {} s, is longer than the original's arena file holds; {} s is stored",
                        seconds_text(value),
                        seconds_text(EAF_MAX_SPAWN_TIME * TICKS_PER_EAF_SECOND)
                    ),
                ));
                value = EAF_MAX_SPAWN_TIME * TICKS_PER_EAF_SECOND;
            } else if rounded {
                losses.push(
                    LossEntry::new(
                        "time-rounded",
                        LossAction::Normalised,
                        EAF_FILE,
                        TABLE,
                        label,
                        field.name.clone(),
                        "the original server counts 1.5625-second ticks; the time between rounds is rounded",
                    )
                    .old(seconds_text(value))
                    .new_value(seconds_text(spawn * TICKS_PER_EAF_SECOND)),
                );
                value = spawn * TICKS_PER_EAF_SECOND;
            }
            record.insert(field.name.clone(), Value::Int(value));
        }
        if let (Some(field), Some(inner)) = (place_list_field, inner_fields)
            && let Some(Value::List(rows)) = record.get(&field.name).cloned()
        {
            let from_x = role_field_in(inner, &Role::CoordX(Some("from".to_owned())));
            let from_y = role_field_in(inner, &Role::CoordY(Some("from".to_owned())));
            let to_x = role_field_in(inner, &Role::CoordX(Some("to".to_owned())));
            let to_y = role_field_in(inner, &Role::CoordY(Some("to".to_owned())));
            let bounds = (map_id > 0)
                .then(|| map_bounds_for_id(project, map_id))
                .flatten();
            let mut kept = Vec::with_capacity(rows.len().min(MAX_PLACES));
            for row in rows {
                let Value::Struct(place) = row else {
                    continue;
                };
                let fx = value_int(&place, from_x);
                let fy = value_int(&place, from_y);
                let tx = value_int(&place, to_x);
                let ty = value_int(&place, to_y);
                if let Some(bounds) = bounds
                    && (!tile_in_bounds((fx, fy), bounds) || !tile_in_bounds((tx, ty), bounds))
                {
                    losses.push(LossEntry::new(
                        "place-off-map",
                        LossAction::Dropped,
                        EAF_FILE,
                        TABLE,
                        label,
                        "places",
                        format!(
                            "place ({fx},{fy}) to ({tx},{ty}) points outside map {map_id}; left out of pub/dta001.eaf"
                        ),
                    ));
                    continue;
                }
                if kept.len() == MAX_PLACES {
                    losses.push(LossEntry::new(
                        "places-truncated",
                        LossAction::Dropped,
                        EAF_FILE,
                        TABLE,
                        label,
                        "places",
                        format!(
                            "only the first {MAX_PLACES} places fit in the arena file; the rest are left out"
                        ),
                    ));
                    break;
                }
                kept.push(Value::Struct(place));
            }
            record.insert(field.name.clone(), Value::List(kept));
        }
        out.push(record);
    }
    out
}

/// The five arenas built into the original server (eo-verity
/// `server/src/arenas/BuiltIn.cpp`): map 46 with 8 places, maps 137 and 138
/// with 2 places and block 2, maps 183 and 184 with 5 places.
pub fn builtin_arenas() -> Vec<ArenaSpec> {
    let place = |(from_x, from_y, to_x, to_y): (i64, i64, i64, i64)| Place {
        from_x,
        from_y,
        to_x,
        to_y,
    };
    let main = vec![
        place((11, 44, 12, 24)),
        place((13, 44, 12, 17)),
        place((15, 44, 12, 10)),
        place((17, 44, 18, 24)),
        place((19, 44, 18, 10)),
        place((21, 44, 24, 24)),
        place((23, 44, 24, 17)),
        place((25, 44, 24, 10)),
    ];
    let room = vec![place((17, 9, 14, 10)), place((17, 11, 6, 10))];
    let small = vec![
        place((18, 39, 16, 12)),
        place((20, 39, 16, 28)),
        place((22, 39, 22, 20)),
        place((24, 39, 28, 28)),
        place((26, 39, 28, 12)),
    ];
    let time = eaf_time_to_ticks(60);
    vec![
        ArenaSpec {
            map_id: 46,
            enabled: true,
            time_ticks: time,
            fighters: 4,
            places: main,
        },
        ArenaSpec {
            map_id: 137,
            enabled: true,
            time_ticks: time,
            fighters: 2,
            places: room.clone(),
        },
        ArenaSpec {
            map_id: 138,
            enabled: true,
            time_ticks: time,
            fighters: 2,
            places: room,
        },
        ArenaSpec {
            map_id: 183,
            enabled: true,
            time_ticks: time,
            fighters: 4,
            places: small.clone(),
        },
        ArenaSpec {
            map_id: 184,
            enabled: true,
            time_ticks: time,
            fighters: 4,
            places: small,
        },
    ]
}

/// Imports the original server's built-in arena set into the project.
pub fn import_builtin_arenas(
    project: &mut Project,
    policy: crate::ConflictPolicy,
    conflicts: &mut crate::ConflictCounts,
    warnings: &mut Vec<String>,
    losses: &mut crate::loss::LossReport,
) -> usize {
    if project.schema(TABLE).is_none() {
        return 0;
    }
    let existing: Vec<Key> = project
        .tables
        .get(TABLE)
        .map(|records| records.keys().cloned().collect())
        .unwrap_or_default();
    let mut allocator = eostudio_core::keys::KeyAllocator::new(existing);
    let imported = builtin_arenas()
        .into_iter()
        .map(|spec| (spec.map_id, spec))
        .collect();
    apply_arena_import(
        project,
        imported,
        &mut allocator,
        policy,
        conflicts,
        warnings,
        "original server built-in arenas",
        losses,
    )
}

/// Sorted `(key, map_id, spec)` entries of the project's arenas table.
pub fn project_arenas(project: &Project) -> Vec<(Key, i64, ArenaSpec)> {
    let Some(schema) = project.schema(TABLE) else {
        return Vec::new();
    };
    let Some(records) = project.tables.get(TABLE) else {
        return Vec::new();
    };
    let mut out: Vec<(Key, i64, ArenaSpec)> = Vec::new();
    for (key, record) in records {
        let map_id = arena_map_id(project, schema, record).unwrap_or(0);
        out.push((key.clone(), map_id, extract(schema, record, map_id)));
    }
    // Keep the table's own key order; callers that need map order sort.
    out.sort_by(|left, right| {
        let left_id = project
            .lock
            .table(TABLE)
            .and_then(|lock| lock.id_of(&left.0))
            .unwrap_or(u32::MAX);
        let right_id = project
            .lock
            .table(TABLE)
            .and_then(|lock| lock.id_of(&right.0))
            .unwrap_or(u32::MAX);
        (left_id, &left.0).cmp(&(right_id, &right.0))
    });
    out
}

/// Writes newly imported arena records with conflict handling.
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_arena_import(
    project: &mut Project,
    imported: Vec<(i64, ArenaSpec)>,
    allocator: &mut eostudio_core::keys::KeyAllocator,
    policy: crate::ConflictPolicy,
    conflicts: &mut crate::ConflictCounts,
    warnings: &mut Vec<String>,
    loss_label: &str,
    losses: &mut crate::loss::LossReport,
) -> usize {
    use crate::loss::{LossAction, LossEntry};
    let Some(schema) = project.schema(TABLE).cloned() else {
        return 0;
    };
    let mut count = 0usize;
    let mut seen_maps: BTreeMap<i64, Key> = BTreeMap::new();
    let existing_by_map: BTreeMap<i64, Key> = project_arenas(project)
        .into_iter()
        .filter(|(_, map_id, _)| *map_id > 0)
        .map(|(key, map_id, _)| (map_id, key))
        .collect();
    for (map_id, mut spec) in imported {
        if let Some(first) = seen_maps.get(&map_id) {
            losses.push(LossEntry::new(
                "arena-map-twice",
                LossAction::Dropped,
                loss_label,
                TABLE,
                first.as_str(),
                "map",
                format!("a second arena on map {map_id} is skipped; a map can have one arena"),
            ));
            continue;
        }
        let (ticks, clamped) = clamp_ticks(spec.time_ticks);
        if clamped {
            losses.push(LossEntry::new(
                "time-clamped",
                LossAction::Normalised,
                loss_label,
                TABLE,
                map_id.to_string(),
                "time",
                format!(
                    "time between rounds {} s does not fit the original server's arena file; {} s is stored",
                    seconds_text(spec.time_ticks),
                    seconds_text(ticks)
                ),
            ));
            spec.time_ticks = ticks;
        }
        let (fighters, clamped) = clamp_fighters(spec.fighters);
        if clamped {
            spec.fighters = fighters;
        }
        if spec.places.len() > MAX_PLACES {
            let dropped = spec.places.len() - MAX_PLACES;
            spec.places.truncate(MAX_PLACES);
            losses.push(LossEntry::new(
                "places-truncated",
                LossAction::Dropped,
                loss_label,
                TABLE,
                map_id.to_string(),
                "places",
                format!(
                    "the arena has {} places; the {dropped} after the first {MAX_PLACES} are left out",
                    MAX_PLACES + dropped
                ),
            ));
        }
        let name = arena_key_name(project, map_id);
        let fallback_id = u32::try_from(map_id).unwrap_or(0);
        let existing_key = existing_by_map.get(&map_id).cloned();
        let key = if let Some(existing_key) = existing_key {
            if !conflicts.decide(true, policy) {
                continue;
            }
            existing_key
        } else {
            conflicts.decide(false, policy);
            allocator.allocate(&name, "arena", fallback_id)
        };
        let map_value = map_ref_for_id(project, map_id);
        let record = build_record(&schema, &spec, map_value);
        project.insert_record(TABLE, key.clone(), record);
        seed_arena_lock(project, &key, map_id as u32);
        seen_maps.insert(map_id, key);
        count += 1;
        let _ = warnings;
    }
    count
}

fn seed_arena_lock(project: &mut Project, key: &Key, id: u32) {
    if id == 0 {
        return;
    }
    let _ = crate::conflict::seed_lock(&mut project.lock, TABLE, key, id);
}
