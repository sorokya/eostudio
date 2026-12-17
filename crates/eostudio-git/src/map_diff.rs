//! Semantic map diff: header, tile and entity changes between two parsed maps.
//!
//! The whole map model is isolated behind [`diff_maps`], which takes two
//! already-parsed [`ProjectMap`] values, so the map model rework can be picked
//! up here without touching snapshot or path handling.

use std::collections::BTreeMap;

use eostudio_core::map::{
    LAYER_NAMES, MapItem, MapLegacyDoorKey, MapSign, MapSpawn, MapWarp, ProjectMap, tile_spec_name,
};
use eostudio_core::record::RefValue;

use crate::diff::EditStatus;

/// A single header field change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapFieldChange {
    pub field: String,
    pub label: String,
    pub before: String,
    pub after: String,
}

/// A tile change on one of the nine graphic layers or the spec layer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapTileChange {
    /// `ground`, `objects`, ... from [`LAYER_NAMES`], or `spec`.
    pub layer: String,
    pub x: i32,
    pub y: i32,
    /// `None` when the tile is absent or zero on that side.
    pub before: Option<i32>,
    pub after: Option<i32>,
}

/// The kind of map entity that changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum MapEntityKind {
    Spawn,
    Item,
    Warp,
    Door,
    Sign,
}

/// An entity change at one map position.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapEntityChange {
    pub kind: MapEntityKind,
    pub x: i32,
    pub y: i32,
    /// Old entity description, or `None` when added.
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

/// Compares two parsed maps. Either side may be `None` for an added or deleted map.
pub fn diff_maps(old: Option<&ProjectMap>, new: Option<&ProjectMap>) -> MapDiff {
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
                name: new.header.name.trim().to_owned(),
                header: Vec::new(),
                tiles: Vec::new(),
                entities: Vec::new(),
            }
        }
        (Some(old), Some(new)) => {
            let name = if !new.header.name.trim().is_empty() {
                new.header.name.trim().to_owned()
            } else {
                old.header.name.trim().to_owned()
            };
            MapDiff {
                status: EditStatus::Modified,
                name,
                header: diff_header(old, new),
                tiles: diff_tiles(old, new),
                entities: diff_entities(old, new),
            }
        }
    }
}

fn header_field(
    field: &str,
    label: &str,
    before: String,
    after: String,
    out: &mut Vec<MapFieldChange>,
) {
    if before != after {
        out.push(MapFieldChange {
            field: field.to_owned(),
            label: label.to_owned(),
            before,
            after,
        });
    }
}

fn diff_header(old: &ProjectMap, new: &ProjectMap) -> Vec<MapFieldChange> {
    let mut out = Vec::new();
    let a = &old.header;
    let b = &new.header;
    header_field("name", "Name", a.name.clone(), b.name.clone(), &mut out);
    header_field(
        "rid",
        "RID",
        format!("{:?}", a.rid),
        format!("{:?}", b.rid),
        &mut out,
    );
    header_field(
        "type",
        "Type",
        a.map_type.to_string(),
        b.map_type.to_string(),
        &mut out,
    );
    header_field(
        "timed_effect",
        "Timed effect",
        a.timed_effect.to_string(),
        b.timed_effect.to_string(),
        &mut out,
    );
    header_field(
        "music",
        "Music",
        format!("{} ({})", a.music_id, a.music_control),
        format!("{} ({})", b.music_id, b.music_control),
        &mut out,
    );
    header_field(
        "ambient_sound_id",
        "Ambient sound",
        a.ambient_sound_id.to_string(),
        b.ambient_sound_id.to_string(),
        &mut out,
    );
    header_field(
        "width",
        "Width",
        a.width.to_string(),
        b.width.to_string(),
        &mut out,
    );
    header_field(
        "height",
        "Height",
        a.height.to_string(),
        b.height.to_string(),
        &mut out,
    );
    header_field(
        "fill_tile",
        "Fill tile",
        a.fill_tile.to_string(),
        b.fill_tile.to_string(),
        &mut out,
    );
    header_field(
        "map_available",
        "Available",
        a.map_available.to_string(),
        b.map_available.to_string(),
        &mut out,
    );
    header_field(
        "can_scroll",
        "Scroll",
        a.can_scroll.to_string(),
        b.can_scroll.to_string(),
        &mut out,
    );
    header_field(
        "relog",
        "Relog",
        format!("{}, {}", a.relog_x, a.relog_y),
        format!("{}, {}", b.relog_x, b.relog_y),
        &mut out,
    );
    header_field(
        "reserved_header_byte",
        "Reserved header byte",
        a.reserved_header_byte.to_string(),
        b.reserved_header_byte.to_string(),
        &mut out,
    );
    out
}

