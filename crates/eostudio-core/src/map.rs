//! Project-level map model and canonical map TOML (DESIGN.md §4.5).
//!
//! The model mirrors `eostudio_formats::emf::Emf` but stores references as
//! [`RefValue`] keys: NPC spawns point at `npcs`, warp destinations at `maps`
//! and chest item spawns at `items`. The EMF binary codec lives in
//! `eostudio-formats`; conversions are there too so this crate stays
//! independent of the formats crate.
//!
//! Layer names and tile-spec names come from eolib 3.4.0
//! `eo-protocol/xml/map/protocol.xml:39-84,185-196`.

use crate::keys::Key;
use crate::record::RefValue;
use crate::record::toml::emit_string;

/// Names of the nine graphic layers, in EMF file order.
///
/// Source: `eo-protocol/xml/map/protocol.xml:185-196` (comment: "Order is
/// [Ground, Object, Overlay, Down Wall, Right Wall, Roof, Top, Shadow,
/// Overlay2]"); DESIGN.md §4.5 uses `objects` for the second layer.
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

/// The map header, mirroring the EMF header fields (`EmfHeader`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapHeader {
    /// The two EO-encoded signature shorts (`Mapcontrol.cpp:889-890`).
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
    /// Unused byte at offset 45 (`protocol.xml:178-179`). Kept for byte identity.
    pub reserved_header_byte: i32,
}

/// An NPC spawn. `npc` is a reference to `npcs` (`Emf.npcs[i].id`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapSpawn {
    pub x: i32,
    pub y: i32,
    pub npc: RefValue,
    pub spawn_type: i32,
    pub spawn_time: i32,
    pub amount: i32,
}

/// A legacy EMF door key. `key` is a key number (matched against key items'
/// `spec1`, `Players.cpp:437-443`), not an item id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapLegacyDoorKey {
    pub x: i32,
    pub y: i32,
    pub key: i32,
}

/// A chest item spawn (`Emf.items[i]`). `item` references `items`; `key` is
/// the required key number (matched against key items, `Players.cpp:437-443`).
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

/// One tile-spec entry. `tile_spec` is a [`TILE_SPECS`] value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapTileSpecRowTile {
    pub x: i32,
    pub tile_spec: i32,
}

/// A row of tile specs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapTileSpecRow {
    pub y: i32,
    pub tiles: Vec<MapTileSpecRowTile>,
}

/// A warp destination. `destination_map` references `maps`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapWarp {
    pub destination_map: RefValue,
    pub destination_x: i32,
    pub destination_y: i32,
    pub level_required: i32,
    pub door: i32,
}

/// A warp tile in a warp row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapWarpRowTile {
    pub x: i32,
    pub warp: MapWarp,
}

/// A row of warps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapWarpRow {
    pub y: i32,
    pub tiles: Vec<MapWarpRowTile>,
}

/// A single graphic tile (the graphic id is numeric; graphics are not keyed).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapGraphicRowTile {
    pub x: i32,
    pub graphic: i32,
}

/// A row in a graphic layer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapGraphicRow {
    pub y: i32,
    pub tiles: Vec<MapGraphicRowTile>,
}

/// One of the nine graphic layers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapGraphicLayer {
    pub rows: Vec<MapGraphicRow>,
}

/// A sign EMF entity, split into its title and message.
///
/// The EMF file stores one text blob (`string_data` = title + message) and a
/// trailing `title_length`. The 0.3.29K client reads the title length from the
/// leading decoded byte and splits there (`Sys_mouse.cpp:3261-3266`,
/// `Mapprotection.cpp:435-449`). A sign whose stored `title_length` cannot be
/// represented by that split keeps the raw form in [`MapSign::raw`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapSign {
    pub x: i32,
    pub y: i32,
    pub title: String,
    pub message: String,
    /// Raw fallback used only when `title_length` cannot be split losslessly.
    pub raw: Option<MapSignRaw>,
}

/// The unsplit EMF sign payload, kept for signs that cannot be split losslessly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapSignRaw {
    pub string_data: String,
    pub title_length: i32,
}

/// A project-level map, mirroring the EMF model with references replaced by keys.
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

