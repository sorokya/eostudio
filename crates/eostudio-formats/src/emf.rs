//! Endless Map File (`.emf`) reader and writer.
//!
//! Layout sources:
//! - eo-verity server/src/game/Mapcontrol.cpp:874-1045 (header, NPC spawns,
//!   legacy door keys, chests/items, tile-spec rows and warp rows)
//! - eolib 3.4.0 `eo-protocol/xml/map/protocol.xml` (the complete layout,
//!   including the 9 graphic layers and signs)
//! - eo-verity client/game-0.3.29k/Packetcontrols.cpp:638-685 and
//!   Mapprotection.cpp:160-182, 438-448 (map-name and sign-text encoding)
//!
//! Only `eolib::data::{EoReader, EoWriter}` is used for EO numbers; the map
//! model and layout are our own (DESIGN.md D4).

use eolib::data::{EoReader, EoWriter};
use eostudio_core::keys::Key;
use eostudio_core::map::ProjectMap;
use eostudio_core::record::{RefError, RefValue};
use serde::{Deserialize, Serialize};

use crate::text::{decode_cp1252, encode_cp1252};

const MAGIC: &[u8; 3] = b"EMF";
const NAME_FIELD_OFFSET: usize = 7;
const NAME_FIELD_LEN: usize = 24;
const NAME_FIELD_END: usize = NAME_FIELD_OFFSET + NAME_FIELD_LEN;
const GRAPHIC_LAYER_COUNT: usize = 9;
/// Maximum value of an EO `char` (eolib `eolib::data::CHAR_MAX`).
const CHAR_MAX: i32 = 253;
/// Maximum value of an EO `short` (eolib `eolib::data::SHORT_MAX`).
const SHORT_MAX: i32 = CHAR_MAX * CHAR_MAX;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EmfError {
    #[error(
        "offset {offset:#x} ({context}): unexpected end of input: need {needed} byte(s), only {remaining} remain"
    )]
    Truncated {
        offset: usize,
        context: &'static str,
        needed: usize,
        remaining: usize,
    },
    #[error("offset {offset:#x} ({context}): expected \"EMF\" magic, found {found:?}")]
    BadMagic {
        offset: usize,
        context: &'static str,
        found: Vec<u8>,
    },
    #[error("offset {offset:#x} ({context}): invalid length {length}")]
    InvalidLength {
        offset: usize,
        context: &'static str,
        length: i64,
    },
    #[error("offset {offset:#x} ({context}): value {value} out of range {min}..={max}")]
    OutOfRange {
        offset: usize,
        context: &'static str,
        value: i64,
        min: i64,
        max: i64,
    },
    #[error("offset {offset:#x} ({context}): string length {length} exceeds maximum {max}")]
    StringTooLong {
        offset: usize,
        context: &'static str,
        length: usize,
        max: usize,
    },
    #[error("offset {offset:#x} ({context}): invalid Windows-1252 text: {message}")]
    Encoding {
        offset: usize,
        context: &'static str,
        message: String,
    },
    #[error("offset {offset:#x} ({context}): {trailing} trailing byte(s) after the map")]
    TrailingBytes {
        offset: usize,
        context: &'static str,
        trailing: usize,
    },
    #[error("offset {offset:#x} ({context}): {message}")]
    Serialize {
        offset: usize,
        context: &'static str,
        message: String,
    },
}

/// A decoded Endless Map File.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Emf {
    pub header: EmfHeader,
    pub npcs: Vec<MapNpc>,
    pub legacy_door_keys: Vec<MapLegacyDoorKey>,
    pub items: Vec<MapItem>,
    pub tile_spec_rows: Vec<MapTileSpecRow>,
    pub warp_rows: Vec<MapWarpRow>,
    /// The 9 graphic layers, in order: ground, objects, overlay, down wall,
    /// right wall, roof, top, shadow, overlay2 (protocol.xml:191-196).
    pub graphic_layers: [MapGraphicLayer; GRAPHIC_LAYER_COUNT],
    pub signs: Vec<MapSign>,
}

/// The 46-byte EMF header (protocol.xml:160-180; Mapcontrol.cpp:874-960).
///
/// `width` and `height` are the stored EO chars; the server adds one when it
/// loads a map (`Mapcontrol.cpp:887-888`). `reserved_header_byte` is the
/// unused byte at offset 45 (`protocol.xml:178-179`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EmfHeader {
    /// The two EO-encoded `short` signature values (`checksum_high`,
    /// `checksum_low` in `Mapcontrol.cpp:889-890`).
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

/// NPC spawn EMF entity (`protocol.xml:87-93`, `Mapcontrol.cpp:899-936`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MapNpc {
    pub x: i32,
    pub y: i32,
    pub id: i32,
    pub spawn_type: i32,
    pub spawn_time: i32,
    pub amount: i32,
}

/// Legacy EMF door key (`protocol.xml:95-100`, `Mapcontrol.cpp:939-947`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MapLegacyDoorKey {
    pub x: i32,
    pub y: i32,
    pub key: i32,
}

/// Chest/item spawn EMF entity (`protocol.xml:102-110`, `Mapcontrol.cpp:950-965`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MapItem {
    pub x: i32,
    pub y: i32,
    pub key: i32,
    pub chest_slot: i32,
    pub item_id: i32,
    pub spawn_time: i32,
    pub amount: i32,
}

/// A tile-spec entry (`protocol.xml:119-123`, `Mapcontrol.cpp:968-1010`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MapTileSpecRowTile {
    pub x: i32,
    pub tile_spec: i32,
}

