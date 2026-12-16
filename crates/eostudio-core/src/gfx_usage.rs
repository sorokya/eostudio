//! Which records and maps use a graphics library entry (M4.6 G2).
//!
//! This module is wasm-clean and only reads the in-memory project model.
//!
//! Equipment worn on the player uses the EIF `spec_value` (EO Studio `spec1`)
//! as a doll graphic (`docs/rendering/actors.md` §0.2, `docs/fields.md`).
//! The 0.3.29K client selects a library per worn layer and gender
//! (`K/Sys_players.cpp:542-549`, `docs/rendering/actors.md` §2.1):
//!
//! | Item type (`ItemType`) | Value | Libraries (male / female) |
//! |---|---:|---|
//! | `Weapon` | 10 | `gfx017` / `gfx018` |
//! | `Shield` | 11 | `gfx019` / `gfx020` |
//! | `Armor` | 12 | `gfx013` / `gfx014` |
//! | `Hat` | 13 | `gfx015` / `gfx016` |
//! | `Boots` | 14 | `gfx011` / `gfx012` |
//!
//! Only those five item types draw an actor layer; Gloves, Accessory, Belt,
//! Necklace, Ring, Armlet and Bracer store `spec_value` in the server's
//! player record but the client never draws them on the paperdoll
//! (`S/Packets.cpp:8538-8695`, `K/Sys_players.cpp:542-549`). The male and
//! female libraries share the same raw doll graphic number: an armour item
//! with `spec1 = g` draws sheet `g` from `gfx013` for a male character and
//! from `gfx014` for a female character. Hair (`gfx009`/`gfx010`) comes from
//! the character record's `hair_style`, not from an item record.
//!
//! Map graphic layers store raw tile graphic ids and the client adds 100 for
//! the EGF resource id (`docs/rendering/map.md` §1.1, `Gfx_maptiles.cpp:66`,
//! `Gfx_mapobjects.cpp:66`, `Gfx_mapmasks.cpp:66`, `Gfx_mapwalls.cpp:66`,
//! `Gfx_maptops.cpp:66`, `Gfx_mapblends.cpp:66`):
//!
//! | Layer index | EO Studio layer | Library | Client resource |
//! |---:|---|---|---|
//! | 0 | `ground` | `gfx003` | `g + 100` |
//! | 1 | `objects` | `gfx004` | `g + 100` |
//! | 2 | `overlay` | `gfx005` | `g + 100` |
//! | 3 | `down_wall` | `gfx006` | `g + 100` |
//! | 4 | `right_wall` | `gfx006` | `g + 100` |
//! | 5 | `roof` | `gfx007` | `g + 100` |
//! | 6 | `top` | `gfx003` | `g + 100` |
//! | 7 | `shadow` | `gfx022` | `g + 100` |
//! | 8 | `overlay2` | `gfx005` | `g + 100` |
//!
//! The map header `fill_tile` is the same raw ground graphic id copied into
//! every ground cell before explicit rows are applied
//! (`docs/rendering/map.md` §1.2, `Mapprotection.cpp:183-188`), so it counts
//! as a `gfx003` use at the first ground cell where it is not overwritten.

use std::collections::BTreeMap;

use crate::gfx_lib::SheetKind;
use crate::keys::Key;
use crate::project::Project;
use crate::record::{Record, Value};
use crate::schema::{Field, FieldType, Role, Schema};

/// Raw map graphic id to EGF resource id (`Gfx_maptiles.cpp:66` and the
/// other map layer loaders; `docs/rendering/map.md` §1.1).
pub const MAP_RESOURCE_OFFSET: i64 = 100;

/// The paperdoll sheet an equipment item type draws, if any.
///
/// Values are the EO protocol `ItemType` enum (`P/items.toml:19-50`);
/// `docs/rendering/actors.md` §0.2 and §2.1 list the five actor layers.
pub fn item_slot_kind(item_type: i64) -> Option<SheetKind> {
    match item_type {
        10 => Some(SheetKind::Weapon),
        11 => Some(SheetKind::Shield),
        12 => Some(SheetKind::Armor),
        13 => Some(SheetKind::Hat),
        14 => Some(SheetKind::Boots),
        _ => None,
    }
}

