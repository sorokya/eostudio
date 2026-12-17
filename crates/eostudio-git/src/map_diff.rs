//! Semantic map diff: header, tile and entity changes between two parsed
//! schema-driven map documents.

use std::collections::BTreeMap;

use eostudio_core::map_model::{
    MapDocument, entity_coord, entity_layer_records, enum_value_i32, sign_text,
};
use eostudio_core::record::{Record, RefValue, Value};
use eostudio_core::schema::{EntityLayerDef, Role, Schema};

use crate::diff::EditStatus;

/// A single header field change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapFieldChange {
    pub field: String,
    pub label: String,
    pub before: String,
    pub after: String,
}

/// A tile change on one graphic layer or a grid (tile-spec) layer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapTileChange {
    pub layer: String,
    pub x: i32,
    pub y: i32,
    pub before: Option<i32>,
    pub after: Option<i32>,
}

/// The kind of map entity that changed.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum MapEntityKind {
    Spawn,
    Item,
    Warp,
    Door,
    Sign,
    Custom(String),
}

/// An entity change at one map position.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapEntityChange {
    pub kind: MapEntityKind,
    pub x: i32,
    pub y: i32,
    pub before: Option<String>,
    pub after: Option<String>,
}

/// The complete semantic difference between two map versions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapDiff {
    pub status: EditStatus,
    pub name: String,
    pub header: Vec<MapFieldChange>,
    pub tiles: Vec<MapTileChange>,
    pub entities: Vec<MapEntityChange>,
}

impl MapDiff {
    /// Whether there are no header, tile or entity changes.
    pub fn is_empty(&self) -> bool {
        self.header.is_empty() && self.tiles.is_empty() && self.entities.is_empty()
    }
}

fn map_name(document: &MapDocument, schema: &Schema) -> String {
    eostudio_core::map_model::map_name(document, schema)
        .trim()
        .to_owned()
}

/// Compares two parsed maps. Either side may be `None` for an added or deleted map.
pub fn diff_maps(schema: &Schema, old: Option<&MapDocument>, new: Option<&MapDocument>) -> MapDiff {
    match (old, new) {
        (None, None) => MapDiff {
            status: EditStatus::Added,
            name: String::new(),
            header: Vec::new(),
            tiles: Vec::new(),
            entities: Vec::new(),
        },
        (None, Some(new)) | (Some(new), None) => {
            let status = if old.is_none() {
                EditStatus::Added
            } else {
                EditStatus::Deleted
            };
            MapDiff {
                status,
                name: map_name(new, schema),
                header: Vec::new(),
                tiles: Vec::new(),
                entities: Vec::new(),
            }
        }
        (Some(old), Some(new)) => {
            let new_name = map_name(new, schema);
            let old_name = map_name(old, schema);
            let name = if !new_name.is_empty() {
                new_name
            } else {
                old_name
            };
            MapDiff {
                status: EditStatus::Modified,
                name,
                header: diff_header(schema, old, new),
                tiles: diff_tiles(schema, old, new),
                entities: diff_entities(schema, old, new),
            }
        }
    }
}

fn format_ref(reference: &RefValue) -> String {
    match reference {
        RefValue::None => String::new(),
        RefValue::Key(key) => key.to_string(),
        RefValue::Dangling(id) => id.to_string(),
    }
}

fn format_value(value: &Value) -> String {
    match value {
        Value::Int(number) => number.to_string(),
        Value::Str(text) => text.clone(),
        Value::Bool(flag) => flag.to_string(),
        Value::Enum(label) => label.clone(),
        Value::Ref(reference) => format_ref(reference),
        Value::List(values) => {
            let items: Vec<String> = values.iter().map(format_value).collect();
            format!("[{}]", items.join(", "))
        }
        Value::Struct(record) => {
            let fields: Vec<String> = record
                .iter()
                .map(|(name, value)| format!("{name}={}", format_value(value)))
                .collect();
            format!("{{{}}}", fields.join(" "))
        }
    }
}

fn diff_header(schema: &Schema, old: &MapDocument, new: &MapDocument) -> Vec<MapFieldChange> {
    let mut out = Vec::new();
    for field in &schema.fields {
        let before = old
            .header
            .get(&field.name)
            .map(format_value)
            .unwrap_or_default();
        let after = new
            .header
            .get(&field.name)
            .map(format_value)
            .unwrap_or_default();
        if before != after {
            out.push(MapFieldChange {
                field: field.name.clone(),
                label: field
                    .hints
                    .label
                    .clone()
                    .unwrap_or_else(|| field.name.clone()),
                before,
                after,
            });
        }
    }
    out
}

