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
//! Map graphic layers store raw tile graphic ids; each layer's map-schema
//! definition supplies its EGF graphics library and `resource_offset`
//! (`docs/rendering/map.md` §1.1). A layer's `fill_field` names the header
//! field pre-filled into every cell of that layer
//! (`docs/rendering/map.md` §1.2, `Mapprotection.cpp:183-188`), so the fill
//! graphic counts once at the first cell where it is not overwritten.

use std::collections::BTreeMap;

use crate::gfx_lib::SheetKind;
use crate::keys::Key;
use crate::map_model::MapDocument;
use crate::project::Project;
use crate::record::Record;
use crate::schema::{Role, Schema};

/// The paperdoll library pair an item record draws its worn graphic from,
/// taken from the item type's `paperdoll` enum attribute (`docs/rendering/actors.md`
/// §0.2 and §2.1 list the five actor layers; `K/Sys_players.cpp:542-549`).
pub fn item_slot_kind_for_record(schema: &Schema, record: &Record) -> Option<SheetKind> {
    let field = schema
        .fields
        .iter()
        .find(|field| field.role(&Role::ItemType))?;
    schema
        .field_enum_attr(field, record, "paperdoll")
        .and_then(|value| value.as_str())
        .and_then(SheetKind::from_paperdoll_name)
}

/// The paperdoll slot a graphics library is worn in, or `None` for hair
/// (character record hair style, not items) and non-paperdoll libraries.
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

/// The indices (in schema graphic-layer order) of the map graphic layers that
/// draw from `file`.
pub fn library_map_layers(schema: &Schema, file: &str) -> Option<Vec<usize>> {
    let map = schema.map.as_ref()?;
    let layers: Vec<usize> = map
        .graphic_layers
        .iter()
        .enumerate()
        .filter(|(_, layer)| layer.gfx == file)
        .map(|(index, _)| index)
        .collect();
    (!layers.is_empty()).then_some(layers)
}

/// Whether `file` is used by any map graphic layer in the project schema.
pub fn is_map_library(project: &Project, file: &str) -> bool {
    project
        .map_schema()
        .and_then(|schema| library_map_layers(schema, file))
        .is_some()
}

/// The graphics library a map graphic layer index draws from.
pub fn layer_library(schema: &Schema, layer: usize) -> Option<&str> {
    schema
        .map
        .as_ref()?
        .graphic_layers
        .get(layer)
        .map(|layer| layer.gfx.as_str())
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
    by_library: BTreeMap<String, BTreeMap<u32, Vec<MapGraphicUse>>>,
}