/// An error parsing or writing canonical map TOML.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MapTomlError {
    #[error("TOML parse error: {0}")]
    Toml(String),
    #[error("{0}")]
    Invalid(String),
}

fn invalid(message: impl Into<String>) -> MapTomlError {
    MapTomlError::Invalid(message.into())
}

// eo-protocol/xml/map/protocol.xml:2-37.
const MAP_TYPES: &[(i32, &str)] = &[(0, "normal"), (3, "pk")];

const TIMED_EFFECTS: &[(i32, &str)] = &[
    (0, "none"),
    (1, "hp_drain"),
    (2, "tp_drain"),
    (3, "quake1"),
    (4, "quake2"),
    (5, "quake3"),
    (6, "quake4"),
];

const MUSIC_CONTROLS: &[(i32, &str)] = &[
    (0, "interrupt_if_different_play_once"),
    (1, "interrupt_play_once"),
    (2, "finish_play_once"),
    (3, "interrupt_if_different_play_repeat"),
    (4, "interrupt_play_repeat"),
    (5, "finish_play_repeat"),
    (6, "interrupt_play_nothing"),
];

/// Tile-spec names from `eo-protocol/xml/map/protocol.xml:39-84`.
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

/// Returns the protocol name for a tile-spec value.
pub fn tile_spec_name(value: i32) -> Option<&'static str> {
    TILE_SPECS
        .iter()
        .find_map(|(number, name)| (*number == value).then_some(*name))
}

/// Returns the numeric value of a tile-spec name.
pub fn tile_spec_value(name: &str) -> Option<i32> {
    TILE_SPECS
        .iter()
        .find_map(|(number, candidate)| (*candidate == name).then_some(*number))
}

