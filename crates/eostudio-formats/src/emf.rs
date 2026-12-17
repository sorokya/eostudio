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

use std::fmt;

use eostudio_core::keys::Key;
use eostudio_core::map::ProjectMap;
use eostudio_core::map_model::MapDocument;
use eostudio_core::record::{RefError, RefValue};
use eostudio_core::schema::{Encoding, ScalarEncoding, Schema, TextLength, presets};
use serde::{Deserialize, Serialize};

use crate::codec;

const GRAPHIC_LAYER_COUNT: usize = 9;
/// The EMF layout name in the maps schema.
pub const EMF_LAYOUT: &str = "emf";

/// A map decode/encode error with the source file (when known), byte offset
/// and field/layout context.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmfError {
    pub file: Option<String>,
    pub offset: usize,
    pub context: String,
    pub message: String,
}

impl EmfError {
    pub fn offset(&self) -> usize {
        self.offset
    }

    pub fn file(&self) -> Option<&str> {
        self.file.as_deref()
    }

    fn from_codec(file: &str, error: codec::CodecError) -> Self {
        Self {
            file: (!file.is_empty()).then(|| file.to_owned()),
            offset: error.offset,
            context: error.field,
            message: error.kind.to_string(),
        }
    }
}

impl fmt::Display for EmfError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(file) = &self.file {
            write!(f, "{file}: ")?;
        }
        write!(f, "offset {:#x}", self.offset)?;
        if !self.context.is_empty() {
            write!(f, " ({})", self.context)?;
        }
        write!(f, ": {}", self.message)
    }
}

impl std::error::Error for EmfError {}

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

/// Decodes map bytes through the schema's single-document EMF layout.
pub fn decode_map(
    schema: &Schema,
    layout_name: &str,
    file: &str,
    bytes: &[u8],
) -> Result<MapDocument, EmfError> {
    let (_header, record) = codec::decode_single(schema, layout_name, bytes)
        .map_err(|error| EmfError::from_codec(file, error))?;
    Ok(MapDocument::from_record(schema, &record))
}

/// Encodes a generic map document through the schema's EMF layout.
pub fn encode_map(
    schema: &Schema,
    layout_name: &str,
    file: &str,
    map: &MapDocument,
) -> Result<Vec<u8>, EmfError> {
    let record = map.to_record(schema);
    codec::encode_single(schema, layout_name, &codec::Header::default(), &record)
        .map_err(|error| EmfError::from_codec(file, error))
}

fn legacy_schema() -> Schema {
    presets::load_table(presets::DEFAULT_PRESET, "maps")
        .expect("built-in presets contain a maps schema")
}

impl Emf {
    /// Decodes an EMF map from its raw file bytes using the built-in preset's
    /// map schema (the compatibility view for survey and legacy tests).
    pub fn decode(bytes: &[u8]) -> Result<Self, EmfError> {
        let schema = legacy_schema();
        let document = decode_map(&schema, EMF_LAYOUT, "", bytes)?;
        let view = ProjectMap::from_document(&document, &schema);
        project_map_to_emf(&view, &|_, _| None).map_err(|error| EmfError {
            file: None,
            offset: 0,
            context: String::new(),
            message: error.to_string(),
        })
    }

    /// Encodes the compatibility view to canonical EMF bytes using the
    /// built-in preset's map schema.
    pub fn encode(&self) -> Result<Vec<u8>, EmfError> {
        let schema = legacy_schema();
        let view = emf_to_project_map(self, &|_, _| None);
        let document = view
            .to_document(&schema)
            .refs_to_ids(&schema, &|_, _| None)
            .map_err(|error| EmfError {
                file: None,
                offset: 0,
                context: String::new(),
                message: error.to_string(),
            })?;
        encode_map(&schema, EMF_LAYOUT, "", &document)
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
    let Some(schema) = presets::load_table(presets::DEFAULT_PRESET, "maps") else {
        return;
    };
    let Some(layout) = schema.layout(EMF_LAYOUT) else {
        return;
    };
    let magic = layout.header.magic.as_deref().unwrap_or("");
    if bytes.len() < magic.len() || &bytes[..magic.len()] != magic.as_bytes() {
        return;
    }
    let mut offset = magic.len();
    for item in &layout.header.fields {
        let mut encoding = &item.encoding;
        while let Encoding::Named {
            encoding: inner, ..
        } = encoding
        {
            encoding = inner;
        }
        if let Encoding::Text {
            length: TextLength::Fixed { length, .. },
            ..
        } = encoding
        {
            let end = offset.saturating_add(*length as usize);
            if end > bytes.len() {
                return;
            }
            let field = &mut bytes[offset..end];
            decode_map_text_in_place(field);
            if let Some(terminator) = field.iter().position(|&byte| byte == 0xFF) {
                field[terminator..].fill(0xFF);
            }
            encode_map_text_in_place(field);
            return;
        }
        match fixed_width(&item.encoding) {
            Some(width) => offset += width,
            None => return,
        }
    }
}

fn fixed_width(encoding: &Encoding) -> Option<usize> {
    match encoding {
        Encoding::Char | Encoding::Byte => Some(1),
        Encoding::Short => Some(2),
        Encoding::Three => Some(3),
        Encoding::Int => Some(4),
        Encoding::Scaled { encoding, .. } => fixed_width(&match encoding {
            ScalarEncoding::Char => Encoding::Char,
            ScalarEncoding::Short => Encoding::Short,
            ScalarEncoding::Three => Encoding::Three,
            ScalarEncoding::Int => Encoding::Int,
            ScalarEncoding::Byte => Encoding::Byte,
        }),
        Encoding::FixedString { length, .. }
        | Encoding::Text {
            length: TextLength::Fixed { length, .. },
            ..
        } => Some(*length as usize),
        Encoding::Named { encoding, .. } => fixed_width(encoding),
        Encoding::Array { count, items } => {
            let count = match count {
                eostudio_core::schema::ArrayCount::Fixed(count)
                | eostudio_core::schema::ArrayCount::FixedPadded(count) => *count,
                eostudio_core::schema::ArrayCount::Length(_) => return None,
            };
            let element_width = if items.len() == 1 {
                fixed_width(&items[0].encoding)?
            } else {
                let mut width = 0usize;
                for item in items {
                    width += fixed_width(&item.encoding)?;
                }
                width
            };
            (count as usize).checked_mul(element_width)
        }
        Encoding::Struct { items } => {
            let mut width = 0usize;
            for item in items {
                width += fixed_width(&item.encoding)?;
            }
            Some(width)
        }
        _ => None,
    }
}

fn decode_map_text_in_place(buf: &mut [u8]) {
    // eo-verity client/game-0.3.29k/Packetcontrols.cpp:638-685;
    // eolib 3.4.0 src/data/mod.rs `decode_string`.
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

fn encode_map_text_in_place(buf: &mut [u8]) {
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

    const NAME_FIELD_OFFSET: usize = 7;
    const NAME_FIELD_LEN: usize = 24;
    const NAME_FIELD_END: usize = NAME_FIELD_OFFSET + NAME_FIELD_LEN;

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
        decode_map_text_in_place(&mut field);
        let terminator = field
            .iter()
            .position(|&byte| byte == 0xFF)
            .expect("padded name has a terminator");
        field[terminator + 1..].fill(b'A');
        encode_map_text_in_place(&mut field);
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