impl MapUsageIndex {
    /// Builds the full index over every map's graphic layers using the project
    /// map schema (library, resource offset, fill field and layer order).
    pub fn build(project: &Project) -> Self {
        let mut by_library: BTreeMap<String, BTreeMap<u32, Vec<MapGraphicUse>>> = BTreeMap::new();
        let Some(schema) = project.map_schema() else {
            return Self { by_library };
        };
        let Some(map_schema) = &schema.map else {
            return Self { by_library };
        };
        let mut keys: Vec<&Key> = project.map_documents.keys().collect();
        keys.sort_by(|left, right| left.as_str().cmp(right.as_str()));
        for key in keys {
            let map = &project.map_documents[key];
            let mut first: BTreeMap<(String, u32), (i32, i32)> = BTreeMap::new();

            // Header fill fields pre-fill their graphic layers.
            for def in &map_schema.graphic_layers {
                let fill = crate::map_model::layer_fill_tile(map, def);
                if fill >= 1
                    && let Some(resource) = resource_for_graphic(def, fill)
                    && let Some(position) = first_fill_cell(map, schema, &def.key)
                {
                    insert_first(&mut first, (def.gfx.clone(), resource), position);
                }
            }

            for def in &map_schema.graphic_layers {
                let Some(layer) = map.graphic_layers.get(&def.key) else {
                    continue;
                };
                for row in &layer.rows {
                    for tile in &row.tiles {
                        if tile.graphic < 1 {
                            continue;
                        }
                        let Some(resource) = resource_for_graphic(def, tile.graphic) else {
                            continue;
                        };
                        insert_first(&mut first, (def.gfx.clone(), resource), (tile.x, row.y));
                    }
                }
            }

            if first.is_empty() {
                continue;
            }
            let name = {
                let trimmed = crate::map_model::map_name(map, schema).trim();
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

fn resource_for_graphic(layer: &crate::schema::GraphicLayerDef, graphic: i32) -> Option<u32> {
    if graphic < 1 {
        return None;
    }
    i64::from(graphic)
        .checked_add(i64::from(layer.resource_offset))
        .and_then(|resource| u32::try_from(resource).ok())
}

fn insert_first(
    first: &mut BTreeMap<(String, u32), (i32, i32)>,
    key: (String, u32),
    position: (i32, i32),
) {
    match first.entry(key) {
        std::collections::btree_map::Entry::Vacant(entry) => {
            entry.insert(position);
        }
        std::collections::btree_map::Entry::Occupied(mut entry) => {
            let existing = entry.get_mut();
            if (position.1, position.0) < (existing.1, existing.0) {
                *existing = position;
            }
        }
    }
}

/// First row-major cell of `layer_key` whose effective graphic is its fill
/// value.
fn first_fill_cell(map: &MapDocument, schema: &Schema, layer_key: &str) -> Option<(i32, i32)> {
    let map_schema = schema.map.as_ref()?;
    let def = map_schema
        .graphic_layers
        .iter()
        .find(|layer| layer.key == layer_key)?;
    let fill = crate::map_model::layer_fill_tile(map, def);
    let width = crate::map_model::map_width(map, schema);
    let height = crate::map_model::map_height(map, schema);
    if width < 0 || height < 0 || width > 1024 || height > 1024 {
        return None;
    }
    let ground = map.graphic_layers.get(layer_key)?;
    let origin_overwritten = ground.rows.iter().any(|row| {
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
    for row in &ground.rows {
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
    fn equipment_types_map_to_the_five_actor_layers_from_schema_attributes() {
        let schema = crate::schema::presets::load_table("0.3.x", "items").expect("items schema");
        let record = |label: &str| {
            Record::from_iter([(
                "type".to_owned(),
                crate::record::Value::Enum(label.to_owned()),
            )])
        };
        for (label, kind) in [
            ("Weapon", SheetKind::Weapon),
            ("Shield", SheetKind::Shield),
            ("Armor", SheetKind::Armor),
            ("Hat", SheetKind::Hat),
            ("Boots", SheetKind::Boots),
        ] {
            assert_eq!(
                item_slot_kind_for_record(&schema, &record(label)),
                Some(kind),
                "{label}"
            );
        }
        for label in ["General", "Gloves", "Accessory", "Belt", "Ring", "Bracer"] {
            assert_eq!(
                item_slot_kind_for_record(&schema, &record(label)),
                None,
                "{label}"
            );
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
        let schema =
            crate::schema::presets::load_table(crate::schema::presets::DEFAULT_PRESET, "maps")
                .expect("maps schema");
        assert_eq!(library_map_layers(&schema, "gfx003"), Some(vec![0, 6]));
        assert_eq!(library_map_layers(&schema, "gfx004"), Some(vec![1]));
        assert_eq!(library_map_layers(&schema, "gfx005"), Some(vec![2, 8]));
        assert_eq!(library_map_layers(&schema, "gfx006"), Some(vec![3, 4]));
        assert_eq!(library_map_layers(&schema, "gfx007"), Some(vec![5]));
        assert_eq!(library_map_layers(&schema, "gfx022"), Some(vec![7]));
        assert_eq!(library_map_layers(&schema, "gfx013"), None);
        let count = schema
            .map
            .as_ref()
            .expect("map schema")
            .graphic_layers
            .len();
        for layer in 0..count {
            let file = layer_library(&schema, layer).expect("every map layer has a library");
            assert!(
                library_map_layers(&schema, file).is_some_and(|layers| layers.contains(&layer))
            );
        }
        assert_eq!(layer_library(&schema, count), None);
        let def = schema.map.as_ref().unwrap().graphic_layers.first().unwrap();
        assert_eq!(resource_for_graphic(def, 1), Some(101));
        assert_eq!(resource_for_graphic(def, 0), None);
        assert_eq!(resource_for_graphic(def, -1), None);
    }
}