fn enum_name<'a>(table: &'a [(i32, &'a str)], value: i32) -> Option<&'a str> {
    table
        .iter()
        .find_map(|(number, name)| (*number == value).then_some(*name))
}

fn enum_value(table: &[(i32, &str)], name: &str) -> Option<i32> {
    table
        .iter()
        .find_map(|(number, candidate)| (*candidate == name).then_some(*number))
}

fn emit_enum(out: &mut String, table: &[(i32, &str)], value: i32) {
    match enum_name(table, value) {
        Some(name) => emit_string(out, name),
        None => out.push_str(&value.to_string()),
    }
}

fn emit_ref(out: &mut String, reference: &RefValue) {
    match reference {
        RefValue::None => out.push_str("\"\""),
        RefValue::Key(key) => emit_string(out, key.as_str()),
        RefValue::Dangling(id) => out.push_str(&id.to_string()),
    }
}

fn emit_array_int2(out: &mut String, [a, b]: [i32; 2]) {
    out.push('[');
    out.push_str(&a.to_string());
    out.push_str(", ");
    out.push_str(&b.to_string());
    out.push(']');
}

fn start_section(out: &mut String, header: &str) {
    if !out.is_empty() {
        out.push('\n');
    }
    out.push_str(header);
    out.push('\n');
}

/// Serialises a project map to canonical map TOML (DESIGN.md §4.5).
pub fn map_to_toml(map: &ProjectMap) -> String {
    let mut out = String::new();
    start_section(&mut out, "[map]");
    let header = &map.header;
    out.push_str("rid = ");
    emit_array_int2(&mut out, header.rid);
    out.push('\n');
    out.push_str("name = ");
    emit_string(&mut out, &header.name);
    out.push('\n');
    out.push_str("type = ");
    emit_enum(&mut out, MAP_TYPES, header.map_type);
    out.push('\n');
    out.push_str("timed_effect = ");
    emit_enum(&mut out, TIMED_EFFECTS, header.timed_effect);
    out.push('\n');
    out.push_str("music = { id = ");
    out.push_str(&header.music_id.to_string());
    out.push_str(", control = ");
    emit_enum(&mut out, MUSIC_CONTROLS, header.music_control);
    out.push_str(" }\n");
    out.push_str(&format!("ambient_sound_id = {}\n", header.ambient_sound_id));
    out.push_str(&format!("width = {}\n", header.width));
    out.push_str(&format!("height = {}\n", header.height));
    out.push_str(&format!("fill_tile = {}\n", header.fill_tile));
    out.push_str(&format!(
        "map_available = {}\n",
        if header.map_available {
            "true"
        } else {
            "false"
        }
    ));
    out.push_str(&format!(
        "can_scroll = {}\n",
        if header.can_scroll { "true" } else { "false" }
    ));
    out.push_str(&format!("relog_x = {}\n", header.relog_x));
    out.push_str(&format!("relog_y = {}\n", header.relog_y));
    out.push_str(&format!(
        "reserved_header_byte = {}\n",
        header.reserved_header_byte
    ));

    for spawn in &map.npcs {
        start_section(&mut out, "[[spawns]]");
        out.push_str("npc = ");
        emit_ref(&mut out, &spawn.npc);
        out.push('\n');
        out.push_str(&format!("x = {}\n", spawn.x));
        out.push_str(&format!("y = {}\n", spawn.y));
        out.push_str(&format!("spawn_type = {}\n", spawn.spawn_type));
        out.push_str(&format!("time = {}\n", spawn.spawn_time));
        out.push_str(&format!("amount = {}\n", spawn.amount));
    }

    for door in &map.legacy_door_keys {
        start_section(&mut out, "[[doors]]");
        out.push_str(&format!("x = {}\n", door.x));
        out.push_str(&format!("y = {}\n", door.y));
        out.push_str(&format!("key = {}\n", door.key));
    }

    for item in &map.items {
        start_section(&mut out, "[[chests]]");
        out.push_str(&format!("x = {}\n", item.x));
        out.push_str(&format!("y = {}\n", item.y));
        out.push_str(&format!("key = {}\n", item.key));
        out.push_str(&format!("chest_slot = {}\n", item.chest_slot));
        out.push_str("item = ");
        emit_ref(&mut out, &item.item);
        out.push('\n');
        out.push_str(&format!("time = {}\n", item.spawn_time));
        out.push_str(&format!("amount = {}\n", item.amount));
    }

    for row in &map.warp_rows {
        for tile in &row.tiles {
            start_section(&mut out, "[[warps]]");
            out.push_str(&format!("x = {}\n", tile.x));
            out.push_str(&format!("y = {}\n", row.y));
            out.push_str("to = { map = ");
            emit_ref(&mut out, &tile.warp.destination_map);
            out.push_str(&format!(
                ", x = {}, y = {} }}\n",
                tile.warp.destination_x, tile.warp.destination_y
            ));
            out.push_str(&format!("level_required = {}\n", tile.warp.level_required));
            out.push_str(&format!("door = {}\n", tile.warp.door));
        }
    }

    for sign in &map.signs {
        start_section(&mut out, "[[signs]]");
        out.push_str(&format!("x = {}\n", sign.x));
        out.push_str(&format!("y = {}\n", sign.y));
        if let Some(raw) = &sign.raw {
            out.push_str(&format!("title_length = {}\n", raw.title_length));
            out.push_str("string_data = ");
            emit_string(&mut out, &raw.string_data);
            out.push('\n');
        } else {
            out.push_str("title = ");
            emit_string(&mut out, &sign.title);
            out.push('\n');
            out.push_str("message = ");
            emit_string(&mut out, &sign.message);
            out.push('\n');
        }
    }

    // Tile specs: rows sorted by y, tiles by x; spec names from MapTileSpec.
    let mut spec_rows: Vec<MapTileSpecRow> = map.tile_spec_rows.clone();
    spec_rows.sort_by_key(|row| row.y);
    start_section(&mut out, "[specs]");
    if spec_rows.is_empty() {
        out.push_str("rows = []\n");
    } else {
        out.push_str("rows = [\n");
        for row in &mut spec_rows {
            row.tiles.sort_by_key(|tile| tile.x);
            out.push_str("  { y = ");
            out.push_str(&row.y.to_string());
            out.push_str(", tiles = [");
            for (index, tile) in row.tiles.iter().enumerate() {
                if index > 0 {
                    out.push_str(", ");
                }
                out.push_str(&format!("[{}, ", tile.x));
                emit_enum(&mut out, TILE_SPECS, tile.tile_spec);
                out.push(']');
            }
            out.push_str("] },\n");
        }
        out.push_str("]\n");
    }

    // Graphic layers: sparse rows, zero tiles omitted, rows/tiles sorted.
    //
    // Several legacy 0.0.28 maps store explicit ground tiles with graphic id 0
    // (empty ground) that are part of the EMF file. To keep the canonical
    // TOML free of zero tiles *and* preserve those files byte for byte, a row
    // records just the x positions of its omitted zero tiles in `zeros`.
    for (layer_index, layer) in map.graphic_layers.iter().enumerate() {
        let mut rows: Vec<(i32, Vec<MapGraphicRowTile>, Vec<i32>)> = layer
            .rows
            .iter()
            .map(|row| {
                let mut tiles = Vec::new();
                let mut zeros = Vec::new();
                for tile in &row.tiles {
                    if tile.graphic == 0 {
                        zeros.push(tile.x);
                    } else {
                        tiles.push(tile.clone());
                    }
                }
                tiles.sort_by_key(|tile| tile.x);
                zeros.sort_unstable();
                (row.y, tiles, zeros)
            })
            .filter(|(_, tiles, zeros)| !tiles.is_empty() || !zeros.is_empty())
            .collect();
        rows.sort_by_key(|(y, _, _)| *y);
        start_section(&mut out, &format!("[layers.{}]", LAYER_NAMES[layer_index]));
        if rows.is_empty() {
            out.push_str("rows = []\n");
        } else {
            out.push_str("rows = [\n");
            for (y, tiles, zeros) in &rows {
                out.push_str("  { y = ");
                out.push_str(&y.to_string());
                out.push_str(", tiles = [");
                for (index, tile) in tiles.iter().enumerate() {
                    if index > 0 {
                        out.push_str(", ");
                    }
                    out.push_str(&format!("[{}, {}]", tile.x, tile.graphic));
                }
                out.push(']');
                if !zeros.is_empty() {
                    out.push_str(", zeros = [");
                    for (index, x) in zeros.iter().enumerate() {
                        if index > 0 {
                            out.push_str(", ");
                        }
                        out.push_str(&x.to_string());
                    }
                    out.push(']');
                }
                out.push_str(" },\n");
            }
            out.push_str("]\n");
        }
    }

    out
}

impl ProjectMap {
    /// Serialises this map to canonical map TOML.
    pub fn to_toml(&self) -> String {
        map_to_toml(self)
    }

    /// Parses canonical map TOML.
    pub fn from_toml(text: &str) -> Result<Self, MapTomlError> {
        map_from_toml(text)
    }
}

/// Parses canonical map TOML.
pub fn map_from_toml(text: &str) -> Result<ProjectMap, MapTomlError> {
    let root: ::toml::Table =
        ::toml::from_str(text).map_err(|error| MapTomlError::Toml(error.to_string()))?;
    for key in root.keys() {
        if !matches!(
            key.as_str(),
            "map" | "spawns" | "doors" | "chests" | "warps" | "signs" | "specs" | "layers"
        ) {
            return Err(invalid(format!("unknown map section `{key}`")));
        }
    }

    let map_table = root
        .get("map")
        .ok_or_else(|| invalid("missing `[map]` section"))?
        .as_table()
        .ok_or_else(|| invalid("`map` must be a table"))?;
    let header = parse_header(map_table)?;

    let mut npcs = Vec::new();
    for table in array_tables(&root, "spawns")? {
        let spawn_time = match optional_i32(table, "spawns", "time")? {
            Some(value) => value,
            None => match optional_i32(table, "spawns", "spawn_time")? {
                Some(value) => value,
                None => return Err(invalid("spawns: missing `time`")),
            },
        };
        npcs.push(MapSpawn {
            npc: parse_ref(required(table, "spawns.npc", "npc")?, "spawns.npc")?,
            x: required_i32(table, "spawns", "x")?,
            y: required_i32(table, "spawns", "y")?,
            spawn_type: required_i32(table, "spawns", "spawn_type")?,
            spawn_time,
            amount: required_i32(table, "spawns", "amount")?,
        });
    }

    let mut legacy_door_keys = Vec::new();
    for table in array_tables(&root, "doors")? {
        legacy_door_keys.push(MapLegacyDoorKey {
            x: required_i32(table, "doors", "x")?,
            y: required_i32(table, "doors", "y")?,
            key: required_i32(table, "doors", "key")?,
        });
    }

    let mut items = Vec::new();
    for table in array_tables(&root, "chests")? {
        items.push(MapItem {
            x: required_i32(table, "chests", "x")?,
            y: required_i32(table, "chests", "y")?,
            key: required_i32(table, "chests", "key")?,
            chest_slot: required_i32(table, "chests", "chest_slot")?,
            item: parse_ref(required(table, "chests.item", "item")?, "chests.item")?,
            spawn_time: match optional_i32(table, "chests", "time")? {
                Some(value) => value,
                None => required_i32(table, "chests", "spawn_time")?,
            },
            amount: required_i32(table, "chests", "amount")?,
        });
    }

    let mut warp_rows: Vec<MapWarpRow> = Vec::new();
    for table in array_tables(&root, "warps")? {
        let x = required_i32(table, "warps", "x")?;
        let y = required_i32(table, "warps", "y")?;
        let to = required(table, "warps.to", "to")?
            .as_table()
            .ok_or_else(|| invalid("warps: `to` must be an inline table"))?;
        let warp = MapWarp {
            destination_map: parse_ref(required(to, "warps.to.map", "map")?, "warps.to.map")?,
            destination_x: required_i32(to, "warps.to", "x")?,
            destination_y: required_i32(to, "warps.to", "y")?,
            level_required: required_i32(table, "warps", "level_required")?,
            door: required_i32(table, "warps", "door")?,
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

    let mut signs = Vec::new();
    for table in array_tables(&root, "signs")? {
        let x = required_i32(table, "signs", "x")?;
        let y = required_i32(table, "signs", "y")?;
        if table.contains_key("string_data") || table.contains_key("title_length") {
            signs.push(MapSign {
                x,
                y,
                title: String::new(),
                message: String::new(),
                raw: Some(MapSignRaw {
                    string_data: required_string(table, "signs", "string_data")?,
                    title_length: required_i32(table, "signs", "title_length")?,
                }),
            });
        } else {
            signs.push(MapSign {
                x,
                y,
                title: required_string(table, "signs", "title")?,
                message: required_string(table, "signs", "message")?,
                raw: None,
            });
        }
    }

    let tile_spec_rows = parse_specs(&root)?;

    let mut graphic_layers: [MapGraphicLayer; 9] =
        std::array::from_fn(|_| MapGraphicLayer { rows: Vec::new() });
    if let Some(layers) = root.get("layers") {
        let layers = layers
            .as_table()
            .ok_or_else(|| invalid("`layers` must be a table"))?;
        for (name, value) in layers {
            let Some(index) = LAYER_NAMES.iter().position(|candidate| *candidate == name) else {
                return Err(invalid(format!("unknown map layer `{name}`")));
            };
            let table = value
                .as_table()
                .ok_or_else(|| invalid(format!("layer `{name}` must be a table")))?;
            let rows = table
                .get("rows")
                .ok_or_else(|| invalid(format!("layer `{name}`: missing `rows`")))?;
            let rows = rows
                .as_array()
                .ok_or_else(|| invalid(format!("layer `{name}`: `rows` must be an array")))?;
            let mut parsed_rows = Vec::with_capacity(rows.len());
            for row in rows {
                let row = row
                    .as_table()
                    .ok_or_else(|| invalid(format!("layer `{name}`: each row must be a table")))?;
                let y = required_i32(row, &format!("layers.{name}"), "y")?;
                let tiles = row
                    .get("tiles")
                    .and_then(|value| value.as_array())
                    .ok_or_else(|| {
                        invalid(format!("layer `{name}`: row `tiles` must be an array"))
                    })?;
                let mut parsed_tiles = Vec::with_capacity(tiles.len());
                for tile in tiles {
                    let pair = tile.as_array().ok_or_else(|| {
                        invalid(format!("layer `{name}`: each tile must be [x, gfx]"))
                    })?;
                    if pair.len() != 2 {
                        return Err(invalid(format!(
                            "layer `{name}`: each tile must be [x, gfx]"
                        )));
                    }
                    let x = pair[0]
                        .as_integer()
                        .and_then(|value| i32::try_from(value).ok())
                        .ok_or_else(|| invalid(format!("layer `{name}`: invalid tile x")))?;
                    let graphic = pair[1]
                        .as_integer()
                        .and_then(|value| i32::try_from(value).ok())
                        .ok_or_else(|| invalid(format!("layer `{name}`: invalid tile graphic")))?;
                    parsed_tiles.push(MapGraphicRowTile { x, graphic });
                }
                if let Some(zeros) = row.get("zeros") {
                    let zeros = zeros.as_array().ok_or_else(|| {
                        invalid(format!("layer `{name}`: row `zeros` must be an array"))
                    })?;
                    for value in zeros {
                        let x = value
                            .as_integer()
                            .and_then(|value| i32::try_from(value).ok())
                            .ok_or_else(|| invalid(format!("layer `{name}`: invalid zero x")))?;
                        parsed_tiles.push(MapGraphicRowTile { x, graphic: 0 });
                    }
                    parsed_tiles.sort_by_key(|tile| tile.x);
                }
                parsed_rows.push(MapGraphicRow {
                    y,
                    tiles: parsed_tiles,
                });
            }
            graphic_layers[index] = MapGraphicLayer { rows: parsed_rows };
        }
    }

    Ok(ProjectMap {
        header,
        npcs,
        legacy_door_keys,
        items,
        tile_spec_rows,
        warp_rows,
        graphic_layers,
        signs,
    })
}

fn parse_header(table: &::toml::Table) -> Result<MapHeader, MapTomlError> {
    let rid = table
        .get("rid")
        .and_then(|value| value.as_array())
        .ok_or_else(|| invalid("map: `rid` must be an array of two integers"))?;
    if rid.len() != 2 {
        return Err(invalid("map: `rid` must have two integers"));
    }
    let rid0 = rid[0]
        .as_integer()
        .and_then(|value| i32::try_from(value).ok())
        .ok_or_else(|| invalid("map: invalid `rid[0]`"))?;
    let rid1 = rid[1]
        .as_integer()
        .and_then(|value| i32::try_from(value).ok())
        .ok_or_else(|| invalid("map: invalid `rid[1]`"))?;
    let music = required(table, "map.music", "music")?
        .as_table()
        .ok_or_else(|| invalid("map: `music` must be an inline table"))?;
    Ok(MapHeader {
        rid: [rid0, rid1],
        name: required_string(table, "map", "name")?,
        map_type: parse_enum(required(table, "map.type", "type")?, "map.type", MAP_TYPES)?,
        timed_effect: parse_enum(
            required(table, "map.timed_effect", "timed_effect")?,
            "map.timed_effect",
            TIMED_EFFECTS,
        )?,
        music_id: required_i32(music, "map.music", "id")?,
        music_control: parse_enum(
            required(music, "map.music.control", "control")?,
            "map.music.control",
            MUSIC_CONTROLS,
        )?,
        ambient_sound_id: required_i32(table, "map", "ambient_sound_id")?,
        width: required_i32(table, "map", "width")?,
        height: required_i32(table, "map", "height")?,
        fill_tile: required_i32(table, "map", "fill_tile")?,
        map_available: required_bool(table, "map", "map_available")?,
        can_scroll: required_bool(table, "map", "can_scroll")?,
        relog_x: required_i32(table, "map", "relog_x")?,
        relog_y: required_i32(table, "map", "relog_y")?,
        reserved_header_byte: required_i32(table, "map", "reserved_header_byte")?,
    })
}

fn parse_specs(root: &::toml::Table) -> Result<Vec<MapTileSpecRow>, MapTomlError> {
    let Some(specs) = root.get("specs") else {
        return Ok(Vec::new());
    };
    let table = specs
        .as_table()
        .ok_or_else(|| invalid("`specs` must be a table"))?;
    let rows = table
        .get("rows")
        .and_then(|value| value.as_array())
        .ok_or_else(|| invalid("`specs.rows` must be an array"))?;
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let row = row
            .as_table()
            .ok_or_else(|| invalid("`specs`: each row must be a table"))?;
        let y = required_i32(row, "specs", "y")?;
        let tiles = row
            .get("tiles")
            .and_then(|value| value.as_array())
            .ok_or_else(|| invalid("`specs`: row `tiles` must be an array"))?;
        let mut parsed = Vec::with_capacity(tiles.len());
        for tile in tiles {
            let pair = tile
                .as_array()
                .ok_or_else(|| invalid("`specs`: each tile must be [x, spec]"))?;
            if pair.len() != 2 {
                return Err(invalid("`specs`: each tile must be [x, spec]"));
            }
            let x = pair[0]
                .as_integer()
                .and_then(|value| i32::try_from(value).ok())
                .ok_or_else(|| invalid("`specs`: invalid tile x"))?;
            let tile_spec = parse_enum(&pair[1], "specs.tiles", TILE_SPECS)?;
            parsed.push(MapTileSpecRowTile { x, tile_spec });
        }
        out.push(MapTileSpecRow { y, tiles: parsed });
    }
    Ok(out)
}

fn array_tables<'a>(
    root: &'a ::toml::Table,
    name: &str,
) -> Result<Vec<&'a ::toml::Table>, MapTomlError> {
    let Some(value) = root.get(name) else {
        return Ok(Vec::new());
    };
    let array = value
        .as_array()
        .ok_or_else(|| invalid(format!("`{name}` must be an array of tables")))?;
    let mut out = Vec::with_capacity(array.len());
    for item in array {
        out.push(
            item.as_table()
                .ok_or_else(|| invalid(format!("`{name}` must be an array of tables")))?,
        );
    }
    Ok(out)
}

fn required<'a>(
    table: &'a ::toml::Table,
    path: &str,
    key: &str,
) -> Result<&'a ::toml::Value, MapTomlError> {
    table
        .get(key)
        .ok_or_else(|| invalid(format!("{path}: missing field `{key}`")))
}