fn diff_tiles(old: &ProjectMap, new: &ProjectMap) -> Vec<MapTileChange> {
    let mut out = Vec::new();
    for (layer_index, layer_name) in LAYER_NAMES.iter().enumerate() {
        let mut before = BTreeMap::new();
        for row in &old.graphic_layers[layer_index].rows {
            for tile in &row.tiles {
                if tile.graphic != 0 {
                    before.insert((tile.x, row.y), tile.graphic);
                }
            }
        }
        let mut after = BTreeMap::new();
        for row in &new.graphic_layers[layer_index].rows {
            for tile in &row.tiles {
                if tile.graphic != 0 {
                    after.insert((tile.x, row.y), tile.graphic);
                }
            }
        }
        let mut keys: BTreeMap<(i32, i32), ()> = BTreeMap::new();
        keys.extend(before.keys().map(|key| (*key, ())));
        keys.extend(after.keys().map(|key| (*key, ())));
        for ((x, y), ()) in keys {
            let old_tile = before.get(&(x, y)).copied();
            let new_tile = after.get(&(x, y)).copied();
            if old_tile != new_tile {
                out.push(MapTileChange {
                    layer: (*layer_name).to_owned(),
                    x,
                    y,
                    before: old_tile,
                    after: new_tile,
                });
            }
        }
    }

    let mut before = BTreeMap::new();
    for row in &old.tile_spec_rows {
        for tile in &row.tiles {
            before.insert((tile.x, row.y), tile.tile_spec);
        }
    }
    let mut after = BTreeMap::new();
    for row in &new.tile_spec_rows {
        for tile in &row.tiles {
            after.insert((tile.x, row.y), tile.tile_spec);
        }
    }
    let mut keys: BTreeMap<(i32, i32), ()> = BTreeMap::new();
    keys.extend(before.keys().map(|key| (*key, ())));
    keys.extend(after.keys().map(|key| (*key, ())));
    for ((x, y), ()) in keys {
        let old_tile = before.get(&(x, y)).copied();
        let new_tile = after.get(&(x, y)).copied();
        if old_tile != new_tile {
            out.push(MapTileChange {
                layer: "spec".to_owned(),
                x,
                y,
                before: old_tile,
                after: new_tile,
            });
        }
    }
    out
}

fn reference_text(reference: &RefValue) -> String {
    match reference {
        RefValue::None => String::new(),
        RefValue::Key(key) => key.to_string(),
        RefValue::Dangling(id) => id.to_string(),
    }
}

fn spawn_text(spawn: &MapSpawn) -> String {
    format!(
        "npc={} spawn_type={} time={} amount={}",
        reference_text(&spawn.npc),
        spawn.spawn_type,
        spawn.spawn_time,
        spawn.amount
    )
}

fn item_text(item: &MapItem) -> String {
    format!(
        "item={} key={} chest_slot={} time={} amount={}",
        reference_text(&item.item),
        item.key,
        item.chest_slot,
        item.spawn_time,
        item.amount
    )
}

fn warp_text(warp: &MapWarp) -> String {
    format!(
        "to={} ({}, {}) level_required={} door={}",
        reference_text(&warp.destination_map),
        warp.destination_x,
        warp.destination_y,
        warp.level_required,
        warp.door
    )
}

fn door_text(door: &MapLegacyDoorKey) -> String {
    format!("key={}", door.key)
}

fn sign_text(sign: &MapSign) -> String {
    if let Some(raw) = &sign.raw {
        format!(
            "raw title_length={} text={:?}",
            raw.title_length, raw.string_data
        )
    } else {
        format!("title={:?} message={:?}", sign.title, sign.message)
    }
}

type EntityMap = BTreeMap<(u8, i32, i32), Vec<String>>;

fn push_entity(out: &mut EntityMap, kind: u8, x: i32, y: i32, detail: String) {
    out.entry((kind, x, y)).or_default().push(detail);
}

fn collect_entities(map: &ProjectMap) -> EntityMap {
    let mut out = EntityMap::new();
    for spawn in &map.npcs {
        push_entity(&mut out, 0, spawn.x, spawn.y, spawn_text(spawn));
    }
    for item in &map.items {
        push_entity(&mut out, 1, item.x, item.y, item_text(item));
    }
    for row in &map.warp_rows {
        for tile in &row.tiles {
            push_entity(&mut out, 2, tile.x, row.y, warp_text(&tile.warp));
        }
    }
    for door in &map.legacy_door_keys {
        push_entity(&mut out, 3, door.x, door.y, door_text(door));
    }
    for sign in &map.signs {
        push_entity(&mut out, 4, sign.x, sign.y, sign_text(sign));
    }
    for details in out.values_mut() {
        details.sort();
    }
    out
}

fn entity_kind(rank: u8) -> MapEntityKind {
    match rank {
        0 => MapEntityKind::Spawn,
        1 => MapEntityKind::Item,
        2 => MapEntityKind::Warp,
        3 => MapEntityKind::Door,
        _ => MapEntityKind::Sign,
    }
}

fn join_details(details: Option<&Vec<String>>) -> Option<String> {
    details.map(|details| details.join("; "))
}

fn diff_entities(old: &ProjectMap, new: &ProjectMap) -> Vec<MapEntityChange> {
    let before = collect_entities(old);
    let after = collect_entities(new);
    let mut keys: BTreeMap<(u8, i32, i32), ()> = BTreeMap::new();
    keys.extend(before.keys().map(|key| (*key, ())));
    keys.extend(after.keys().map(|key| (*key, ())));
    let mut out = Vec::new();
    for (kind, x, y) in keys.into_keys() {
        let old_details = before.get(&(kind, x, y));
        let new_details = after.get(&(kind, x, y));
        if old_details != new_details {
            out.push(MapEntityChange {
                kind: entity_kind(kind),
                x,
                y,
                before: join_details(old_details),
                after: join_details(new_details),
            });
        }
    }
    out
}

/// A readable name for a tile-spec value, for UI labels.
pub fn tile_spec_label(value: i32) -> String {
    tile_spec_name(value).map_or_else(|| value.to_string(), str::to_owned)
}