/// A row of tile specs (`protocol.xml:125-130`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MapTileSpecRow {
    pub y: i32,
    pub tiles: Vec<MapTileSpecRowTile>,
}

/// A warp destination (`protocol.xml:112-117`, `Mapcontrol.cpp:1013-1038`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MapWarp {
    pub destination_map: i32,
    pub destination_x: i32,
    pub destination_y: i32,
    pub level_required: i32,
    pub door: i32,
}

/// A warp tile in a warp row (`protocol.xml:137-141`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MapWarpRowTile {
    pub x: i32,
    pub warp: MapWarp,
}

/// A row of warps (`protocol.xml:143-148`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MapWarpRow {
    pub y: i32,
    pub tiles: Vec<MapWarpRowTile>,
}

/// A single graphic tile (`protocol.xml:155-159`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MapGraphicRowTile {
    pub x: i32,
    pub graphic: i32,
}

/// A row in a graphic layer (`protocol.xml:150-153`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MapGraphicRow {
    pub y: i32,
    pub tiles: Vec<MapGraphicRowTile>,
}

/// One of the 9 map graphic layers (`protocol.xml:185-190`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MapGraphicLayer {
    pub rows: Vec<MapGraphicRow>,
}

/// A sign EMF entity (`protocol.xml:112-117`).
///
/// `string_data` is the decoded encoded-string text; `title_length` is the
/// length of the title portion at its start. The file stores
/// `string_data_length = encoded_byte_length + 1` (the `offset="-1"` on the
/// protocol length element).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MapSign {
    pub x: i32,
    pub y: i32,
    pub string_data: String,
    pub title_length: i32,
}