fn required_i32(table: &::toml::Table, section: &str, key: &str) -> Result<i32, MapTomlError> {
    let value = required(table, &format!("{section}.{key}"), key)?;
    value
        .as_integer()
        .and_then(|number| i32::try_from(number).ok())
        .ok_or_else(|| invalid(format!("{section}.{key}: expected integer")))
}

fn optional_i32(
    table: &::toml::Table,
    section: &str,
    key: &str,
) -> Result<Option<i32>, MapTomlError> {
    match table.get(key) {
        None => Ok(None),
        Some(value) => value
            .as_integer()
            .and_then(|number| i32::try_from(number).ok())
            .map(Some)
            .ok_or_else(|| invalid(format!("{section}.{key}: expected integer"))),
    }
}

fn required_bool(table: &::toml::Table, section: &str, key: &str) -> Result<bool, MapTomlError> {
    required(table, &format!("{section}.{key}"), key)?
        .as_bool()
        .ok_or_else(|| invalid(format!("{section}.{key}: expected boolean")))
}

fn required_string(
    table: &::toml::Table,
    section: &str,
    key: &str,
) -> Result<String, MapTomlError> {
    required(table, &format!("{section}.{key}"), key)?
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| invalid(format!("{section}.{key}: expected string")))
}

fn parse_enum(
    value: &::toml::Value,
    path: &str,
    table: &[(i32, &str)],
) -> Result<i32, MapTomlError> {
    match value {
        ::toml::Value::String(name) => enum_value(table, name)
            .ok_or_else(|| invalid(format!("{path}: unknown enum name `{name}`"))),
        ::toml::Value::Integer(number) => {
            i32::try_from(*number).map_err(|_| invalid(format!("{path}: integer out of range")))
        }
        _ => Err(invalid(format!("{path}: expected enum name or integer"))),
    }
}

fn parse_ref(value: &::toml::Value, path: &str) -> Result<RefValue, MapTomlError> {
    match value {
        ::toml::Value::String(text) => {
            if text.is_empty() {
                Ok(RefValue::None)
            } else {
                Key::new(text.clone())
                    .map(RefValue::Key)
                    .map_err(|error| invalid(format!("{path}: invalid key: {error}")))
            }
        }
        ::toml::Value::Integer(number) => {
            if *number == 0 {
                Ok(RefValue::None)
            } else {
                u32::try_from(*number)
                    .map(RefValue::Dangling)
                    .map_err(|_| invalid(format!("{path}: reference id {number} out of range")))
            }
        }
        _ => Err(invalid(format!(
            "{path}: expected reference (string key or integer id)"
        ))),
    }
}