/// Fallback for a schema whose enum variant names match the protocol but
/// whose enum definition is not available.
fn item_slot_kind_name(name: &str) -> Option<SheetKind> {
    match name {
        "Weapon" => Some(SheetKind::Weapon),
        "Shield" => Some(SheetKind::Shield),
        "Armor" => Some(SheetKind::Armor),
        "Hat" => Some(SheetKind::Hat),
        "Boots" => Some(SheetKind::Boots),
        _ => None,
    }
}

/// The actor layer an item record draws from its `spec1` doll graphic.
pub fn item_slot_kind_for_record(schema: &Schema, record: &Record) -> Option<SheetKind> {
    let mut fields: Vec<&Field> = schema
        .fields
        .iter()
        .filter(|field| field.role(&Role::ItemType))
        .collect();
    if fields.is_empty() {
        fields.extend(
            schema
                .fields
                .iter()
                .filter(|field| field.role(&Role::EquipSlot)),
        );
    }
    for field in fields {
        match record.get(&field.name) {
            Some(Value::Int(value)) => {
                if let Some(kind) = item_slot_kind(*value) {
                    return Some(kind);
                }
            }
            Some(Value::Enum(variant)) => {
                if let FieldType::Enum { name } = &field.ty
                    && let Some(value) = schema
                        .enum_def(name)
                        .and_then(|definition| definition.value(variant))
                    && let Some(kind) = item_slot_kind(value)
                {
                    return Some(kind);
                }
                if let Some(kind) = item_slot_kind_name(variant) {
                    return Some(kind);
                }
            }
            _ => {}
        }
    }
    None
}

/// The paperdoll slot a graphics library is worn in, or `None` for hair
/// (character record hair style, not items) and non-paperdoll libraries.
///
/// Both genders of a pair return the same kind, so one item record shows up
/// under the male and female library for its doll graphic.
pub fn library_equipment_slot(file: &str) -> Option<SheetKind> {
    match crate::gfx_lib::paperdoll_slot(file)? {
        SheetKind::Hair => None,
        kind @ (SheetKind::Boots
        | SheetKind::Armor
        | SheetKind::Hat
        | SheetKind::Weapon
        | SheetKind::Shield) => Some(kind),
        _ => None,
    }
}

/// The map graphic layers that use `file`, or `None` for a non-map library.
pub fn library_map_layers(file: &str) -> Option<&'static [usize]> {
    match file {
        "gfx003" => Some(&[0, 6]),
        "gfx004" => Some(&[1]),
        "gfx005" => Some(&[2, 8]),
        "gfx006" => Some(&[3, 4]),
        "gfx007" => Some(&[5]),
        "gfx022" => Some(&[7]),
        _ => None,
    }
}

/// The graphics library a map graphic layer index draws from.
pub fn layer_library(layer: usize) -> Option<&'static str> {
    match layer {
        0 | 6 => Some("gfx003"),
        1 => Some("gfx004"),
        2 | 8 => Some("gfx005"),
        3 | 4 => Some("gfx006"),
        5 => Some("gfx007"),
        7 => Some("gfx022"),
        _ => None,
    }
}

/// One map that uses a library resource, at the first row-major tile where
/// it occurs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapGraphicUse {
    pub map: Key,
    pub name: String,
    pub x: i32,
    pub y: i32,
}

/// Reverse index from `(library, resource id)` to maps using that resource.
#[derive(Debug, Clone, Default)]
pub struct MapUsageIndex {
    by_library: BTreeMap<&'static str, BTreeMap<u32, Vec<MapGraphicUse>>>,
}