fn diff_tiles(schema: &Schema, old: &MapDocument, new: &MapDocument) -> Vec<MapTileChange> {
    let mut out = Vec::new();
    let Some(map_schema) = &schema.map else {
        return out;
    };
    for def in &map_schema.graphic_layers {
        let layer_tiles = |document: &MapDocument| -> BTreeMap<(i32, i32), i32> {
            let mut tiles = BTreeMap::new();
            if let Some(layer) = document.graphic_layers.get(&def.key) {
                for row in &layer.rows {
                    for tile in &row.tiles {
                        if tile.graphic != 0 {
                            tiles.insert((tile.x, row.y), tile.graphic);
                        }
                    }
                }
            }
            tiles
        };
        let before = layer_tiles(old);
        let after = layer_tiles(new);
        let mut keys: BTreeMap<(i32, i32), ()> = BTreeMap::new();
        keys.extend(before.keys().map(|key| (*key, ())));
        keys.extend(after.keys().map(|key| (*key, ())));
        for ((x, y), ()) in keys {
            let old_tile = before.get(&(x, y)).copied();
            let new_tile = after.get(&(x, y)).copied();
            if old_tile != new_tile {
                out.push(MapTileChange {
                    layer: def.key.clone(),
                    x,
                    y,
                    before: old_tile,
                    after: new_tile,
                });
            }
        }
    }
    for def in &map_schema.grid_layers {
        let grid_tiles = |document: &MapDocument| -> BTreeMap<(i32, i32), i32> {
            let mut tiles = BTreeMap::new();
            if let Some(grid) = document.grid_layers.get(&def.key) {
                for row in &grid.rows {
                    for tile in &row.tiles {
                        tiles.insert(
                            (tile.x, row.y),
                            enum_value_i32(schema, &def.enum_name, &tile.value),
                        );
                    }
                }
            }
            tiles
        };
        let before = grid_tiles(old);
        let after = grid_tiles(new);
        let mut keys: BTreeMap<(i32, i32), ()> = BTreeMap::new();
        keys.extend(before.keys().map(|key| (*key, ())));
        keys.extend(after.keys().map(|key| (*key, ())));
        for ((x, y), ()) in keys {
            let old_tile = before.get(&(x, y)).copied();
            let new_tile = after.get(&(x, y)).copied();
            if old_tile != new_tile {
                out.push(MapTileChange {
                    layer: def.key.clone(),
                    x,
                    y,
                    before: old_tile,
                    after: new_tile,
                });
            }
        }
    }
    out
}

fn entity_kind(layer: &EntityLayerDef) -> MapEntityKind {
    match layer.role.as_deref() {
        Some("npc_spawn") => MapEntityKind::Spawn,
        Some("item_spawn") => MapEntityKind::Item,
        Some("warp") => MapEntityKind::Warp,
        Some("door_key") => MapEntityKind::Door,
        Some("sign") => MapEntityKind::Sign,
        _ => MapEntityKind::Custom(layer.key.clone()),
    }
}

fn entity_text(layer: &EntityLayerDef, record: &Record) -> String {
    if layer.role.as_deref() == Some("sign") {
        let sign = sign_text(record);
        if let Some((raw, title_length)) = sign.raw {
            return format!("raw title_length={title_length} text={raw:?}");
        }
        return format!("title={:?} message={:?}", sign.title, sign.message);
    }
    let skip: Vec<&str> = layer
        .fields
        .iter()
        .filter(|field| {
            field
                .roles
                .iter()
                .any(|role| matches!(role, Role::CoordX(_) | Role::CoordY(_)))
        })
        .map(|field| field.name.as_str())
        .collect();
    let mut parts = Vec::new();
    for field in &layer.fields {
        if skip.contains(&field.name.as_str()) {
            continue;
        }
        let Some(value) = record.get(&field.name) else {
            continue;
        };
        parts.push(format!("{}={}", field.name, format_value(value)));
    }
    parts.join(" ")
}

type EntityMap = BTreeMap<(usize, i32, i32), Vec<String>>;

fn collect_entities(schema: &Schema, map: &MapDocument) -> (Vec<MapEntityKind>, EntityMap) {
    let mut out: EntityMap = BTreeMap::new();
    let mut kinds = Vec::new();
    let Some(map_schema) = &schema.map else {
        return (kinds, out);
    };
    for (layer_index, layer) in map_schema.entity_layers.iter().enumerate() {
        kinds.push(entity_kind(layer));
        for record in entity_layer_records(map, &layer.key) {
            let Some((x, y)) = entity_coord(&layer.fields, record) else {
                continue;
            };
            out.entry((layer_index, x, y))
                .or_default()
                .push(entity_text(layer, record));
        }
    }
    for details in out.values_mut() {
        details.sort();
    }
    (kinds, out)
}

fn join_details(details: Option<&Vec<String>>) -> Option<String> {
    details.map(|details| details.join("; "))
}

fn diff_entities(schema: &Schema, old: &MapDocument, new: &MapDocument) -> Vec<MapEntityChange> {
    let (before_kinds, before) = collect_entities(schema, old);
    let (after_kinds, after) = collect_entities(schema, new);
    let mut keys: BTreeMap<(usize, i32, i32), ()> = BTreeMap::new();
    keys.extend(before.keys().map(|key| (*key, ())));
    keys.extend(after.keys().map(|key| (*key, ())));
    let mut out = Vec::new();
    for (layer_index, x, y) in keys.into_keys() {
        let old_details = before.get(&(layer_index, x, y));
        let new_details = after.get(&(layer_index, x, y));
        if old_details != new_details {
            let kind = after_kinds
                .get(layer_index)
                .or_else(|| before_kinds.get(layer_index))
                .cloned()
                .unwrap_or(MapEntityKind::Custom(String::new()));
            out.push(MapEntityChange {
                kind,
                x,
                y,
                before: join_details(old_details),
                after: join_details(new_details),
            });
        }
    }
    let _ = (after_kinds, before_kinds);
    out
}
