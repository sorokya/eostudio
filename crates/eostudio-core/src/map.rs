//! Project-level map compatibility view and canonical map TOML wrappers.
//!
//! The canonical map model is [`crate::map_model::MapDocument`], keyed by the
//! project's `schema/maps.toml` layers and fields. [`ProjectMap`] below keeps
//! the historical typed shape as a **temporary compatibility view** so the
//! renderer and app compile unchanged until M7 A2 migrates them to the
//! schema-driven model. New code should use [`MapDocument`] and the map schema.

use crate::map_model::MapDocument;
pub use crate::map_model::MapTomlError;
use crate::record::{Record, RefValue, Value};
use crate::schema::{Field, FieldType, Schema, presets};

/// Names of the nine vanilla graphic layers, in EMF file order.
///
/// Temporary compatibility data for consumers A2 migrates; the layer order
/// and definitions now live in `presets/<preset>/maps.toml`.
pub const LAYER_NAMES: [&str; 9] = [
    "ground",
    "objects",
    "overlay",
    "down_wall",
    "right_wall",
    "roof",
    "top",
    "shadow",
    "overlay2",
];

/// The historical map header view (mirrors `EmfHeader`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapHeader {
    pub rid: [i32; 2],
    pub name: String,
    pub map_type: i32,
    pub timed_effect: i32,
    pub music_id: i32,
    pub music_control: i32,
    pub ambient_sound_id: i32,
    pub width: i32,
    pub height: i32,
    pub fill_tile: i32,
    pub map_available: bool,
    pub can_scroll: bool,
    pub relog_x: i32,
    pub relog_y: i32,
    pub reserved_header_byte: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapSpawn {
    pub x: i32,
    pub y: i32,
    pub npc: RefValue,
    pub spawn_type: i32,
    pub spawn_time: i32,
    pub amount: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapLegacyDoorKey {
    pub x: i32,
    pub y: i32,
    pub key: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapItem {
    pub x: i32,
    pub y: i32,
    pub key: i32,
    pub chest_slot: i32,
    pub item: RefValue,
    pub spawn_time: i32,
    pub amount: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapTileSpecRowTile {
    pub x: i32,
    pub tile_spec: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapTileSpecRow {
    pub y: i32,
    pub tiles: Vec<MapTileSpecRowTile>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapWarp {
    pub destination_map: RefValue,
    pub destination_x: i32,
    pub destination_y: i32,
    pub level_required: i32,
    pub door: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapWarpRowTile {
    pub x: i32,
    pub warp: MapWarp,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapWarpRow {
    pub y: i32,
    pub tiles: Vec<MapWarpRowTile>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapGraphicRowTile {
    pub x: i32,
    pub graphic: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapGraphicRow {
    pub y: i32,
    pub tiles: Vec<MapGraphicRowTile>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapGraphicLayer {
    pub rows: Vec<MapGraphicRow>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapSign {
    pub x: i32,
    pub y: i32,
    pub title: String,
    pub message: String,
    pub raw: Option<MapSignRaw>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapSignRaw {
    pub string_data: String,
    pub title_length: i32,
}

/// A project-level map view kept for consumers that still use the historical
/// typed shape. Temporary: A2 migrates them to [`MapDocument`] and removes
/// this view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectMap {
    pub header: MapHeader,
    pub npcs: Vec<MapSpawn>,
    pub legacy_door_keys: Vec<MapLegacyDoorKey>,
    pub items: Vec<MapItem>,
    pub tile_spec_rows: Vec<MapTileSpecRow>,
    pub warp_rows: Vec<MapWarpRow>,
    pub graphic_layers: [MapGraphicLayer; 9],
    pub signs: Vec<MapSign>,
}

/// Tile-spec names from `eo-protocol/xml/map/protocol.xml:39-84`.
///
/// Temporary compatibility data; the schema's `TileSpec` enum is authoritative.
pub const TILE_SPECS: &[(i32, &str)] = &[
    (0, "wall"),
    (1, "chair_down"),
    (2, "chair_left"),
    (3, "chair_right"),
    (4, "chair_up"),
    (5, "chair_down_right"),
    (6, "chair_up_left"),
    (7, "chair_all"),
    (8, "reserved8"),
    (9, "chest"),
    (10, "reserved10"),
    (11, "reserved11"),
    (12, "reserved12"),
    (13, "reserved13"),
    (14, "reserved14"),
    (15, "reserved15"),
    (16, "bank_vault"),
    (17, "npc_boundary"),
    (18, "edge"),
    (19, "fake_wall"),
    (20, "board1"),
    (21, "board2"),
    (22, "board3"),
    (23, "board4"),
    (24, "board5"),
    (25, "board6"),
    (26, "board7"),
    (27, "board8"),
    (28, "jukebox"),
    (29, "jump"),
    (30, "water"),
    (31, "reserved31"),
    (32, "arena"),
    (33, "ambient_source"),
    (34, "timed_spikes"),
    (35, "spikes"),
    (36, "hidden_spikes"),
];

pub fn tile_spec_name(value: i32) -> Option<&'static str> {
    TILE_SPECS
        .iter()
        .find_map(|(number, name)| (*number == value).then_some(*name))
}

pub fn tile_spec_value(name: &str) -> Option<i32> {
    TILE_SPECS
        .iter()
        .find_map(|(number, candidate)| (*candidate == name).then_some(*number))
}

/// Serialises a project map view to canonical map TOML using the default
/// preset's map schema.
pub fn map_to_toml(map: &ProjectMap) -> String {
    let schema = legacy_schema();
    map.to_document(&schema).to_toml(&schema)
}

/// Parses canonical map TOML into the compatibility view using the default
/// preset's map schema.
pub fn map_from_toml(text: &str) -> Result<ProjectMap, MapTomlError> {
    let schema = legacy_schema();
    let document = MapDocument::from_toml(&schema, text)?;
    Ok(ProjectMap::from_document(&document, &schema))
}

fn legacy_schema() -> Schema {
    presets::load_table(presets::DEFAULT_PRESET, "maps")
        .expect("built-in presets contain a maps schema")
}

impl ProjectMap {
    pub fn to_toml(&self) -> String {
        map_to_toml(self)
    }

    pub fn from_toml(text: &str) -> Result<Self, MapTomlError> {
        map_from_toml(text)
    }

    /// Builds the temporary compatibility view from a generic document.
    pub fn from_document(document: &MapDocument, schema: &Schema) -> Self {
        let get = |name: &str| document.header.get(name);
        let rid_values = match get("rid") {
            Some(Value::List(values)) => values.iter().filter_map(value_i32).collect::<Vec<_>>(),
            _ => Vec::new(),
        };
        let rid = [
            rid_values.first().copied().unwrap_or(0),
            rid_values.get(1).copied().unwrap_or(0),
        ];
        let music = match get("music") {
            Some(Value::Struct(record)) => record.clone(),
            _ => Record::new(),
        };
        let header = MapHeader {
            rid,
            name: match get("name") {
                Some(Value::Str(text)) => text.clone(),
                _ => String::new(),
            },
            map_type: enum_i32(schema, "type", get("type")),
            timed_effect: enum_i32(schema, "timed_effect", get("timed_effect")),
            music_id: music.get("id").and_then(value_i32).unwrap_or(0),
            music_control: enum_i32(schema, "music.control", music.get("control")),
            ambient_sound_id: get("ambient_sound_id").and_then(value_i32).unwrap_or(0),
            width: get("width").and_then(value_i32).unwrap_or(0),
            height: get("height").and_then(value_i32).unwrap_or(0),
            fill_tile: get("fill_tile").and_then(value_i32).unwrap_or(0),
            map_available: matches!(get("map_available"), Some(Value::Bool(true))),
            can_scroll: matches!(get("can_scroll"), Some(Value::Bool(true))),
            relog_x: get("relog_x").and_then(value_i32).unwrap_or(0),
            relog_y: get("relog_y").and_then(value_i32).unwrap_or(0),
            reserved_header_byte: get("reserved_header_byte").and_then(value_i32).unwrap_or(0),
        };

        let entity_records = |role: &str| -> &[Record] {
            schema
                .map
                .as_ref()
                .and_then(|map| {
                    map.entity_layers
                        .iter()
                        .find(|layer| layer.role.as_deref() == Some(role))
                })
                .and_then(|layer| document.entity_layers.get(&layer.key))
                .map(Vec::as_slice)
                .unwrap_or(&[])
        };

        let npcs = entity_records("npc_spawn")
            .iter()
            .map(|record| MapSpawn {
                x: record_int(record, "x"),
                y: record_int(record, "y"),
                npc: record_ref(record, "npc"),
                spawn_type: record_int(record, "spawn_type"),
                spawn_time: record_int(record, "time"),
                amount: record_int(record, "amount"),
            })
            .collect();

        let legacy_door_keys = entity_records("door_key")
            .iter()
            .map(|record| MapLegacyDoorKey {
                x: record_int(record, "x"),
                y: record_int(record, "y"),
                key: record_int(record, "key"),
            })
            .collect();

        let items = entity_records("item_spawn")
            .iter()
            .map(|record| MapItem {
                x: record_int(record, "x"),
                y: record_int(record, "y"),
                key: record_int(record, "key"),
                chest_slot: record_int(record, "chest_slot"),
                item: record_ref(record, "item"),
                spawn_time: record_int(record, "time"),
                amount: record_int(record, "amount"),
            })
            .collect();

        let mut warp_rows: Vec<MapWarpRow> = Vec::new();
        for record in entity_records("warp") {
            let x = record_int(record, "x");
            let y = record_int(record, "y");
            let to = match record.get("to") {
                Some(Value::Struct(to)) => to.clone(),
                _ => Record::new(),
            };
            let warp = MapWarp {
                destination_map: record_ref(&to, "map"),
                destination_x: record_int(&to, "x"),
                destination_y: record_int(&to, "y"),
                level_required: record_int(record, "level_required"),
                door: record_int(record, "door"),
            };
            if let Some(row) = warp_rows.last_mut()
                && row.y == y
            {
                row.tiles.push(MapWarpRowTile { x, warp });
            } else {
                warp_rows.push(MapWarpRow {
                    y,
                    tiles: vec![MapWarpRowTile { x, warp }],
                });
            }
        }

        let signs = entity_records("sign")
            .iter()
            .map(|record| {
                let x = record_int(record, "x");
                let y = record_int(record, "y");
                let string_data = match record.get("string_data") {
                    Some(Value::Str(text)) => text.clone(),
                    _ => String::new(),
                };
                let title_length = record_int(record, "title_length");
                let char_count = string_data.chars().count();
                if title_length < 0 || title_length as usize > char_count {
                    MapSign {
                        x,
                        y,
                        title: String::new(),
                        message: String::new(),
                        raw: Some(MapSignRaw {
                            string_data,
                            title_length,
                        }),
                    }
                } else {
                    let split = string_data
                        .char_indices()
                        .nth(title_length as usize)
                        .map_or(string_data.len(), |(index, _)| index);
                    MapSign {
                        x,
                        y,
                        title: string_data[..split].to_owned(),
                        message: string_data[split..].to_owned(),
                        raw: None,
                    }
                }
            })
            .collect();

        let mut tile_spec_rows = Vec::new();
        if let Some(map) = &schema.map
            && let Some(grid) = map
                .grid_layers
                .iter()
                .find(|layer| layer.role.as_deref() == Some(crate::schema::GRID_LAYER_ROLE_SPEC))
            && let Some(layer) = document.grid_layers.get(&grid.key)
        {
            for row in &layer.rows {
                tile_spec_rows.push(MapTileSpecRow {
                    y: row.y,
                    tiles: row
                        .tiles
                        .iter()
                        .map(|tile| MapTileSpecRowTile {
                            x: tile.x,
                            tile_spec: enum_value_i32(schema, &grid.enum_name, &tile.value),
                        })
                        .collect(),
                });
            }
        }

        let mut graphic_layers: [MapGraphicLayer; 9] =
            std::array::from_fn(|_| MapGraphicLayer { rows: Vec::new() });
        if let Some(map) = &schema.map {
            for (index, layer_def) in map.graphic_layers.iter().take(9).enumerate() {
                if let Some(layer) = document.graphic_layers.get(&layer_def.key) {
                    graphic_layers[index] = MapGraphicLayer {
                        rows: layer
                            .rows
                            .iter()
                            .map(|row| MapGraphicRow {
                                y: row.y,
                                tiles: row
                                    .tiles
                                    .iter()
                                    .map(|tile| MapGraphicRowTile {
                                        x: tile.x,
                                        graphic: tile.graphic,
                                    })
                                    .collect(),
                            })
                            .collect(),
                    };
                }
            }
        }

        ProjectMap {
            header,
            npcs,
            legacy_door_keys,
            items,
            tile_spec_rows,
            warp_rows,
            graphic_layers,
            signs,
        }
    }

    /// Converts this compatibility view back to a generic map document.
    pub fn to_document(&self, schema: &Schema) -> MapDocument {
        let mut document = MapDocument::empty(schema);
        let header = &self.header;
        for field in &schema.fields {
            let value = match field.name.as_str() {
                "rid" => Value::List(vec![
                    Value::Int(i64::from(header.rid[0])),
                    Value::Int(i64::from(header.rid[1])),
                ]),
                "name" => Value::Str(header.name.clone()),
                "type" => enum_value_from_i32(schema, field, i64::from(header.map_type)),
                "timed_effect" => {
                    enum_value_from_i32(schema, field, i64::from(header.timed_effect))
                }
                "music" => {
                    let mut music = Record::new();
                    if let FieldType::Struct(subfields) = &field.ty {
                        for sub in subfields {
                            let value = match sub.name.as_str() {
                                "id" => Value::Int(i64::from(header.music_id)),
                                "control" => enum_value_from_i32(
                                    schema,
                                    sub,
                                    i64::from(header.music_control),
                                ),
                                _ => crate::record::toml::type_default(&sub.ty, schema),
                            };
                            music.insert(sub.name.clone(), value);
                        }
                    }
                    Value::Struct(music)
                }
                "ambient_sound_id" => Value::Int(i64::from(header.ambient_sound_id)),
                "width" => Value::Int(i64::from(header.width)),
                "height" => Value::Int(i64::from(header.height)),
                "fill_tile" => Value::Int(i64::from(header.fill_tile)),
                "map_available" => Value::Bool(header.map_available),
                "can_scroll" => Value::Bool(header.can_scroll),
                "relog_x" => Value::Int(i64::from(header.relog_x)),
                "relog_y" => Value::Int(i64::from(header.relog_y)),
                "reserved_header_byte" => Value::Int(i64::from(header.reserved_header_byte)),
                _ => crate::record::toml::type_default(&field.ty, schema),
            };
            document.header.insert(field.name.clone(), value);
        }

        if let Some(map) = &schema.map {
            for layer in &map.entity_layers {
                let records = match layer.role.as_deref() {
                    Some("npc_spawn") => self
                        .npcs
                        .iter()
                        .map(|spawn| {
                            entity_record(
                                schema,
                                layer,
                                &[
                                    ("x", Value::Int(i64::from(spawn.x))),
                                    ("y", Value::Int(i64::from(spawn.y))),
                                    ("npc", Value::Ref(spawn.npc.clone())),
                                    ("spawn_type", Value::Int(i64::from(spawn.spawn_type))),
                                    ("time", Value::Int(i64::from(spawn.spawn_time))),
                                    ("amount", Value::Int(i64::from(spawn.amount))),
                                ],
                            )
                        })
                        .collect(),
                    Some("door_key") => self
                        .legacy_door_keys
                        .iter()
                        .map(|door| {
                            entity_record(
                                schema,
                                layer,
                                &[
                                    ("x", Value::Int(i64::from(door.x))),
                                    ("y", Value::Int(i64::from(door.y))),
                                    ("key", Value::Int(i64::from(door.key))),
                                ],
                            )
                        })
                        .collect(),
                    Some("item_spawn") => self
                        .items
                        .iter()
                        .map(|item| {
                            entity_record(
                                schema,
                                layer,
                                &[
                                    ("x", Value::Int(i64::from(item.x))),
                                    ("y", Value::Int(i64::from(item.y))),
                                    ("key", Value::Int(i64::from(item.key))),
                                    ("chest_slot", Value::Int(i64::from(item.chest_slot))),
                                    ("item", Value::Ref(item.item.clone())),
                                    ("time", Value::Int(i64::from(item.spawn_time))),
                                    ("amount", Value::Int(i64::from(item.amount))),
                                ],
                            )
                        })
                        .collect(),
                    Some("warp") => {
                        let mut records = Vec::new();
                        for row in &self.warp_rows {
                            for tile in &row.tiles {
                                let mut to = Record::new();
                                to.insert(
                                    "map".to_owned(),
                                    Value::Ref(tile.warp.destination_map.clone()),
                                );
                                to.insert(
                                    "x".to_owned(),
                                    Value::Int(i64::from(tile.warp.destination_x)),
                                );
                                to.insert(
                                    "y".to_owned(),
                                    Value::Int(i64::from(tile.warp.destination_y)),
                                );
                                records.push(entity_record(
                                    schema,
                                    layer,
                                    &[
                                        ("x", Value::Int(i64::from(tile.x))),
                                        ("y", Value::Int(i64::from(row.y))),
                                        ("to", Value::Struct(to)),
                                        (
                                            "level_required",
                                            Value::Int(i64::from(tile.warp.level_required)),
                                        ),
                                        ("door", Value::Int(i64::from(tile.warp.door))),
                                    ],
                                ));
                            }
                        }
                        records
                    }
                    Some("sign") => self
                        .signs
                        .iter()
                        .map(|sign| {
                            let (string_data, title_length) = match &sign.raw {
                                Some(raw) => (raw.string_data.clone(), raw.title_length),
                                None => (
                                    format!("{}{}", sign.title, sign.message),
                                    i32::try_from(sign.title.chars().count()).unwrap_or(0),
                                ),
                            };
                            entity_record(
                                schema,
                                layer,
                                &[
                                    ("x", Value::Int(i64::from(sign.x))),
                                    ("y", Value::Int(i64::from(sign.y))),
                                    ("string_data", Value::Str(string_data)),
                                    ("title_length", Value::Int(i64::from(title_length))),
                                ],
                            )
                        })
                        .collect(),
                    _ => Vec::new(),
                };
                document.entity_layers.insert(layer.key.clone(), records);
            }

            for layer in &map.grid_layers {
                let mut grid = crate::map_model::GridLayer::default();
                if layer.role.as_deref() == Some(crate::schema::GRID_LAYER_ROLE_SPEC) {
                    grid.rows = self
                        .tile_spec_rows
                        .iter()
                        .map(|row| crate::map_model::GridRow {
                            y: row.y,
                            tiles: row
                                .tiles
                                .iter()
                                .map(|tile| crate::map_model::GridTile {
                                    x: tile.x,
                                    value: enum_value_from_i32(
                                        schema,
                                        &Field {
                                            name: layer.field.clone(),
                                            ty: FieldType::Enum {
                                                name: layer.enum_name.clone(),
                                            },
                                            reserved: false,
                                            roles: Vec::new(),
                                            reference: None,
                                            element_reference: None,
                                            hints: Default::default(),
                                            default: None,
                                            span: None,
                                        },
                                        i64::from(tile.tile_spec),
                                    ),
                                })
                                .collect(),
                        })
                        .collect();
                }
                document.grid_layers.insert(layer.key.clone(), grid);
            }

            for (index, layer_def) in map.graphic_layers.iter().enumerate() {
                let graphic = if index < 9 {
                    let layer = &self.graphic_layers[index];
                    crate::map_model::GraphicLayer {
                        rows: layer
                            .rows
                            .iter()
                            .map(|row| crate::map_model::GraphicRow {
                                y: row.y,
                                tiles: row
                                    .tiles
                                    .iter()
                                    .map(|tile| crate::map_model::GraphicTile {
                                        x: tile.x,
                                        graphic: tile.graphic,
                                    })
                                    .collect(),
                            })
                            .collect(),
                    }
                } else {
                    crate::map_model::GraphicLayer::default()
                };
                document
                    .graphic_layers
                    .insert(layer_def.key.clone(), graphic);
            }
        }
        document
    }
}

fn entity_record(
    schema: &Schema,
    layer: &crate::schema::EntityLayerDef,
    values: &[(&str, Value)],
) -> Record {
    let mut record = Record::new();
    for field in &layer.fields {
        let value = values
            .iter()
            .find(|(name, _)| *name == field.name)
            .map(|(_, value)| value.clone())
            .unwrap_or_else(|| crate::record::toml::type_default(&field.ty, schema));
        record.insert(field.name.clone(), value);
    }
    record
}

fn value_i32(value: &Value) -> Option<i32> {
    match value {
        Value::Int(number) => i32::try_from(*number).ok(),
        _ => None,
    }
}

fn record_int(record: &Record, name: &str) -> i32 {
    record.get(name).and_then(value_i32).unwrap_or(0)
}

fn record_ref(record: &Record, name: &str) -> RefValue {
    match record.get(name) {
        Some(Value::Ref(reference)) => reference.clone(),
        Some(Value::Int(number)) => {
            if *number == 0 {
                RefValue::None
            } else {
                u32::try_from(*number)
                    .map(RefValue::Dangling)
                    .unwrap_or(RefValue::None)
            }
        }
        _ => RefValue::None,
    }
}

fn enum_i32(schema: &Schema, field_path: &str, value: Option<&Value>) -> i32 {
    let Some(value) = value else {
        return 0;
    };
    let mut parts = field_path.split('.');
    let mut current: Option<&Field> = parts.next().and_then(|name| schema.field(name));
    for part in parts {
        current = current.and_then(|field| match &field.ty {
            FieldType::Struct(subfields) => subfields.iter().find(|sub| sub.name == part),
            _ => None,
        });
    }
    let enum_name = current.and_then(|field| match &field.ty {
        FieldType::Enum { name } => Some(name.as_str()),
        _ => None,
    });
    if let Some(name) = enum_name {
        enum_value_i32(schema, name, value)
    } else {
        value_i32(value).unwrap_or(0)
    }
}

fn enum_value_i32(schema: &Schema, enum_name: &str, value: &Value) -> i32 {
    match value {
        Value::Int(number) => i32::try_from(*number).unwrap_or(0),
        Value::Enum(label) => schema
            .enum_def(enum_name)
            .and_then(|definition| definition.value(label))
            .and_then(|value| i32::try_from(value).ok())
            .unwrap_or(0),
        _ => 0,
    }
}

fn enum_value_from_i32(schema: &Schema, field: &Field, value: i64) -> Value {
    let FieldType::Enum { name } = &field.ty else {
        return Value::Int(value);
    };
    match schema
        .enum_def(name)
        .and_then(|definition| definition.variant(value))
    {
        Some(variant) => Value::Enum(variant.to_owned()),
        None => Value::Int(value),
    }
}

/// Compatibility helper for `Schema::coord_triples`: warp records carry their
/// destination triple in a nested `to` struct, which the historical record
/// helper does not inspect. This reports the flattened triple values.
pub fn project_map_warp_triple(map: &ProjectMap, x: i32, y: i32) -> Option<(RefValue, i32, i32)> {
    for row in &map.warp_rows {
        if row.y != y {
            continue;
        }
        for tile in &row.tiles {
            if tile.x == x {
                return Some((
                    tile.warp.destination_map.clone(),
                    tile.warp.destination_x,
                    tile.warp.destination_y,
                ));
            }
        }
    }
    None
}

/// Unused re-export guard for downstream crates importing the generic model
/// through this module.
pub use crate::map_model::{GraphicLayer, GraphicRow, GraphicTile, GridLayer, GridRow, GridTile};