impl MapUsageIndex {
    /// Builds the full index over every map's graphic layers.
    pub fn build(project: &Project) -> Self {
        let mut by_library: BTreeMap<&'static str, BTreeMap<u32, Vec<MapGraphicUse>>> =
            BTreeMap::new();
        let mut keys: Vec<&Key> = project.maps.keys().collect();
        keys.sort_by(|left, right| left.as_str().cmp(right.as_str()));
        for key in keys {
            let map = &project.maps[key];
            let mut first: BTreeMap<(&'static str, u32), (i32, i32)> = BTreeMap::new();

            // The header fill tile pre-fills the ground layer (`Mapprotection.cpp:183-188`).
            if map.header.fill_tile >= 1
                && let Some(resource) = resource_for_graphic(map.header.fill_tile)
                && let Some(position) = first_fill_cell(map)
            {
                insert_first(&mut first, ("gfx003", resource), position);
            }

            for (layer_index, layer) in map.graphic_layers.iter().enumerate() {
                let Some(file) = layer_library(layer_index) else {
                    continue;
                };
                for row in &layer.rows {
                    for tile in &row.tiles {
                        if tile.graphic < 1 {
                            continue;
                        }
                        let Some(resource) = resource_for_graphic(tile.graphic) else {
                            continue;
                        };
                        insert_first(&mut first, (file, resource), (tile.x, row.y));
                    }
                }
            }

            if first.is_empty() {
                continue;
            }
            let name = {
                let trimmed = map.header.name.trim();
                if trimmed.is_empty() {
                    key.as_str().to_owned()
                } else {
                    trimmed.to_owned()
                }
            };
            for ((file, resource), (x, y)) in first {
                by_library
                    .entry(file)
                    .or_default()
                    .entry(resource)
                    .or_default()
                    .push(MapGraphicUse {
                        map: key.clone(),
                        name: name.clone(),
                        x,
                        y,
                    });
            }
        }
        Self { by_library }
    }

    /// Maps using `resource` in `file`'s map layer, sorted by map key.
    pub fn usage(&self, file: &str, resource: u32) -> &[MapGraphicUse] {
        self.by_library
            .get(file)
            .and_then(|library| library.get(&resource))
            .map_or(&[], Vec::as_slice)
    }

    /// Number of indexed `(library, resource)` entries.
    pub fn resource_count(&self) -> usize {
        self.by_library.values().map(BTreeMap::len).sum()
    }
}

fn resource_for_graphic(graphic: i32) -> Option<u32> {
    if graphic < 1 {
        return None;
    }
    i64::from(graphic)
        .checked_add(MAP_RESOURCE_OFFSET)
        .and_then(|resource| u32::try_from(resource).ok())
}

fn insert_first(
    first: &mut BTreeMap<(&'static str, u32), (i32, i32)>,
    key: (&'static str, u32),
    position: (i32, i32),
) {
    match first.entry(key) {
        std::collections::btree_map::Entry::Vacant(entry) => {
            entry.insert(position);
        }
        std::collections::btree_map::Entry::Occupied(mut entry) => {
            let existing = entry.get_mut();
            // Row-major order: smaller y first, then smaller x.
            if (position.1, position.0) < (existing.1, existing.0) {
                *existing = position;
            }
        }
    }
}

/// First row-major ground cell whose effective graphic is `fill_tile`.
fn first_fill_cell(map: &crate::map::ProjectMap) -> Option<(i32, i32)> {
    let fill = map.header.fill_tile;
    let width = map.header.width;
    let height = map.header.height;
    if width < 0 || height < 0 || width > 1024 || height > 1024 {
        return None;
    }
    // Fast path: nearly every map's top-left cell is filled by the header tile.
    let ground = &map.graphic_layers[0].rows;
    let origin_overwritten = ground.iter().any(|row| {
        row.y == 0
            && row
                .tiles
                .iter()
                .any(|tile| tile.x == 0 && tile.graphic != fill)
    });
    if !origin_overwritten {
        return Some((0, 0));
    }
    let mut explicit: BTreeMap<i32, BTreeMap<i32, i32>> = BTreeMap::new();
    for row in ground {
        for tile in &row.tiles {
            explicit
                .entry(row.y)
                .or_default()
                .insert(tile.x, tile.graphic);
        }
    }
    for y in 0..=height {
        let row = explicit.get(&y);
        for x in 0..=width {
            match row.and_then(|tiles| tiles.get(&x)) {
                None => return Some((x, y)),
                Some(graphic) if *graphic == fill => return Some((x, y)),
                Some(_) => {}
            }
        }
    }
    None
}

/// Lazily built map usage index cached per [`Project::revision`].
#[derive(Debug, Default)]
pub struct MapUsageCache {
    cached: Option<(u64, MapUsageIndex)>,
}

impl MapUsageCache {
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns the index for the project's current revision, rebuilding it
    /// only when the revision changed.
    pub fn get(&mut self, project: &Project) -> &MapUsageIndex {
        let revision = project.revision();
        let stale = self
            .cached
            .as_ref()
            .is_none_or(|(cached_revision, _)| *cached_revision != revision);
        if stale {
            self.cached = Some((revision, MapUsageIndex::build(project)));
        }
        match &self.cached {
            Some((_, index)) => index,
            None => unreachable!(),
        }
    }

    /// Whether the cache already holds the index for this project revision.
    pub fn is_cached_for(&self, project: &Project) -> bool {
        self.cached
            .as_ref()
            .is_some_and(|(revision, _)| *revision == project.revision())
    }

    /// Whether an index has been built at all.
    pub fn is_built(&self) -> bool {
        self.cached.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equipment_types_map_to_the_five_actor_layers() {
        assert_eq!(item_slot_kind(10), Some(SheetKind::Weapon));
        assert_eq!(item_slot_kind(11), Some(SheetKind::Shield));
        assert_eq!(item_slot_kind(12), Some(SheetKind::Armor));
        assert_eq!(item_slot_kind(13), Some(SheetKind::Hat));
        assert_eq!(item_slot_kind(14), Some(SheetKind::Boots));
        for value in 0..=30 {
            if !(10..=14).contains(&value) {
                assert_eq!(item_slot_kind(value), None, "item type {value}");
            }
        }
    }

    #[test]
    fn gendered_libraries_share_the_same_equipment_slot() {
        for (male, female, kind) in [
            ("gfx011", "gfx012", SheetKind::Boots),
            ("gfx013", "gfx014", SheetKind::Armor),
            ("gfx015", "gfx016", SheetKind::Hat),
            ("gfx017", "gfx018", SheetKind::Weapon),
            ("gfx019", "gfx020", SheetKind::Shield),
        ] {
            assert_eq!(library_equipment_slot(male), Some(kind), "{male}");
            assert_eq!(library_equipment_slot(female), Some(kind), "{female}");
        }
        assert_eq!(
            library_equipment_slot("gfx009"),
            None,
            "hair is character data"
        );
        assert_eq!(
            library_equipment_slot("gfx010"),
            None,
            "hair is character data"
        );
        assert_eq!(library_equipment_slot("gfx021"), None);
    }

    #[test]
    fn map_layers_follow_the_client_library_offsets() {
        assert_eq!(library_map_layers("gfx003"), Some(&[0, 6][..]));
        assert_eq!(library_map_layers("gfx004"), Some(&[1][..]));
        assert_eq!(library_map_layers("gfx005"), Some(&[2, 8][..]));
        assert_eq!(library_map_layers("gfx006"), Some(&[3, 4][..]));
        assert_eq!(library_map_layers("gfx007"), Some(&[5][..]));
        assert_eq!(library_map_layers("gfx022"), Some(&[7][..]));
        assert_eq!(library_map_layers("gfx013"), None);
        for layer in 0..9 {
            let file = layer_library(layer).expect("every map layer has a library");
            assert!(library_map_layers(file).is_some_and(|layers| layers.contains(&layer)));
        }
        assert_eq!(layer_library(9), None);
        assert_eq!(resource_for_graphic(1), Some(101));
        assert_eq!(resource_for_graphic(0), None);
        assert_eq!(resource_for_graphic(-1), None);
    }
}