impl Emf {
    /// Decodes an EMF map from its raw file bytes.
    pub fn decode(bytes: &[u8]) -> Result<Self, EmfError> {
        let decoder = Decoder::new(bytes);
        let magic = decoder.bytes(MAGIC.len(), "magic")?;
        if magic != MAGIC {
            return Err(EmfError::BadMagic {
                offset: 0,
                context: "magic",
                found: magic,
            });
        }

        let rid = [
            decoder.short("header.rid[0]")?,
            decoder.short("header.rid[1]")?,
        ];
        let name = {
            let raw = decoder.bytes(NAME_FIELD_LEN, "header.name")?;
            decode_encoded_text(&raw)
        };
        let header = EmfHeader {
            rid,
            name,
            map_type: decoder.char("header.map_type")?,
            timed_effect: decoder.char("header.timed_effect")?,
            music_id: decoder.char("header.music_id")?,
            music_control: decoder.char("header.music_control")?,
            ambient_sound_id: decoder.short("header.ambient_sound_id")?,
            width: decoder.char("header.width")?,
            height: decoder.char("header.height")?,
            fill_tile: decoder.short("header.fill_tile")?,
            map_available: decoder.boolean("header.map_available")?,
            can_scroll: decoder.boolean("header.can_scroll")?,
            relog_x: decoder.char("header.relog_x")?,
            relog_y: decoder.char("header.relog_y")?,
            reserved_header_byte: decoder.char("header.reserved")?,
        };

        let npc_count = decoder.count("npcs_count")?;
        decoder.ensure(npc_count * 8, "npcs")?;
        let mut npcs = Vec::with_capacity(npc_count);
        for _ in 0..npc_count {
            npcs.push(MapNpc {
                x: decoder.char("npc.x")?,
                y: decoder.char("npc.y")?,
                id: decoder.short("npc.id")?,
                spawn_type: decoder.char("npc.spawn_type")?,
                spawn_time: decoder.short("npc.spawn_time")?,
                amount: decoder.char("npc.amount")?,
            });
        }

        let key_count = decoder.count("legacy_door_keys_count")?;
        decoder.ensure(key_count * 4, "legacy_door_keys")?;
        let mut legacy_door_keys = Vec::with_capacity(key_count);
        for _ in 0..key_count {
            legacy_door_keys.push(MapLegacyDoorKey {
                x: decoder.char("legacy_door_key.x")?,
                y: decoder.char("legacy_door_key.y")?,
                key: decoder.short("legacy_door_key.key")?,
            });
        }

        let item_count = decoder.count("items_count")?;
        decoder.ensure(item_count * 12, "items")?;
        let mut items = Vec::with_capacity(item_count);
        for _ in 0..item_count {
            items.push(MapItem {
                x: decoder.char("item.x")?,
                y: decoder.char("item.y")?,
                key: decoder.short("item.key")?,
                chest_slot: decoder.char("item.chest_slot")?,
                item_id: decoder.short("item.item_id")?,
                spawn_time: decoder.short("item.spawn_time")?,
                amount: decoder.three("item.amount")?,
            });
        }

        let tile_spec_row_count = decoder.count("tile_spec_rows_count")?;
        decoder.ensure(tile_spec_row_count * 2, "tile_spec_rows")?;
        let mut tile_spec_rows = Vec::with_capacity(tile_spec_row_count);
        for _ in 0..tile_spec_row_count {
            let (y, tiles) =
                read_row(&decoder, "tile_spec_row.y", 2, "tile_spec_row.tiles", |d| {
                    Ok(MapTileSpecRowTile {
                        x: d.char("tile_spec.x")?,
                        tile_spec: d.char("tile_spec.tile_spec")?,
                    })
                })?;
            tile_spec_rows.push(MapTileSpecRow { y, tiles });
        }

        let warp_row_count = decoder.count("warp_rows_count")?;
        decoder.ensure(warp_row_count * 2, "warp_rows")?;
        let mut warp_rows = Vec::with_capacity(warp_row_count);
        for _ in 0..warp_row_count {
            let (y, tiles) = read_row(&decoder, "warp_row.y", 8, "warp_row.tiles", |d| {
                Ok(MapWarpRowTile {
                    x: d.char("warp.x")?,
                    warp: MapWarp {
                        destination_map: d.short("warp.destination_map")?,
                        destination_x: d.char("warp.destination_x")?,
                        destination_y: d.char("warp.destination_y")?,
                        level_required: d.char("warp.level_required")?,
                        door: d.short("warp.door")?,
                    },
                })
            })?;
            warp_rows.push(MapWarpRow { y, tiles });
        }

        let mut graphic_layers: [MapGraphicLayer; GRAPHIC_LAYER_COUNT] =
            std::array::from_fn(|_| MapGraphicLayer { rows: Vec::new() });
        for layer in &mut graphic_layers {
            let row_count = decoder.count("graphic_layer.rows_count")?;
            decoder.ensure(row_count * 2, "graphic_layer.rows")?;
            let mut rows = Vec::with_capacity(row_count);
            for _ in 0..row_count {
                let (y, tiles) =
                    read_row(&decoder, "graphic_row.y", 3, "graphic_row.tiles", |d| {
                        Ok(MapGraphicRowTile {
                            x: d.char("graphic_row.x")?,
                            graphic: d.short("graphic_row.graphic")?,
                        })
                    })?;
                rows.push(MapGraphicRow { y, tiles });
            }
            layer.rows = rows;
        }

        let sign_count = decoder.count("signs_count")?;
        decoder.ensure(sign_count * 5, "signs")?;
        let mut signs = Vec::with_capacity(sign_count);
        for _ in 0..sign_count {
            let x = decoder.char("sign.x")?;
            let y = decoder.char("sign.y")?;
            let length_offset = decoder.offset();
            let stored_length = decoder.short("sign.string_data_length")?;
            let data_length = stored_length
                .checked_sub(1)
                .and_then(|value| usize::try_from(value).ok())
                .ok_or(EmfError::InvalidLength {
                    offset: length_offset,
                    context: "sign.string_data_length",
                    length: i64::from(stored_length),
                })?;
            let raw = decoder.bytes(data_length, "sign.string_data")?;
            let string_data = decode_encoded_text(&raw);
            let title_length = decoder.char("sign.title_length")?;
            signs.push(MapSign {
                x,
                y,
                string_data,
                title_length,
            });
        }

        let trailing = decoder.remaining();
        if trailing > 0 {
            return Err(EmfError::TrailingBytes {
                offset: decoder.offset(),
                context: "end of map",
                trailing,
            });
        }

        Ok(Self {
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

    /// Encodes the map to canonical EMF bytes.
    ///
    /// Map names are padded with `0xFF` to the 24-byte field before encoding;
    /// any legacy bytes after the name terminator are discarded (DESIGN.md
    /// §4.6).
    pub fn encode(&self) -> Result<Vec<u8>, EmfError> {
        let mut encoder = Encoder::new();
        encoder.raw(MAGIC);

        let header = &self.header;
        encoder.short(header.rid[0], "header.rid[0]")?;
        encoder.short(header.rid[1], "header.rid[1]")?;

        let name_offset = encoder.offset;
        let cp1252_name = encode_cp1252(&header.name).map_err(|error| EmfError::Encoding {
            offset: name_offset,
            context: "header.name",
            message: error.to_string(),
        })?;
        if cp1252_name.len() > NAME_FIELD_LEN {
            return Err(EmfError::StringTooLong {
                offset: name_offset,
                context: "header.name",
                length: cp1252_name.len(),
                max: NAME_FIELD_LEN,
            });
        }
        let mut name_field = [0xFFu8; NAME_FIELD_LEN];
        name_field[..cp1252_name.len()].copy_from_slice(&cp1252_name);
        encode_map_string_in_place(&mut name_field);
        encoder.raw(&name_field);

        encoder.char(header.map_type, "header.map_type")?;
        encoder.char(header.timed_effect, "header.timed_effect")?;
        encoder.char(header.music_id, "header.music_id")?;
        encoder.char(header.music_control, "header.music_control")?;
        encoder.short(header.ambient_sound_id, "header.ambient_sound_id")?;
        encoder.char(header.width, "header.width")?;
        encoder.char(header.height, "header.height")?;
        encoder.short(header.fill_tile, "header.fill_tile")?;
        encoder.boolean(header.map_available, "header.map_available")?;
        encoder.boolean(header.can_scroll, "header.can_scroll")?;
        encoder.char(header.relog_x, "header.relog_x")?;
        encoder.char(header.relog_y, "header.relog_y")?;
        encoder.char(header.reserved_header_byte, "header.reserved")?;

        encoder.count(self.npcs.len(), "npcs_count")?;
        for npc in &self.npcs {
            encoder.char(npc.x, "npc.x")?;
            encoder.char(npc.y, "npc.y")?;
            encoder.short(npc.id, "npc.id")?;
            encoder.char(npc.spawn_type, "npc.spawn_type")?;
            encoder.short(npc.spawn_time, "npc.spawn_time")?;
            encoder.char(npc.amount, "npc.amount")?;
        }

        encoder.count(self.legacy_door_keys.len(), "legacy_door_keys_count")?;
        for key in &self.legacy_door_keys {
            encoder.char(key.x, "legacy_door_key.x")?;
            encoder.char(key.y, "legacy_door_key.y")?;
            encoder.short(key.key, "legacy_door_key.key")?;
        }

        encoder.count(self.items.len(), "items_count")?;
        for item in &self.items {
            encoder.char(item.x, "item.x")?;
            encoder.char(item.y, "item.y")?;
            encoder.short(item.key, "item.key")?;
            encoder.char(item.chest_slot, "item.chest_slot")?;
            encoder.short(item.item_id, "item.item_id")?;
            encoder.short(item.spawn_time, "item.spawn_time")?;
            encoder.three(item.amount, "item.amount")?;
        }

        encoder.count(self.tile_spec_rows.len(), "tile_spec_rows_count")?;
        for row in &self.tile_spec_rows {
            encoder.char(row.y, "tile_spec_row.y")?;
            encoder.count(row.tiles.len(), "tile_spec_row.tiles_count")?;
            for tile in &row.tiles {
                encoder.char(tile.x, "tile_spec.x")?;
                encoder.char(tile.tile_spec, "tile_spec.tile_spec")?;
            }
        }

        encoder.count(self.warp_rows.len(), "warp_rows_count")?;
        for row in &self.warp_rows {
            encoder.char(row.y, "warp_row.y")?;
            encoder.count(row.tiles.len(), "warp_row.tiles_count")?;
            for tile in &row.tiles {
                encoder.char(tile.x, "warp.x")?;
                encoder.short(tile.warp.destination_map, "warp.destination_map")?;
                encoder.char(tile.warp.destination_x, "warp.destination_x")?;
                encoder.char(tile.warp.destination_y, "warp.destination_y")?;
                encoder.char(tile.warp.level_required, "warp.level_required")?;
                encoder.short(tile.warp.door, "warp.door")?;
            }
        }

        for layer in &self.graphic_layers {
            encoder.count(layer.rows.len(), "graphic_layer.rows_count")?;
            for row in &layer.rows {
                encoder.char(row.y, "graphic_row.y")?;
                encoder.count(row.tiles.len(), "graphic_row.tiles_count")?;
                for tile in &row.tiles {
                    encoder.char(tile.x, "graphic_row.x")?;
                    encoder.short(tile.graphic, "graphic_row.graphic")?;
                }
            }
        }

        encoder.count(self.signs.len(), "signs_count")?;
        for sign in &self.signs {
            encoder.char(sign.x, "sign.x")?;
            encoder.char(sign.y, "sign.y")?;
            let text_offset = encoder.offset;
            let mut cp1252 =
                encode_cp1252(&sign.string_data).map_err(|error| EmfError::Encoding {
                    offset: text_offset,
                    context: "sign.string_data",
                    message: error.to_string(),
                })?;
            let stored_length = cp1252.len().checked_add(1).ok_or(EmfError::InvalidLength {
                offset: text_offset,
                context: "sign.string_data_length",
                length: i64::MAX,
            })?;
            if stored_length > SHORT_MAX as usize {
                return Err(EmfError::StringTooLong {
                    offset: text_offset,
                    context: "sign.string_data",
                    length: cp1252.len(),
                    max: SHORT_MAX as usize - 1,
                });
            }
            encode_map_string_in_place(&mut cp1252);
            encoder.short(stored_length as i32, "sign.string_data_length")?;
            encoder.raw(&cp1252);
            encoder.char(sign.title_length, "sign.title_length")?;
        }

        Ok(encoder.finish())
    }
}

/// Converts a decoded EMF map into the project model, resolving NPC, warp
/// destination and chest item ids to keys with `lookup(table, id)`.
///
/// Id 0 becomes [`RefValue::None`]; an id with no key becomes
/// [`RefValue::Dangling`]. The key numbers on chests and legacy doors are not
/// item ids (they are matched against key items' `spec1`,
/// `eo-verity/server/src/game/Players.cpp:437-443`), so they stay integers.
pub fn emf_to_project_map(emf: &Emf, lookup: &dyn Fn(&str, u32) -> Option<Key>) -> ProjectMap {
    let to_ref = |table: &str, id: i32| -> RefValue {
        if id == 0 {
            return RefValue::None;
        }
        let Ok(id) = u32::try_from(id) else {
            return RefValue::Dangling(0);
        };
        match lookup(table, id) {
            Some(key) => RefValue::Key(key),
            None => RefValue::Dangling(id),
        }
    };
    ProjectMap {
        header: eostudio_core::map::MapHeader {
            rid: emf.header.rid,
            name: emf.header.name.clone(),
            map_type: emf.header.map_type,
            timed_effect: emf.header.timed_effect,
            music_id: emf.header.music_id,
            music_control: emf.header.music_control,
            ambient_sound_id: emf.header.ambient_sound_id,
            width: emf.header.width,
            height: emf.header.height,
            fill_tile: emf.header.fill_tile,
            map_available: emf.header.map_available,
            can_scroll: emf.header.can_scroll,
            relog_x: emf.header.relog_x,
            relog_y: emf.header.relog_y,
            reserved_header_byte: emf.header.reserved_header_byte,
        },
        npcs: emf
            .npcs
            .iter()
            .map(|npc| eostudio_core::map::MapSpawn {
                x: npc.x,
                y: npc.y,
                npc: to_ref("npcs", npc.id),
                spawn_type: npc.spawn_type,
                spawn_time: npc.spawn_time,
                amount: npc.amount,
            })
            .collect(),
        legacy_door_keys: emf
            .legacy_door_keys
            .iter()
            .map(|key| eostudio_core::map::MapLegacyDoorKey {
                x: key.x,
                y: key.y,
                key: key.key,
            })
            .collect(),
        items: emf
            .items
            .iter()
            .map(|item| eostudio_core::map::MapItem {
                x: item.x,
                y: item.y,
                key: item.key,
                chest_slot: item.chest_slot,
                item: to_ref("items", item.item_id),
                spawn_time: item.spawn_time,
                amount: item.amount,
            })
            .collect(),
        tile_spec_rows: emf
            .tile_spec_rows
            .iter()
            .map(|row| eostudio_core::map::MapTileSpecRow {
                y: row.y,
                tiles: row
                    .tiles
                    .iter()
                    .map(|tile| eostudio_core::map::MapTileSpecRowTile {
                        x: tile.x,
                        tile_spec: tile.tile_spec,
                    })
                    .collect(),
            })
            .collect(),
        warp_rows: emf
            .warp_rows
            .iter()
            .map(|row| eostudio_core::map::MapWarpRow {
                y: row.y,
                tiles: row
                    .tiles
                    .iter()
                    .map(|tile| eostudio_core::map::MapWarpRowTile {
                        x: tile.x,
                        warp: eostudio_core::map::MapWarp {
                            destination_map: to_ref("maps", tile.warp.destination_map),
                            destination_x: tile.warp.destination_x,
                            destination_y: tile.warp.destination_y,
                            level_required: tile.warp.level_required,
                            door: tile.warp.door,
                        },
                    })
                    .collect(),
            })
            .collect(),
        graphic_layers: std::array::from_fn(|index| {
            let layer = &emf.graphic_layers[index];
            eostudio_core::map::MapGraphicLayer {
                rows: layer
                    .rows
                    .iter()
                    .map(|row| eostudio_core::map::MapGraphicRow {
                        y: row.y,
                        tiles: row
                            .tiles
                            .iter()
                            .map(|tile| eostudio_core::map::MapGraphicRowTile {
                                x: tile.x,
                                graphic: tile.graphic,
                            })
                            .collect(),
                    })
                    .collect(),
            }
        }),
        signs: emf
            .signs
            .iter()
            .map(|sign| {
                let char_count = sign.string_data.chars().count();
                if sign.title_length < 0 || sign.title_length as usize > char_count {
                    eostudio_core::map::MapSign {
                        x: sign.x,
                        y: sign.y,
                        title: String::new(),
                        message: String::new(),
                        raw: Some(eostudio_core::map::MapSignRaw {
                            string_data: sign.string_data.clone(),
                            title_length: sign.title_length,
                        }),
                    }
                } else {
                    let length = sign.title_length as usize;
                    let split = sign
                        .string_data
                        .char_indices()
                        .nth(length)
                        .map_or(sign.string_data.len(), |(index, _)| index);
                    eostudio_core::map::MapSign {
                        x: sign.x,
                        y: sign.y,
                        title: sign.string_data[..split].to_owned(),
                        message: sign.string_data[split..].to_owned(),
                        raw: None,
                    }
                }
            })
            .collect(),
    }
}

fn ref_to_i32(
    reference: &RefValue,
    table: &str,
    path: &str,
    lookup: &dyn Fn(&str, &Key) -> Option<u32>,
) -> Result<i32, RefError> {
    match reference {
        RefValue::None => Ok(0),
        RefValue::Dangling(id) => i32::try_from(*id).map_err(|_| RefError::IdOutOfRange {
            path: path.to_owned(),
            id: *id,
        }),
        RefValue::Key(key) => {
            let id = lookup(table, key).ok_or_else(|| RefError::UnknownKey {
                path: path.to_owned(),
                table: table.to_owned(),
                key: key.clone(),
            })?;
            i32::try_from(id).map_err(|_| RefError::IdOutOfRange {
                path: path.to_owned(),
                id,
            })
        }
    }
}

/// Converts a project map back to EMF, resolving keys to numeric ids with
/// `lookup(table, key)`. Unknown keys are an error naming the field path.
pub fn project_map_to_emf(
    map: &ProjectMap,
    lookup: &dyn Fn(&str, &Key) -> Option<u32>,
) -> Result<Emf, RefError> {
    let header = &map.header;
    let mut npcs = Vec::with_capacity(map.npcs.len());
    for (index, spawn) in map.npcs.iter().enumerate() {
        npcs.push(MapNpc {
            x: spawn.x,
            y: spawn.y,
            id: ref_to_i32(&spawn.npc, "npcs", &format!("spawns[{index}].npc"), lookup)?,
            spawn_type: spawn.spawn_type,
            spawn_time: spawn.spawn_time,
            amount: spawn.amount,
        });
    }
    let mut legacy_door_keys = Vec::with_capacity(map.legacy_door_keys.len());
    for key in &map.legacy_door_keys {
        legacy_door_keys.push(MapLegacyDoorKey {
            x: key.x,
            y: key.y,
            key: key.key,
        });
    }
    let mut items = Vec::with_capacity(map.items.len());
    for (index, item) in map.items.iter().enumerate() {
        items.push(MapItem {
            x: item.x,
            y: item.y,
            key: item.key,
            chest_slot: item.chest_slot,
            item_id: ref_to_i32(
                &item.item,
                "items",
                &format!("chests[{index}].item"),
                lookup,
            )?,
            spawn_time: item.spawn_time,
            amount: item.amount,
        });
    }
    let mut tile_spec_rows = Vec::with_capacity(map.tile_spec_rows.len());
    for row in &map.tile_spec_rows {
        tile_spec_rows.push(MapTileSpecRow {
            y: row.y,
            tiles: row
                .tiles
                .iter()
                .map(|tile| MapTileSpecRowTile {
                    x: tile.x,
                    tile_spec: tile.tile_spec,
                })
                .collect(),
        });
    }
    let mut warp_rows = Vec::with_capacity(map.warp_rows.len());
    for (row_index, row) in map.warp_rows.iter().enumerate() {
        let mut tiles = Vec::with_capacity(row.tiles.len());
        for (tile_index, tile) in row.tiles.iter().enumerate() {
            tiles.push(MapWarpRowTile {
                x: tile.x,
                warp: MapWarp {
                    destination_map: ref_to_i32(
                        &tile.warp.destination_map,
                        "maps",
                        &format!("warps[{row_index}][{tile_index}].to.map"),
                        lookup,
                    )?,
                    destination_x: tile.warp.destination_x,
                    destination_y: tile.warp.destination_y,
                    level_required: tile.warp.level_required,
                    door: tile.warp.door,
                },
            });
        }
        warp_rows.push(MapWarpRow { y: row.y, tiles });
    }
    let graphic_layers: [MapGraphicLayer; GRAPHIC_LAYER_COUNT] = std::array::from_fn(|index| {
        let layer = &map.graphic_layers[index];
        MapGraphicLayer {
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
        }
    });
    let mut signs = Vec::with_capacity(map.signs.len());
    for (index, sign) in map.signs.iter().enumerate() {
        if let Some(raw) = &sign.raw {
            signs.push(MapSign {
                x: sign.x,
                y: sign.y,
                string_data: raw.string_data.clone(),
                title_length: raw.title_length,
            });
        } else {
            let title_length = sign.title.chars().count();
            let title_length =
                i32::try_from(title_length).map_err(|_| RefError::SignTitleTooLong {
                    path: format!("signs[{index}].title"),
                    length: title_length,
                })?;
            signs.push(MapSign {
                x: sign.x,
                y: sign.y,
                string_data: format!("{}{}", sign.title, sign.message),
                title_length,
            });
        }
    }
    Ok(Emf {
        header: EmfHeader {
            rid: header.rid,
            name: header.name.clone(),
            map_type: header.map_type,
            timed_effect: header.timed_effect,
            music_id: header.music_id,
            music_control: header.music_control,
            ambient_sound_id: header.ambient_sound_id,
            width: header.width,
            height: header.height,
            fill_tile: header.fill_tile,
            map_available: header.map_available,
            can_scroll: header.can_scroll,
            relog_x: header.relog_x,
            relog_y: header.relog_y,
            reserved_header_byte: header.reserved_header_byte,
        },
        npcs,
        legacy_door_keys,
        items,
        tile_spec_rows,
        warp_rows,
        graphic_layers,
        signs,
    })
}

/// Normalises the 24-byte map-name field of a whole EMF file: bytes after the
/// name's `0xFF` terminator (legacy map-editor password bytes) are rewritten
/// as `0xFF` in the decoded string, matching what [`Emf::encode`] writes.
/// Leaves the buffer untouched if it is too short or lacks the `EMF` magic.
///
/// Used by round-trip checks (DESIGN.md §4.6).
pub fn normalize_name_padding(bytes: &mut [u8]) {
    if bytes.len() < NAME_FIELD_END || &bytes[..MAGIC.len()] != MAGIC {
        return;
    }
    let mut field = [0u8; NAME_FIELD_LEN];
    field.copy_from_slice(&bytes[NAME_FIELD_OFFSET..NAME_FIELD_END]);
    decode_map_string_in_place(&mut field);
    if let Some(terminator) = field.iter().position(|&byte| byte == 0xFF) {
        field[terminator..].fill(0xFF);
    }
    encode_map_string_in_place(&mut field);
    bytes[NAME_FIELD_OFFSET..NAME_FIELD_END].copy_from_slice(&field);
}

struct Decoder {
    reader: EoReader,
    len: usize,
}

impl Decoder {
    fn new(bytes: &[u8]) -> Self {
        Self {
            reader: EoReader::new(bytes.to_vec().into()),
            len: bytes.len(),
        }
    }

    fn offset(&self) -> usize {
        self.len - self.reader.remaining()
    }

    fn remaining(&self) -> usize {
        self.reader.remaining()
    }

    fn ensure(&self, needed: usize, context: &'static str) -> Result<(), EmfError> {
        let remaining = self.reader.remaining();
        if remaining < needed {
            return Err(EmfError::Truncated {
                offset: self.offset(),
                context,
                needed,
                remaining,
            });
        }
        Ok(())
    }

    fn bytes(&self, len: usize, context: &'static str) -> Result<Vec<u8>, EmfError> {
        self.ensure(len, context)?;
        Ok(self.reader.get_bytes(len))
    }

    fn char(&self, context: &'static str) -> Result<i32, EmfError> {
        self.ensure(1, context)?;
        Ok(self.reader.get_char())
    }

    fn short(&self, context: &'static str) -> Result<i32, EmfError> {
        self.ensure(2, context)?;
        Ok(self.reader.get_short())
    }

    fn three(&self, context: &'static str) -> Result<i32, EmfError> {
        self.ensure(3, context)?;
        Ok(self.reader.get_three())
    }

    fn boolean(&self, context: &'static str) -> Result<bool, EmfError> {
        Ok(self.char(context)? != 0)
    }

    fn count(&self, context: &'static str) -> Result<usize, EmfError> {
        let offset = self.offset();
        let value = self.char(context)?;
        if !(0..=CHAR_MAX).contains(&value) {
            return Err(EmfError::OutOfRange {
                offset,
                context,
                value: i64::from(value),
                min: 0,
                max: i64::from(CHAR_MAX),
            });
        }
        Ok(value as usize)
    }
}

fn read_row<T>(
    decoder: &Decoder,
    y_context: &'static str,
    tile_size: usize,
    tile_context: &'static str,
    mut read_tile: impl FnMut(&Decoder) -> Result<T, EmfError>,
) -> Result<(i32, Vec<T>), EmfError> {
    let y = decoder.char(y_context)?;
    let count = decoder.count(tile_context)?;
    decoder.ensure(count * tile_size, tile_context)?;
    let mut tiles = Vec::with_capacity(count);
    for _ in 0..count {
        tiles.push(read_tile(decoder)?);
    }
    Ok((y, tiles))
}

struct Encoder {
    writer: EoWriter,
    offset: usize,
}

impl Encoder {
    fn new() -> Self {
        Self {
            writer: EoWriter::new(),
            offset: 0,
        }
    }

    fn raw(&mut self, bytes: &[u8]) {
        self.writer.add_bytes(bytes);
        self.offset += bytes.len();
    }

    fn char(&mut self, value: i32, context: &'static str) -> Result<(), EmfError> {
        let offset = self.offset;
        self.writer
            .add_char(value)
            .map_err(|error| EmfError::Serialize {
                offset,
                context,
                message: error.to_string(),
            })?;
        self.offset += 1;
        Ok(())
    }

    fn short(&mut self, value: i32, context: &'static str) -> Result<(), EmfError> {
        let offset = self.offset;
        self.writer
            .add_short(value)
            .map_err(|error| EmfError::Serialize {
                offset,
                context,
                message: error.to_string(),
            })?;
        self.offset += 2;
        Ok(())
    }

    fn three(&mut self, value: i32, context: &'static str) -> Result<(), EmfError> {
        let offset = self.offset;
        self.writer
            .add_three(value)
            .map_err(|error| EmfError::Serialize {
                offset,
                context,
                message: error.to_string(),
            })?;
        self.offset += 3;
        Ok(())
    }

    fn boolean(&mut self, value: bool, context: &'static str) -> Result<(), EmfError> {
        self.char(i32::from(value), context)
    }

    fn count(&mut self, len: usize, context: &'static str) -> Result<(), EmfError> {
        if len > CHAR_MAX as usize {
            return Err(EmfError::OutOfRange {
                offset: self.offset,
                context,
                value: i64::try_from(len).unwrap_or(i64::MAX),
                min: 0,
                max: i64::from(CHAR_MAX),
            });
        }
        self.char(len as i32, context)
    }

    fn finish(self) -> Vec<u8> {
        self.writer.to_byte_array().to_vec()
    }
}

fn decode_encoded_text(raw: &[u8]) -> String {
    let mut buf = raw.to_vec();
    decode_map_string_in_place(&mut buf);
    let end = buf
        .iter()
        .position(|&byte| byte == 0xFF)
        .unwrap_or(buf.len());
    decode_cp1252(&buf[..end])
}

/// Reverses and mirrors text the way the EO client's `DeobfuscateString`
/// does (eo-verity client/game-0.3.29k/Packetcontrols.cpp:638-685; eolib
/// 3.4.0 src/data/mod.rs `decode_string`).
fn decode_map_string_in_place(buf: &mut [u8]) {
    buf.reverse();
    let parity = (buf.len() + 1) % 2;
    for (index, byte) in buf.iter_mut().enumerate() {
        *byte = match (index % 2 != parity, *byte) {
            (true, ch @ 34..=125) => 125 - ch + 34,
            (false, ch @ 34..=79) => 79 - ch + 34,
            (false, ch @ 80..=125) => 125 - ch + 80,
            _ => *byte,
        };
    }
}

/// The inverse of [`decode_map_string_in_place`] (eolib 3.4.0
/// src/data/mod.rs `encode_string`).
fn encode_map_string_in_place(buf: &mut [u8]) {
    let parity = (buf.len() + 1) % 2;
    for (index, byte) in buf.iter_mut().enumerate() {
        *byte = match (index % 2 != parity, *byte) {
            (true, ch @ 34..=125) => 125 - ch + 34,
            (false, ch @ 34..=79) => 79 - ch + 34,
            (false, ch @ 80..=125) => 125 - ch + 80,
            _ => *byte,
        };
    }
    buf.reverse();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn sample_map() -> Emf {
        Emf {
            header: EmfHeader {
                rid: [4549, 44604],
                name: "Test Cove".to_owned(),
                map_type: 0,
                timed_effect: 1,
                music_id: 4,
                music_control: 3,
                ambient_sound_id: 7,
                width: 9,
                height: 8,
                fill_tile: 101,
                map_available: true,
                can_scroll: false,
                relog_x: 3,
                relog_y: 4,
                reserved_header_byte: 0,
            },
            npcs: vec![MapNpc {
                x: 1,
                y: 2,
                id: 5,
                spawn_type: 3,
                spawn_time: 60,
                amount: 2,
            }],
            legacy_door_keys: vec![MapLegacyDoorKey {
                x: 3,
                y: 4,
                key: 123,
            }],
            items: vec![MapItem {
                x: 5,
                y: 6,
                key: 7,
                chest_slot: 1,
                item_id: 8,
                spawn_time: 9,
                amount: 1000,
            }],
            tile_spec_rows: vec![MapTileSpecRow {
                y: 1,
                tiles: vec![
                    MapTileSpecRowTile { x: 2, tile_spec: 9 },
                    MapTileSpecRowTile {
                        x: 4,
                        tile_spec: 17,
                    },
                ],
            }],
            warp_rows: vec![MapWarpRow {
                y: 2,
                tiles: vec![MapWarpRowTile {
                    x: 3,
                    warp: MapWarp {
                        destination_map: 12,
                        destination_x: 4,
                        destination_y: 5,
                        level_required: 1,
                        door: 2,
                    },
                }],
            }],
            graphic_layers: std::array::from_fn(|layer| MapGraphicLayer {
                rows: if layer == 0 || layer == 5 {
                    vec![MapGraphicRow {
                        y: layer as i32,
                        tiles: vec![
                            MapGraphicRowTile { x: 0, graphic: 101 },
                            MapGraphicRowTile {
                                x: 9,
                                graphic: 1234,
                            },
                        ],
                    }]
                } else {
                    Vec::new()
                },
            }),
            signs: vec![MapSign {
                x: 7,
                y: 8,
                string_data: "TitleBody text".to_owned(),
                title_length: 5,
            }],
        }
    }

    fn map_files() -> Option<(PathBuf, Vec<PathBuf>)> {
        let Some(server) = eostudio_testdata::server() else {
            eprintln!("skipping: server test data is missing");
            return None;
        };
        let maps = server.join("maps");
        if !maps.is_dir() {
            eprintln!("skipping: server test data has no maps directory");
            return None;
        }
        let mut paths: Vec<PathBuf> = std::fs::read_dir(&maps)
            .expect("read maps directory")
            .map(|entry| entry.expect("maps entry").path())
            .filter(|path| path.is_file() && path.extension().is_some_and(|ext| ext == "emf"))
            .collect();
        paths.sort();
        Some((maps, paths))
    }

    #[test]
    fn hand_built_map_round_trips() {
        let map = sample_map();
        let encoded = map.encode().expect("encode hand-built map");
        assert_eq!(encoded, map.encode().expect("deterministic encode"));
        let decoded = Emf::decode(&encoded).expect("decode hand-built map");
        assert_eq!(decoded, map);
        assert_eq!(decoded.encode().expect("re-encode"), encoded);
    }

    #[test]
    fn normalize_name_padding_ignores_password_bytes() {
        let map = sample_map();
        let canonical = map.encode().expect("encode hand-built map");
        let mut dirty = canonical.clone();
        let mut field = [0u8; NAME_FIELD_LEN];
        field.copy_from_slice(&dirty[NAME_FIELD_OFFSET..NAME_FIELD_END]);
        decode_map_string_in_place(&mut field);
        let terminator = field
            .iter()
            .position(|&byte| byte == 0xFF)
            .expect("padded name has a terminator");
        field[terminator + 1..].fill(b'A');
        encode_map_string_in_place(&mut field);
        dirty[NAME_FIELD_OFFSET..NAME_FIELD_END].copy_from_slice(&field);
        assert_ne!(dirty, canonical);

        let decoded = Emf::decode(&dirty).expect("decode dirty name padding");
        assert_eq!(decoded.header.name, map.header.name);
        assert_eq!(decoded.encode().expect("encode dirty map"), canonical);

        normalize_name_padding(&mut dirty);
        assert_eq!(dirty, canonical);
    }

    #[test]
    fn every_map_decodes_and_numeric_maps_round_trip() {
        let Some((_maps, paths)) = map_files() else {
            return;
        };
        let mut numeric_decoded = 0usize;
        let mut numeric_identical = 0usize;
        let mut non_numeric_decoded = 0usize;
        let mut non_numeric_paths = Vec::new();

        for path in &paths {
            let stem = path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .unwrap_or_default();
            let numeric = !stem.is_empty() && stem.bytes().all(|byte| byte.is_ascii_digit());
            let bytes = std::fs::read(path).expect("read map file");
            let map =
                Emf::decode(&bytes).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
            let encoded = map
                .encode()
                .unwrap_or_else(|error| panic!("{} encode: {error}", path.display()));
            if numeric {
                numeric_decoded += 1;
                let mut original = bytes.clone();
                normalize_name_padding(&mut original);
                if original == encoded {
                    numeric_identical += 1;
                } else {
                    panic!(
                        "{} does not round-trip after name-padding normalisation",
                        path.display()
                    );
                }
            } else {
                non_numeric_decoded += 1;
                non_numeric_paths.push(
                    path.file_name()
                        .and_then(|name| name.to_str())
                        .unwrap_or_default()
                        .to_owned(),
                );
            }
        }

        println!(
            "EMF maps: {numeric_decoded} numeric decoded, {numeric_identical} byte-identical after name-padding normalisation; {non_numeric_decoded} non-numeric variants decoded ({})",
            non_numeric_paths.join(", ")
        );
        assert_eq!(numeric_decoded, 282);
        assert_eq!(numeric_identical, 282);
        assert_eq!(non_numeric_decoded, 7);
    }

    #[test]
    fn every_truncated_prefix_errors_without_panicking() {
        let Some((maps, _paths)) = map_files() else {
            return;
        };
        let sample = maps.join("00002.emf");
        let bytes = std::fs::read(&sample).expect("read sample map");
        assert!(Emf::decode(&bytes).is_ok());
        for end in 0..bytes.len() {
            assert!(
                Emf::decode(&bytes[..end]).is_err(),
                "prefix of {end} bytes unexpectedly decoded"
            );
        }
    }
}
